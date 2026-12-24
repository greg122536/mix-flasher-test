//! "Graphics card": power and speed limits without flashing, a checked backup of the card's
//! BIOS, links to official BIOS files, and writing one with the card maker's own tool.

use adw::prelude::*;
use fb_core::gpu::{self, Card};
use fb_core::install::Dirs;
use fb_core::runner;
use gtk::{gio, glib};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

fn label(text: &str, dim: bool) -> gtk::Label {
    let l = gtk::Label::builder().label(text).wrap(true).xalign(0.0).selectable(true).build();
    if dim {
        l.add_css_class("dim-label");
    }
    l
}

/// The card's name from lspci, or its numbers.
fn card_name(c: &Card) -> String {
    std::process::Command::new("lspci")
        .args(["-s", &c.slot])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().and_then(|l| l.split_once(": ").map(|(_, n)| n.trim().to_string())))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| format!("{} card {:04x}:{:04x}", c.brand(), c.vendor, c.device))
}

/// The card maker, from the board's PCI subsystem vendor, and where they post BIOS updates.
fn maker(sub_vendor: u16) -> Option<(&'static str, &'static str)> {
    Some(match sub_vendor {
        0x1043 => ("ASUS", "https://www.asus.com/support/"),
        0x1462 => ("MSI", "https://www.msi.com/support"),
        0x1458 => ("Gigabyte", "https://www.gigabyte.com/Support"),
        0x3842 => ("EVGA", "https://www.evga.com/support/download/"),
        0x19da => ("Zotac", "https://www.zotac.com/us/page/download"),
        0x1569 => ("Palit", "https://www.palit.com/palit/download.php"),
        0x10b0 => ("Gainward", "https://www.gainward.com/main/download.php"),
        0x1da2 => ("Sapphire", "https://www.sapphiretech.com/en/support"),
        0x148c => ("PowerColor", "https://www.powercolor.com/support"),
        0x1682 => ("XFX", "https://www.xfxforce.com/support"),
        0x1849 => ("ASRock", "https://www.asrock.com/support/index.asp"),
        0x10de => ("NVIDIA (Founders Edition / Quadro)", "https://www.nvidia.com/en-us/drivers/"),
        0x1002 => ("AMD (reference card)", "https://www.amd.com/en/support"),
        0x1028 => ("Dell", "https://www.dell.com/support/"),
        0x103c => ("HP", "https://support.hp.com/"),
        0x17aa => ("Lenovo", "https://support.lenovo.com/"),
        _ => return None,
    })
}

/// The private folder for graphics BIOS backups.
fn backup_dir() -> Result<PathBuf, String> {
    let d = Dirs::data().join("gpu-backups");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    if std::fs::symlink_metadata(&d).map_err(|e| e.to_string())?.file_type().is_symlink() {
        return Err("The backup folder is a link; refusing to use it.".into());
    }
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    Ok(d)
}

fn backup_prefix(c: &Card) -> String {
    format!("{:04x}{:04x}-{:04x}{:04x}-", c.vendor, c.device, c.sub_vendor, c.sub_device)
}

/// The newest intact backup of this card (its .sha256 must still match).
fn latest_backup(c: &Card) -> Option<PathBuf> {
    let d = backup_dir().ok()?;
    let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rom") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&backup_prefix(c))))
        .filter(|p| fb_core::bios::backup_intact(p))
        .collect();
    v.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    v.pop()
}

fn tool_index(c: &Card) -> Result<u32, String> {
    let cmd = gpu::list_command(c);
    let tool = &cmd[1];
    let (code, out) = runner::exec_streaming(&cmd[0], &cmd[1..], None, |_| {}).map_err(|e| format!("Couldn't run {tool}: {e}"))?;
    if code != 0 {
        return Err(format!("{tool} didn't list the cards. Is it installed (see the note above)? Did you enter your password?"));
    }
    let idx = if c.vendor == gpu::NVIDIA { gpu::nvflash_index(&out, &c.slot) } else { gpu::amdvbflash_index(&out, &c.slot) };
    idx.ok_or_else(|| format!("{tool} didn't list this card ({}).", c.slot))
}

