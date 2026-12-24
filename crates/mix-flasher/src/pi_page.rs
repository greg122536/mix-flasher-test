//! "Pi helper": choose the Pi and what it should be, see how to build it, write its SD card
//! with the same checks as any other drive, and find it on the network afterwards.

use crate::os_page::{download, write_to_drive, Msg};
use adw::prelude::*;
use fb_core::disks::Disk;
use fb_core::install::{sha256_file, Dirs};
use fb_core::online::fetch;
use fb_core::pictures::{pi_button_svg, pi_helper_svg};
use fb_core::pihelper::{self, Card, Kind, Link, Model, BUTTON_PINS, MODELS};
use fb_core::{autoinstall, helper};
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Called with the Pi's address, and whether it carries jobs, once it answers.
type Found = Rc<dyn Fn(&str, bool)>;

/// The Wi-Fi details as typed: the password is turned into its key in the background.
struct Wifi {
    ssid: String,
    password: String,
    country: String,
}

pub struct PiPage {
    pub widget: gtk::Widget,
    model: gtk::DropDown,
    picture: gtk::Picture,
    build: gtk::Label,
    carries: gtk::CheckButton,
    button_box: gtk::Box,
    link: gtk::DropDown,
    wifi: adw::PreferencesGroup,
    ssid: adw::EntryRow,
    password: adw::PasswordEntryRow,
    country: adw::EntryRow,
    name: adw::EntryRow,
    drive: gtk::DropDown,
    preview: gtk::TextView,
    write: gtk::Button,
    hint: gtk::Label,
    status: gtk::Label,
    bar: gtk::ProgressBar,
    log: gtk::TextView,
    address: gtk::Entry,
    look: gtk::Button,
    found: gtk::Label,
    disks: RefCell<Vec<Disk>>,
    busy: Cell<bool>,
    on_found: Found,
}

fn picture(svg: String) -> gtk::Picture {
    let p = gtk::Picture::builder().can_shrink(true).content_fit(gtk::ContentFit::Contain).height_request(300).build();
    set_picture(&p, svg);
    p
}

fn set_picture(p: &gtk::Picture, svg: String) {
    p.set_paintable(gdk::Texture::from_bytes(&glib::Bytes::from_owned(svg.into_bytes())).ok().as_ref());
}

fn text(label: &str, class: &str) -> gtk::Label {
    gtk::Label::builder().label(label).xalign(0.0).wrap(true).css_classes([class]).build()
}

fn section(col: &gtk::Box, title: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&text(title, "title-4"));
    col.append(&b);
    b
}

/// This computer's public SSH key, making one first if there is none.
fn login_key() -> Result<String, String> {
    let ssh = PathBuf::from(std::env::var_os("HOME").ok_or("No home folder.")?).join(".ssh");
    let public = ssh.join("id_ed25519.pub");
    if !ssh.join("id_ed25519").exists() {
        std::fs::create_dir_all(&ssh).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        keygen(&ssh.join("id_ed25519"), "mix-flasher")?;
    }
    let key = std::fs::read_to_string(public).map_err(|e| format!("Couldn't read your SSH public key: {e}"))?;
    Ok(autoinstall::check_keys(&key)?.into_iter().next().ok_or("Your SSH public key file is empty.")?)
}

fn keygen(file: &Path, comment: &str) -> Result<(), String> {
    let ok = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", comment, "-f"]).arg(file).status().map_err(|_| "ssh-keygen isn't installed (it comes with OpenSSH).".to_string())?.success();
    if ok { Ok(()) } else { Err("ssh-keygen couldn't make a key.".into()) }
}

/// Makes this computer recognise the new Pi: replaces any older entry for its name.
fn remember_host(c: &Card) -> Result<(), String> {
    let ssh = PathBuf::from(std::env::var_os("HOME").ok_or("No home folder.")?).join(".ssh");
    std::fs::create_dir_all(&ssh).map_err(|e| e.to_string())?;
    let file = ssh.join("known_hosts");
    if file.exists() {
        for n in pihelper::host_names(c) {
            let _ = Command::new("ssh-keygen").arg("-q").arg("-R").arg(n).arg("-f").arg(&file).output();
        }
    }
    let mut f = std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(&file).map_err(|e| e.to_string())?;
    f.write_all(pihelper::known_hosts_line(c).as_bytes()).map_err(|e| e.to_string())
}

/// The whole card: download, check, unpack, add the settings, write, check again.
fn make_card(tx: &mpsc::Sender<Msg>, m: &'static Model, mut card: Card, wifi: Option<Wifi>, disk: &Disk) -> Result<(), String> {
    let say = |s: &str| {
        let _ = tx.send(Msg::Status(s.to_string()));
        let _ = tx.send(Msg::Line(s.to_string()));
    };
    if let Some(w) = wifi {
        card.link = Link::Wifi { key: pihelper::wifi_key(&w.ssid, &w.password)?, ssid: w.ssid, country: w.country };
    }
    let dirs = Dirs::standard();
    let work = dirs.work.join("pihelper");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;

    say("Finding the newest Raspberry Pi OS Lite\u{2026}");
    let _ = tx.send(Msg::Progress(None));
    let (url, sum) = pihelper::os_urls(m);
    let (sha, name) = pihelper::parse_os_sum(&fetch(&sum)?).ok_or("Raspberry Pi's checksum file wasn't what was expected, so nothing was downloaded.")?;
    let xz = dirs.cache.join("systems").join(fb_core::install::safe_name(&name));
    download(tx, &url, Some(&sha), &xz)?;

    // The image gets your Wi-Fi key and the Pi's secret key, so only you can read it.
    let image = work.join("pihelper.img");
    let r = (|| {
        say("Unpacking it\u{2026}");
        let _ = tx.send(Msg::Progress(None));
        let out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&image).map_err(|e| e.to_string())?;
        let ok = Command::new("xz").arg("-dc").arg("--").arg(&xz).stdout(out).status().map_err(|_| "xz isn't installed.".to_string())?.success();
        if !ok {
            return Err("Unpacking the download failed. Is there enough free disk space?".to_string());
        }
        say("Adding the helper and your settings\u{2026}");
        let key = work.join("hostkey");
        keygen(&key, &card.hostname)?;
        card.host_private = std::fs::read_to_string(&key).map_err(|e| e.to_string())?;
        card.host_public = std::fs::read_to_string(key.with_extension("pub")).map_err(|e| e.to_string())?;
        std::fs::remove_file(&key).map_err(|e| e.to_string())?;
        pihelper::customize_image(&image, &card)?;
        let bytes = std::fs::metadata(&image).map_err(|e| e.to_string())?.len();
        let sha = sha256_file(&image).map_err(|e| e.to_string())?;
        write_to_drive(tx, &image, "the Pi's card", disk, &sha, bytes)?;
        remember_host(&card)
    })();
    let _ = std::fs::remove_dir_all(&work);
    r
}