/// Reads the card's BIOS three times, checks the reads, and keeps one private copy with its hash.
fn back_up(c: &Card) -> Result<String, String> {
    let index = tool_index(c)?;
    let dir = backup_dir()?;
    let base = dir.join(format!(".reading-{}", std::process::id()));
    // The folder was just made by this program, so its owner is the person running it.
    let uid = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&dir).map_err(|e| e.to_string())?);
    let cmd = gpu::backup_command(c, index, &base, uid);
    let res = runner::exec_streaming(&cmd[0], &cmd[1..], None, |_| {});
    let reads: Vec<Vec<u8>> = (1..=3).filter_map(|i| std::fs::read(format!("{}.{i}", base.display())).ok()).collect();
    for i in 1..=3 {
        let _ = std::fs::remove_file(format!("{}.{i}", base.display()));
    }
    match res {
        Ok((0, _)) => {}
        Ok((_, out)) => return Err(format!("Reading stopped: {}", out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given"))),
        Err(e) => return Err(e.to_string()),
    }
    let info = gpu::check_reads(c, &reads)?;
    let data = &reads[0];
    let sha = fb_core::bios::sha256_hex(data);
    let file = dir.join(format!("{}{}.rom", backup_prefix(c), &sha[..12]));
    std::fs::write(&file, data).map_err(|e| e.to_string())?;
    std::fs::write(format!("{}.sha256", file.display()), format!("{sha}  {}\n", file.file_name().unwrap_or_default().to_string_lossy())).map_err(|e| e.to_string())?;
    for f in [file.clone(), PathBuf::from(format!("{}.sha256", file.display()))] {
        let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600));
    }
    Ok(format!("\u{2714} Backed up: three reads matched ({} KiB, {} images). Saved privately as {}. Keep a copy somewhere else too (a USB stick).", data.len() / 1024, info.images, file.display()))
}