impl PiPage {
    #[allow(clippy::too_many_lines)]
    pub fn new(on_found: Found) -> Rc<PiPage> {
        let col = gtk::Box::new(gtk::Orientation::Vertical, 22);
        col.set_margin_top(24);
        col.set_margin_bottom(24);
        col.set_margin_start(24);
        col.set_margin_end(24);
        col.append(&text("Set up a Raspberry Pi helper", "title-1"));
        col.append(&text("A Pi plugged into another computer of yours becomes its keyboard, mouse and USB drive, so Mix Flasher can install a system there. Only use it on computers you own.", "dim-label"));

        let s1 = section(&col, "1. Which Pi");
        let model = gtk::DropDown::from_strings(&MODELS.iter().map(|m| m.name).collect::<Vec<_>>());
        model.set_halign(gtk::Align::Start);
        let pic = picture(pi_helper_svg(&MODELS[0]));
        let build = text("", "body");
        s1.append(&model);
        s1.append(&pic);
        s1.append(&build);
        s1.append(&text("A Pi 3, 3B+ or 2 can't be a helper: none of their ports can act as a USB device.", "dim-label"));

        let s2 = section(&col, "2. What kind of helper");
        let controlled = gtk::CheckButton::with_label("Controlled from this computer: it waits, and does nothing until you press a button in Mix Flasher");
        let carries = gtk::CheckButton::with_label("Carries everything: you load the job beforehand; it runs away from this computer, only after a deliberate start");
        carries.set_group(Some(&controlled));
        controlled.set_active(true);
        s2.append(&controlled);
        s2.append(&carries);
        let button_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let (signal, ground, gpio) = BUTTON_PINS;
        button_box.append(&text("Build the start button", "heading"));
        button_box.append(&picture(pi_button_svg()));
        button_box.append(&text(&format!("1. Unplug the Pi.\n2. Find pin 1 of the 40-pin header: the end nearest the SD card, inner row. Pin {ground} (ground) and pin {signal} (GPIO{gpio}) are the 5th and 6th pins in that row.\n3. Put one jumper wire from pin {ground} to one leg of the button, and another from pin {signal} to the other leg. On a four-leg button use two legs that are diagonally opposite.\n4. To start a loaded job: wait until the Pi's green light gives two short blinks again and again, then hold the button for 3 seconds. A button already held down (or wires touching) when the Pi starts does nothing until it's let go.\n\nLight: steady blinking = checking the image; two short blinks = armed; very fast = running; on = finished; long flashes = refused (expired, used, or changed).\nOn a Pi 4 or 5 you can choose a typed code instead of the button."), "body"));
        button_box.set_visible(false);
        s2.append(&button_box);

        let s3 = section(&col, "3. How it reaches this computer");
        let link = gtk::DropDown::from_strings(&["Home Wi-Fi", "Network cable (to your router, or straight to this computer)", "USB cable (load it here, then move it to the other computer)"]);
        link.set_halign(gtk::Align::Start);
        let wifi = adw::PreferencesGroup::new();
        let ssid = adw::EntryRow::builder().title("Wi-Fi name").build();
        let password = adw::PasswordEntryRow::builder().title("Wi-Fi password").build();
        let country = adw::EntryRow::builder().title("Country (two letters)").text("US").build();
        wifi.add(&ssid);
        wifi.add(&password);
        wifi.add(&country);
        s3.append(&link);
        s3.append(&wifi);
        s3.append(&text("To give it orders while it's plugged into the other computer, use Wi-Fi or a network cable. Over a USB cable alone, this computer can only talk to it while the Pi is plugged in here, which is enough for \u{201c}carries everything\u{201d}. A Pi Zero with no Wi-Fi can only use the USB cable.", "dim-label"));

        let s4 = section(&col, "4. Write its SD card");
        let names = adw::PreferencesGroup::new();
        let name = adw::EntryRow::builder().title("The helper's name on your network").text("mixhelper").build();
        names.add(&name);
        let drive = gtk::DropDown::from_strings(&["Put the Pi's SD card in this computer\u{2026}"]);
        drive.set_halign(gtk::Align::Start);
        let preview = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(6).left_margin(6).build();
        let see = gtk::Expander::builder().label("See everything that goes on the Pi (read it before writing)").child(&gtk::ScrolledWindow::builder().child(&preview).height_request(320).build()).build();
        let write = gtk::Button::builder().label("Download and write the card").css_classes(["pill", "suggested-action"]).halign(gtk::Align::Start).build();
        let hint = text("", "dim-label");
        let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let bar = gtk::ProgressBar::builder().show_text(true).visible(false).build();
        let log = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(6).left_margin(6).build();
        let details = gtk::Expander::builder().label("Details").child(&gtk::ScrolledWindow::builder().child(&log).height_request(140).build()).build();
        s4.append(&names);
        s4.append(&drive);
        s4.append(&see);
        s4.append(&write);
        s4.append(&hint);
        s4.append(&status);
        s4.append(&bar);
        s4.append(&details);

        let s5 = section(&col, "5. First start");
        s5.append(&text("Put the card in the Pi and power it (for a USB cable setup: plug its USB data port into this computer). The first start takes a few minutes and restarts once. Then press the button here.", "body"));
        let address = gtk::Entry::builder().placeholder_text("fbhelper@mixhelper.local").hexpand(true).build();
        let look = gtk::Button::with_label("Look for the helper");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&address);
        row.append(&look);
        let found = gtk::Label::builder().xalign(0.0).wrap(true).build();
        s5.append(&row);
        s5.append(&found);

        let clamp = adw::Clamp::builder().maximum_size(820).child(&col).build();
        let widget = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build().upcast();
        let page = Rc::new(PiPage { widget, model, picture: pic, build, carries, button_box, link, wifi, ssid, password, country, name, drive, preview, write, hint, status, bar, log, address, look, found, disks: RefCell::default(), busy: Cell::new(false), on_found });