/// Runs `job` off the main thread and shows its answer in `out`.
fn background(out: &gtk::Label, busy: &gtk::Widget, job: impl FnOnce() -> Result<String, String> + Send + 'static) {
    busy.set_sensitive(false);
    out.set_text("Working\u{2026} (the system may ask for your password)");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    let (out, busy) = (out.clone(), busy.clone());
    glib::timeout_add_local(Duration::from_millis(200), move || match rx.try_recv() {
        Ok(r) => {
            busy.set_sensitive(true);
            out.set_text(&r.unwrap_or_else(|e| format!("Stopped: {e}")));
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

fn power_box(c: &Card) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&label("Change how much power the card may use and how fast it may run, without touching its BIOS. Nothing can break this way, and restarting the computer puts it back.", true));
    let out = label("", false);
    if c.vendor == gpu::NVIDIA {
        let q = gpu::power_query(c);
        let read = std::process::Command::new(&q[0]).args(&q[1..]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| gpu::parse_power(&s));
        let Some(p) = read else {
            b.append(&label("This needs NVIDIA's own driver (nvidia-smi). With the open \u{201c}nouveau\u{201d} driver, power limits can't be changed.", false));
            return b.upcast();
        };
        let watts = adw::SpinRow::builder().title("Power limit (watts)").subtitle(format!("Allowed {:.0}\u{2013}{:.0} W, normal {:.0} W", p.min, p.max, p.default)).adjustment(&gtk::Adjustment::new(p.now, p.min, p.max, 5.0, 10.0, 0.0)).build();
        let clock = adw::SpinRow::builder().title("Top speed (MHz)").subtitle(format!("Up to {} MHz", p.max_clock)).adjustment(&gtk::Adjustment::new(f64::from(p.max_clock), 300.0, f64::from(p.max_clock), 15.0, 100.0, 0.0)).build();
        let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        list.append(&watts);
        list.append(&clock);
        b.append(&list);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let apply = gtk::Button::with_label("Apply");
        apply.add_css_class("suggested-action");
        let reset = gtk::Button::with_label("Back to normal");
        row.append(&apply);
        row.append(&reset);
        b.append(&row);
        let run = |cmds: Vec<Vec<String>>| -> Result<String, String> {
            for c in cmds {
                let (code, out) = runner::exec_streaming(&c[0], &c[1..], None, |_| {}).map_err(|e| e.to_string())?;
                if code != 0 {
                    return Err(out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("nvidia-smi refused").to_string());
                }
            }
            Ok("\u{2714} Done. It lasts until the computer restarts.".into())
        };
        {
            let (c, out, w, k) = (c.clone(), out.clone(), watts.clone(), clock.clone());
            apply.connect_clicked(move |btn| {
                let top = k.value() as u32;
                let top = (top < p.max_clock).then_some(top);
                match gpu::power_commands(&c, &p, w.value(), top) {
                    Ok(cmds) => background(&out, btn.upcast_ref(), move || run(cmds)),
                    Err(e) => out.set_text(&e),
                }
            });
        }
        {
            let (c, out) = (c.clone(), out.clone());
            reset.connect_clicked(move |btn| match gpu::power_commands(&c, &p, p.default, None) {
                Ok(cmds) => background(&out, btn.upcast_ref(), move || run(cmds)),
                Err(e) => out.set_text(&e),
            });
        }
    } else {
        let dev = Path::new("/sys/bus/pci/devices").join(&c.slot);
        let Some((file, now, min, max)) = gpu::amd_power(&dev) else {
            b.append(&label("This card's driver doesn't offer a power limit.", false));
            return b.upcast();
        };
        let watts = adw::SpinRow::builder().title("Power limit (watts)").subtitle(format!("Allowed {}\u{2013}{} W", min / 1_000_000, max / 1_000_000)).adjustment(&gtk::Adjustment::new((now / 1_000_000) as f64, (min / 1_000_000) as f64, (max / 1_000_000) as f64, 5.0, 10.0, 0.0)).build();
        let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        list.append(&watts);
        b.append(&list);
        let apply = gtk::Button::with_label("Apply");
        apply.add_css_class("suggested-action");
        apply.set_halign(gtk::Align::Start);
        b.append(&apply);
        let out2 = out.clone();
        apply.connect_clicked(move |btn| match gpu::amd_power_command(&file, min, max, watts.value() as u64) {
            Ok(cmd) => background(&out2, btn.upcast_ref(), move || {
                let (code, _) = runner::exec_streaming(&cmd[0], &cmd[1..], None, |_| {}).map_err(|e| e.to_string())?;
                if code == 0 {
                    Ok("\u{2714} Done. It lasts until the computer restarts.".into())
                } else {
                    Err("The setting wasn't changed.".into())
                }
            }),
            Err(e) => out2.set_text(&e),
        });
    }
    b.append(&out);
    b.upcast()
}

fn bios_box(c: &Card) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let tool = if c.vendor == gpu::NVIDIA { "nvflash" } else { "amdvbflash" };
    b.append(&label(&format!(
        "Uses {tool}, the {} tool for this. It isn't free software, so Mix Flasher doesn't include it: install it yourself (on Arch/CachyOS: the AUR package \u{201c}{tool}\u{201d}).",
        if c.vendor == gpu::NVIDIA { "card makers'" } else { "AMD" }
    ), true));
    if !runner_on_path(tool) {
        b.append(&label(&format!("\u{26a0} {tool} isn't installed yet."), false));
    }

    // 1. Backup
    b.append(&gtk::Label::builder().label("1. Back up the card's BIOS").xalign(0.0).css_classes(["heading"]).build());
    let backup_btn = gtk::Button::with_label("Back up now (reads it three times)");
    backup_btn.set_halign(gtk::Align::Start);
    let backup_out = label(&latest_backup(c).map(|p| format!("Latest backup: {}", p.display())).unwrap_or_else(|| "No backup of this card yet.".into()), true);
    b.append(&backup_btn);
    b.append(&backup_out);
    {
        let (c, out) = (c.clone(), backup_out.clone());
        backup_btn.connect_clicked(move |btn| {
            let c = c.clone();
            background(&out, btn.upcast_ref(), move || back_up(&c));
        });
    }

    // 2. Official file
    b.append(&gtk::Label::builder().label("2. Get an official BIOS for exactly this card").xalign(0.0).css_classes(["heading"]).build());
    let who = maker(c.sub_vendor);
    b.append(&label(&format!(
        "Made by {} (board {:04x}:{:04x}). Use only a file for this maker and this exact model. From the GTX 10 series and Radeon RX 5000 on, cards only accept BIOS files signed by their maker: edited files are refused by the card, and Mix Flasher refuses the tools' override switches.",
        who.map_or("an unknown maker", |w| w.0),
        c.sub_vendor,
        c.sub_device
    ), true));
    let links = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some((name, url)) = who {
        links.append(&gtk::LinkButton::with_label(url, &format!("{name} support")));
    }
    links.append(&gtk::LinkButton::with_label("https://www.techpowerup.com/vgabios/", "TechPowerUp BIOS collection"));
    b.append(&links);
    b.append(&label("On TechPowerUp, pick a file marked \u{201c}verified\u{201d} whose card maker, model, memory maker and size all match yours. Files uploaded by users aren't checked by anyone.", true));

    // 3. Write
    b.append(&gtk::Label::builder().label("3. Write it").xalign(0.0).css_classes(["heading"]).build());
    let pick = gtk::Button::with_label("Choose the BIOS file\u{2026}");
    pick.set_halign(gtk::Align::Start);
    let checked = label("", false);
    let other_screen = gtk::CheckButton::with_label("I have another way to get a picture if this goes wrong (onboard graphics or a second card)");
    let dual = gtk::CheckButton::with_label("I've checked: if my card has a BIOS switch, it's set to the second BIOS, so the first stays as a fallback");
    let typed = gtk::Entry::builder().placeholder_text("Type FLASH").build();
    let write = gtk::Button::with_label("Write (opens a terminal)");
    write.add_css_class("destructive-action");
    write.set_halign(gtk::Align::Start);
    write.set_sensitive(false);
    for w in [pick.upcast_ref::<gtk::Widget>(), checked.upcast_ref(), other_screen.upcast_ref(), dual.upcast_ref(), typed.upcast_ref(), write.upcast_ref()] {
        b.append(w);
    }
    b.append(&label("If it goes wrong: start the computer on the other graphics, then write your backup back from here. If the card shows nothing at all, its BIOS chip can be rewritten with the CH341A and a clip (Flash a BIOS page). Many RTX 30/40 cards use 1.8 V chips: those need the 1.8 V adapter.", true));

    let chosen: Rc<std::cell::RefCell<Option<PathBuf>>> = Rc::default();
    let update = {
        let (chosen, other_screen, dual, typed, write) = (chosen.clone(), other_screen.clone(), dual.clone(), typed.clone(), write.clone());
        let boots = c.boots_screen;
        Rc::new(move || {
            let ok = chosen.borrow().is_some() && (other_screen.is_active() || !boots) && typed.text() == "FLASH";
            write.set_sensitive(ok && dual.is_active());
        })
    };
    if !c.boots_screen {
        other_screen.set_active(true);
    }
    {
        let u = update.clone();
        other_screen.connect_toggled(move |_| u());
        let u = update.clone();
        typed.connect_changed(move |_| u());
        let u = update.clone();
        dual.connect_toggled(move |_| u());
    }
    {
        let (c, chosen, checked, update) = (c.clone(), chosen.clone(), checked.clone(), update.clone());
        pick.connect_clicked(move |btn| {
            let dialog = gtk::FileDialog::builder().title("Choose the BIOS file").build();
            let win = btn.root().and_downcast::<gtk::Window>();
            let (c, chosen, checked, update) = (c.clone(), chosen.clone(), checked.clone(), update.clone());
            dialog.open(win.as_ref(), gio::Cancellable::NONE, move |res| {
                let Some(p) = res.ok().and_then(|f| f.path()) else { return };
                *chosen.borrow_mut() = None;
                let verdict = (|| {
                    let backup = latest_backup(&c).ok_or("Back up this card first (step 1). Without a backup there's no way back.")?;
                    let old = std::fs::read(&backup).map_err(|e| e.to_string())?;
                    let new = std::fs::read(&p).map_err(|e| e.to_string())?;
                    let info = gpu::check_new(&c, &old, &new)?;
                    Ok::<_, String>(format!("\u{2714} {} is for this graphics chip ({:04x}:{:04x}), fits the BIOS chip, and isn't damaged. The maker's tool also checks it's for this card maker's board before writing.", p.display(), info.vendor, info.device))
                })();
                match verdict {
                    Ok(t) => {
                        checked.set_text(&t);
                        *chosen.borrow_mut() = Some(p);
                    }
                    Err(e) => checked.set_text(&format!("\u{2716} {e}")),
                }
                update();
            });
        });
    }
    {
        let (c, chosen, checked, typed) = (c.clone(), chosen.clone(), checked.clone(), typed.clone());
        write.connect_clicked(move |btn| {
            let Some(file) = chosen.borrow().clone() else { return };
            btn.set_sensitive(false);
            typed.set_text("");
            let (c, checked) = (c.clone(), checked.clone());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let r = tool_index(&c).and_then(|i| gpu::write_script(&c, i, &file));
                let _ = tx.send(r);
            });
            checked.set_text("Finding the card in the maker's tool\u{2026}");
            glib::timeout_add_local(Duration::from_millis(200), move || match rx.try_recv() {
                Ok(Ok(script)) => {
                    checked.set_text(&match crate::github_page::open_terminal(&script) {
                        Ok(()) => "A terminal opened. Answer the tool's question there and don't turn the computer off until it's done; then restart.".into(),
                        Err(e) => e,
                    });
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    checked.set_text(&format!("Stopped: {e}"));
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            });
        });
    }
    b.upcast()
}

fn runner_on_path(tool: &str) -> bool {
    fb_core::deps::on_path(tool)
}

fn card_group(c: &Card) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = gtk::Label::builder().label(card_name(c)).xalign(0.0).wrap(true).css_classes(["title-3"]).build();
    b.append(&title);
    if c.boots_screen {
        b.append(&label("\u{26a0} This card shows your screen now. If its BIOS goes wrong, you'll need other graphics to fix it.", false));
    }
    let tabs = adw::ViewStack::new();
    tabs.add_titled(&power_box(c), Some("power"), "Power and speed");
    tabs.add_titled(&bios_box(c), Some("bios"), "BIOS");
    let sw = adw::ViewSwitcher::builder().stack(&tabs).policy(adw::ViewSwitcherPolicy::Wide).halign(gtk::Align::Start).build();
    b.append(&sw);
    b.append(&tabs);
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("card");
    b.set_margin_top(14);
    b.set_margin_bottom(14);
    b.set_margin_start(14);
    b.set_margin_end(14);
    frame.append(&b);
    frame.upcast()
}

/// The page.
pub fn page() -> gtk::Widget {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 14);
    outer.set_margin_top(24);
    outer.set_margin_bottom(24);
    outer.set_margin_start(32);
    outer.set_margin_end(32);
    outer.append(&gtk::Label::builder().label("Graphics card").xalign(0.0).css_classes(["title-1"]).build());
    outer.append(&label("NVIDIA GTX 10 to RTX 50 and Quadro (K5200 and newer), and AMD Radeon. Try power and speed first: it needs no flashing. Writing a BIOS is for official updates only.", true));
    let list = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let fill = {
        let list = list.clone();
        move || {
            while let Some(w) = list.first_child() {
                list.remove(&w);
            }
            // MIX_FLASHER_TEST_PCI: a stand-in folder for trying the page without a card.
            let sys = std::env::var_os("MIX_FLASHER_TEST_PCI").map_or_else(|| PathBuf::from("/sys/bus/pci/devices"), PathBuf::from);
            let cards = gpu::cards_in(&sys);
            if cards.is_empty() {
                list.append(&label("No NVIDIA or AMD graphics card was found in this computer.", false));
            }
            for c in &cards {
                list.append(&card_group(c));
            }
        }
    };
    fill();
    let again = gtk::Button::with_label("Look again");
    again.set_halign(gtk::Align::Start);
    again.connect_clicked(move |_| fill());
    outer.append(&again);
    outer.append(&list);
    gtk::ScrolledWindow::builder().child(&outer).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build().upcast()
}