        let p = page.clone();
        page.model.connect_selected_notify(move |_| p.refresh());
        let p = page.clone();
        page.link.connect_selected_notify(move |_| p.refresh());
        let p = page.clone();
        page.carries.connect_toggled(move |_| p.refresh());
        let p = page.clone();
        page.drive.connect_selected_notify(move |_| p.refresh());
        for e in [page.ssid.clone().upcast::<gtk::Editable>(), page.password.clone().upcast(), page.country.clone().upcast(), page.name.clone().upcast()] {
            let p = page.clone();
            e.connect_changed(move |_| p.refresh());
        }
        let p = page.clone();
        page.write.connect_clicked(move |b| p.confirm(b));
        let p = page.clone();
        page.look.connect_clicked(move |_| p.look_for());
        page.refresh();
        page
    }

    /// New drive list from the 1-second scan.
    pub fn set_disks(&self, now: &[Disk]) {
        let usable: Vec<Disk> = now.iter().filter(|d| d.blocked.is_none()).cloned().collect();
        if *self.disks.borrow() == usable {
            return;
        }
        let names: Vec<String> = if usable.is_empty() { vec!["Put the Pi's SD card in this computer\u{2026}".into()] } else { usable.iter().map(|d| format!("{} \u{2014} {} ({})", d.model, d.size_text(), d.path())).collect() };
        *self.disks.borrow_mut() = usable;
        self.drive.set_model(Some(&gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>())));
        self.refresh();
    }

    fn chosen_model(&self) -> &'static Model {
        &MODELS[(self.model.selected() as usize).min(MODELS.len() - 1)]
    }

    fn chosen_link(&self) -> Link {
        match self.link.selected() {
            0 => Link::Wifi { ssid: self.ssid.text().to_string(), key: String::new(), country: self.country.text().trim().to_ascii_uppercase() },
            1 => Link::Cable,
            _ => Link::Usb,
        }
    }

    /// The card as it will be written, except the keys made at write time.
    fn card(&self, login_key: String) -> Card {
        let kind = if self.carries.is_active() { Kind::Carries } else { Kind::Controlled };
        Card { hostname: self.name.text().trim().to_string(), kind, link: self.chosen_link(), login_key, host_private: String::new(), host_public: String::new() }
    }

    fn blocker(&self) -> Option<String> {
        let m = self.chosen_model();
        if self.busy.get() {
            return Some("Working\u{2026}".into());
        }
        match self.link.selected() {
            0 if !m.wifi => return Some(format!("A {} has no Wi-Fi. Choose the USB cable.", m.name)),
            1 if !m.ethernet => return Some(format!("A {} has no network socket. Choose Wi-Fi or the USB cable.", m.name)),
            0 => {
                if self.ssid.text().is_empty() || !(8..=63).contains(&self.password.text().len()) {
                    return Some("Type your Wi-Fi name and password (8 characters or more).".into());
                }
                if let Err(e) = pihelper::check_country(&self.country.text()) {
                    return Some(e);
                }
            }
            _ => {}
        }
        if let Err(e) = autoinstall::check_hostname(self.name.text().trim()) {
            return Some(e);
        }
        if self.disks.borrow().is_empty() {
            return Some("Put the Pi's SD card (16 GB or more) in this computer. Everything on it will be replaced.".into());
        }
        None
    }

    fn refresh(&self) {
        let m = self.chosen_model();
        set_picture(&self.picture, pi_helper_svg(m));
        self.build.set_text(&m.build.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>().join("\n"));
        self.button_box.set_visible(self.carries.is_active());
        self.wifi.set_visible(self.link.selected() == 0);
        let b = self.blocker();
        self.write.set_sensitive(b.is_none());
        self.hint.set_text(&b.unwrap_or_else(|| "Ready. Everything on the chosen card will be replaced.".into()));
        let mine = std::env::var_os("HOME").and_then(|h| std::fs::read_to_string(PathBuf::from(h).join(".ssh/id_ed25519.pub")).ok());
        let card = self.card(mine.map_or_else(|| "(this computer's SSH key, made when you press Write)".into(), |k| k.trim().to_string()));
        self.preview.buffer().set_text(&pihelper::preview(&card));
        // Suggest the address, without replacing one the person typed.
        let typed = self.address.text();
        if typed.is_empty() || typed.starts_with(&format!("{}@", pihelper::USER)) {
            self.address.set_text(&pihelper::address(&card));
        }
    }

    fn confirm(self: &Rc<Self>, anchor: &gtk::Button) {
        let Some(disk) = self.disks.borrow().get(self.drive.selected() as usize).cloned() else { return };
        let body = format!("To: {} ({}, {})\n\nEverything on this card will be replaced with Raspberry Pi OS Lite and the Mix Flasher helper (shown under \u{201c}See everything that goes on the Pi\u{201d}). This computer's SSH key will be allowed to log in to the Pi, and the Pi added to your known hosts. Your system will ask for your password.", disk.model, disk.size_text(), disk.path());
        let dialog = adw::AlertDialog::new(Some("Write the Pi's card?"), Some(&body));
        dialog.add_responses(&[("cancel", "Cancel"), ("go", "Write")]);
        dialog.set_response_appearance("go", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let p = self.clone();
        dialog.connect_response(None, move |_, r| {
            if r == "go" {
                p.run(disk.clone());
            }
        });
        dialog.present(Some(anchor));
    }

    fn run(self: &Rc<Self>, disk: Disk) {
        let m = self.chosen_model();
        let card = match login_key() {
            Ok(k) => self.card(k),
            Err(e) => return self.status.set_text(&e),
        };
        let wifi = (self.link.selected() == 0).then(|| Wifi { ssid: self.ssid.text().to_string(), password: self.password.text().to_string(), country: self.country.text().trim().to_ascii_uppercase() });
        self.password.set_text("");
        self.busy.set(true);
        self.refresh();
        self.log.buffer().set_text("");
        self.bar.set_visible(true);
        let (tx, rx) = mpsc::channel::<Msg>();
        std::thread::spawn(move || {
            let r = make_card(&tx, m, card, wifi, &disk).map(|()| String::new());
            let _ = tx.send(Msg::Done(r));
        });
        let p = self.clone();
        let started = Instant::now();
        glib::timeout_add_local(Duration::from_millis(120), move || loop {
            match rx.try_recv() {
                Ok(Msg::Status(s)) => p.status.set_text(&s),
                Ok(Msg::Progress(Some(f))) => {
                    p.bar.set_fraction(f.clamp(0.0, 1.0));
                    p.bar.set_text(Some(&format!("{:.0}%", f * 100.0)));
                }
                Ok(Msg::Progress(None)) => {
                    p.bar.pulse();
                    p.bar.set_text(Some(&format!("{} s", started.elapsed().as_secs())));
                }
                Ok(Msg::Line(l)) => {
                    let b = p.log.buffer();
                    b.insert(&mut b.end_iter(), &format!("{l}\n"));
                }
                Ok(Msg::Done(r)) => {
                    p.busy.set(false);
                    p.bar.set_visible(false);
                    p.refresh();
                    p.status.set_text(&match r {
                        Ok(_) => "Done, written and checked. Take the card out and follow \u{201c}First start\u{201d} below.".into(),
                        Err(e) => e,
                    });
                    return glib::ControlFlow::Break;
                }
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(_) => return glib::ControlFlow::Break,
            }
        });
    }

    /// Asks the Pi for its status every few seconds until it answers (up to 6 minutes).
    fn look_for(self: &Rc<Self>) {
        let t = self.address.text().trim().to_string();
        if let Err(e) = fb_core::myrepos::check_ssh_target(&t) {
            return self.found.set_text(&e);
        }
        self.look.set_sensitive(false);
        self.found.set_text("Looking\u{2026} (the first start takes a few minutes)");
        let (tx, rx) = mpsc::channel();
        let target = t.clone();
        std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(360);
            loop {
                let r = helper::run(&target, &["status"]);
                if r.is_ok() || Instant::now() > end {
                    let _ = tx.send(r);
                    return;
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(300), move || match rx.try_recv() {
            Ok(r) => {
                p.look.set_sensitive(true);
                match r.map(|out| helper::parse_status(&out)) {
                    Ok(Some(s)) => {
                        p.found.set_text("Found it. It's set as the Pi helper on \u{201c}Install a system\u{201d}.");
                        (p.on_found)(&t, s.kind == "carries");
                    }
                    Ok(None) => p.found.set_text("The Pi answered something Mix Flasher didn't understand."),
                    Err(e) => p.found.set_text(&e),
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }
}
