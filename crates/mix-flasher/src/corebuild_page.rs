//! "Build my own coreboot": choose how it starts and an optional boot picture, build it in a
//! container from your own backup, check it, then hand it to the BIOS tab's normal write step.
//! Nothing is written to any chip here.

use adw::prelude::*;
use fb_core::corebuild::{self, Board, Engine, Payload, Setup};
use fb_core::install::Dirs;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const NAME: &str = "mix-flasher-coreboot";

enum Msg {
    Line(String),
    Done(Result<PathBuf, String>),
}

fn engine() -> Option<Engine> {
    // podman first: it runs without root.
    [Engine::Podman, Engine::Docker].into_iter().find(|e| fb_core::deps::on_path(e.program()))
}

fn private_dir(p: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
}

fn write_private(p: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(p, data)?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))
}

fn label(text: &str, dim: bool) -> gtk::Label {
    let l = gtk::Label::builder().label(text).wrap(true).xalign(0.0).build();
    if dim {
        l.add_css_class("dim-label");
    }
    l
}

/// The build itself, off the main thread. Returns the checked image.
fn run(b: &'static Board, setup: &Setup, backup: &[u8], picture: Option<&Path>, tx: &mpsc::Sender<Msg>) -> Result<PathBuf, String> {
    let say = |s: &str| {
        let _ = tx.send(Msg::Line(s.to_string()));
    };
    let e = engine().ok_or("Neither podman nor docker is installed. Install podman (Setup page, or your system's package manager) and try again.")?;
    let root = Dirs::data().join("coreboot-builds");
    let work = root.join("work");
    private_dir(&work).map_err(|e| e.to_string())?;
    // Starts clean every time, except the coreboot download, which is reused.
    for old in ["blobs", "out", "backup.rom", "splash.png", "defconfig", "build.sh"] {
        let p = work.join(old);
        let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
    }
    write_private(&work.join("backup.rom"), backup).map_err(|e| e.to_string())?;
    write_private(&work.join("defconfig"), corebuild::defconfig(b, setup.payload, picture.is_some()).as_bytes()).map_err(|e| e.to_string())?;
    write_private(&work.join("build.sh"), corebuild::build_script().as_bytes()).map_err(|e| e.to_string())?;
    if let Some(p) = picture {
        std::fs::copy(p, work.join("splash.png")).map_err(|e| e.to_string())?;
    }
    let meta = std::fs::metadata(&work).map_err(|e| e.to_string())?;
    let argv = corebuild::container_argv(e, &work, meta.uid(), meta.gid(), NAME);
    say(&format!("Using {}. The first time, it downloads coreboot's build tools (about 3 GB).", e.program()));
    let (code, _) = fb_core::runner::exec_streaming(&argv[0], &argv[1..], None, |l| say(l)).map_err(|e| e.to_string())?;
    // The backup and the parts taken from it aren't needed any more.
    let _ = std::fs::remove_file(work.join("backup.rom"));
    let _ = std::fs::remove_dir_all(work.join("blobs"));
    if code != 0 {
        return Err("The build stopped (see the log). Nothing was written anywhere.".into());
    }
    let built = std::fs::read(work.join("out/coreboot.rom")).map_err(|e| e.to_string())?;
    let contents = std::fs::read_to_string(work.join("out/contents.txt")).unwrap_or_default();
    corebuild::check_output(&built, backup, picture.is_some(), &contents)?;
    let stamp = glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d_%H%M%S").ok()).map(|s| s.to_string()).unwrap_or_else(|| "build".into());
    let dest = root.join(format!("{}-{stamp}", b.computer));
    private_dir(&dest).map_err(|e| e.to_string())?;
    let rom = dest.join("coreboot.rom");
    write_private(&rom, &built).map_err(|e| e.to_string())?;
    let sha = fb_core::bios::sha256_hex(&built);
    write_private(&dest.join("coreboot.rom.sha256"), format!("{sha}  coreboot.rom\n").as_bytes()).map_err(|e| e.to_string())?;
    let _ = std::fs::copy(work.join("out/build.config"), dest.join("build.config"));
    let readme = format!(
        "coreboot {} ({}) for the {}, built by Mix Flasher in {}.\nStarts with: {}. Boot picture: {}.\nThe flash descriptor, Intel ME and network firmware are your backup's, unchanged.\nSetup to share: {}",
        corebuild::CB_TAG,
        corebuild::CB_COMMIT,
        b.name,
        corebuild::SDK_IMAGE,
        if setup.payload == Payload::SeaBios { "SeaBIOS" } else { "UEFI (edk2)" },
        if picture.is_some() { "yes" } else { "no" },
        setup.to_json()
    );
    let _ = write_private(&dest.join("README.txt"), readme.as_bytes());
    say(&format!("Checked: right size, your Intel parts unchanged. SHA-256 {sha}"));
    Ok(rom)
}

/// Opens the dialog. `chips` are the computer's chip sizes; `use_image` takes the result to
/// the write step.
pub fn open(parent: &impl IsA<gtk::Widget>, b: &'static Board, chips: Vec<u64>, backups: PathBuf, use_image: Rc<dyn Fn(PathBuf)>) {
    let dialog = adw::Dialog::builder().title("Build my own coreboot").content_width(640).content_height(720).build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(12);
    body.set_margin_bottom(18);
    body.set_margin_start(18);
    body.set_margin_end(18);
    let scroll = gtk::ScrolledWindow::builder().child(&body).vexpand(true).build();
    tv.set_content(Some(&scroll));
    dialog.set_child(Some(&tv));

    let full = corebuild::full_backup(&backups, b.computer, &chips);
    body.append(&label(
        &format!(
            "Builds coreboot {} for your {}, starting from your own backup: the flash descriptor, Intel ME and network firmware (with this computer's network address) are taken from it unchanged. It's built in a container with coreboot's own tools, checked, then offered to the write step below, which still asks you to type FLASH.",
            corebuild::CB_TAG,
            b.name
        ),
        false,
    ));
    body.append(&label("The first build downloads about 3 GB and takes 10 to 30 minutes. coreboot is a different kind of BIOS: keep your backups, and know how to put one back with the clip before you try it.", true));
    body.append(&label("Heads and Libreboot aren't built here. Libreboot has ready-made images (use \u{201c}Write a firmware file\u{201d}); Heads is its own project (osresearch.net).", true));

    let ok_board = gtk::CheckButton::with_label(if b.confirm.is_empty() { "" } else { b.confirm });
    if !b.confirm.is_empty() {
        body.append(&ok_board);
    }

    let group = adw::PreferencesGroup::new();
    let payloads = gtk::StringList::new(&["SeaBIOS: starts almost any system (recommended)", "UEFI (edk2): for systems that need UEFI"]);
    let payload = adw::ComboRow::builder().title("How it starts systems").model(&payloads).build();
    group.add(&payload);
    let pic_row = adw::ActionRow::builder().title("Boot picture (optional)").subtitle("Shown while the computer starts. PNG or JPEG, up to 10 MB; it's fitted to 1024\u{d7}768.").build();
    let pick = gtk::Button::with_label("Choose\u{2026}");
    pick.set_valign(gtk::Align::Center);
    let clear = gtk::Button::with_label("None");
    clear.set_valign(gtk::Align::Center);
    pic_row.add_suffix(&pick);
    pic_row.add_suffix(&clear);
    group.add(&pic_row);
    body.append(&group);
    let preview = gtk::Picture::builder().height_request(180).can_shrink(true).visible(false).build();
    body.append(&preview);

    let shares = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let save = gtk::Button::with_label("Save this setup\u{2026}");
    let load = gtk::Button::with_label("Load a setup\u{2026}");
    shares.append(&save);
    shares.append(&load);
    body.append(&shares);
    body.append(&label("A saved setup holds only the computer, how it starts and whether there's a picture, so it's safe to share. The picture itself isn't included.", true));

    let go = gtk::Button::with_label("Build");
    go.add_css_class("pill");
    go.add_css_class("suggested-action");
    go.set_halign(gtk::Align::Start);
    let cancel = gtk::Button::with_label("Cancel the build");
    cancel.add_css_class("pill");
    cancel.set_visible(false);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&go);
    buttons.append(&cancel);
    body.append(&buttons);
    let status = label("", false);
    body.append(&status);
    let log = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).build();
    let log_scroll = gtk::ScrolledWindow::builder().child(&log).min_content_height(220).visible(false).build();
    body.append(&log_scroll);
    let use_it = gtk::Button::with_label("Use this image");
    use_it.add_css_class("pill");
    use_it.add_css_class("suggested-action");
    use_it.set_visible(false);
    body.append(&use_it);

    match (&full, engine()) {
        (None, _) => {
            status.set_text("Back up every chip of this computer first (for a two-chip computer, both chips).");
            go.set_sensitive(false);
        }
        (_, None) => {
            status.set_text("Needs podman or docker. Install podman with your system's package manager, then open this again.");
            go.set_sensitive(false);
        }
        _ => {}
    }

    let picture: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let result: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));

    let setup_now = {
        let (payload, picture) = (payload.clone(), picture.clone());
        move || Setup { computer: b.computer.into(), payload: if payload.selected() == 1 { Payload::Uefi } else { Payload::SeaBios }, picture: picture.borrow().is_some() }
    };

    {
        let (picture, preview, status) = (picture.clone(), preview.clone(), status.clone());
        pick.connect_clicked(move |btn| {
            let filter = gtk::FileFilter::new();
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let fd = gtk::FileDialog::builder().title("Choose a boot picture").filters(&filters).build();
            let (picture, preview, status) = (picture.clone(), preview.clone(), status.clone());
            fd.open(btn.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |res| {
                let Some(path) = res.ok().and_then(|f| f.path()) else { return };
                if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX) > 10 * 1024 * 1024 {
                    status.set_text("That picture is over 10 MB. Choose a smaller one.");
                    return;
                }
                // Decoded here, then saved again as a plain PNG: only a picture that opens is used.
                let Ok(texture) = gdk::Texture::from_filename(&path) else {
                    status.set_text("That file doesn't open as a picture.");
                    return;
                };
                let tmp = Dirs::data().join("coreboot-builds");
                if private_dir(&tmp).is_err() {
                    return;
                }
                let clean = tmp.join("picture.png");
                if texture.save_to_png(&clean).is_err() {
                    status.set_text("Couldn't prepare that picture.");
                    return;
                }
                preview.set_paintable(Some(&texture));
                preview.set_visible(true);
                status.set_text(&format!("Picture: {}\u{d7}{}", texture.width(), texture.height()));
                *picture.borrow_mut() = Some(clean);
            });
        });
    }
    {
        let (picture, preview) = (picture.clone(), preview.clone());
        clear.connect_clicked(move |_| {
            *picture.borrow_mut() = None;
            preview.set_visible(false);
        });
    }
    {
        let setup_now = setup_now.clone();
        let status = status.clone();
        save.connect_clicked(move |btn| {
            let text = setup_now().to_json();
            let fd = gtk::FileDialog::builder().title("Save the setup").initial_name(format!("coreboot-{}.json", b.computer)).build();
            let status = status.clone();
            fd.save(btn.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |res| {
                if let Some(p) = res.ok().and_then(|f| f.path()) {
                    status.set_text(&match std::fs::write(&p, text.as_bytes()) {
                        Ok(()) => format!("Saved to {}.", p.display()),
                        Err(e) => format!("Couldn't save: {e}"),
                    });
                }
            });
        });
    }
    {
        let (payload, status) = (payload.clone(), status.clone());
        load.connect_clicked(move |btn| {
            let fd = gtk::FileDialog::builder().title("Load a setup").build();
            let (payload, status) = (payload.clone(), status.clone());
            fd.open(btn.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |res| {
                let Some(p) = res.ok().and_then(|f| f.path()) else { return };
                let text = std::fs::read(&p).ok().filter(|d| d.len() < 4096).and_then(|d| String::from_utf8(d).ok()).unwrap_or_default();
                match Setup::from_json(&text) {
                    Ok(s) if s.computer == b.computer => {
                        payload.set_selected(u32::from(s.payload == Payload::Uefi));
                        status.set_text(if s.picture { "Setup loaded. It used a boot picture: choose one if you want one." } else { "Setup loaded." });
                    }
                    Ok(s) => status.set_text(&format!("That setup is for another computer ({}).", s.computer)),
                    Err(e) => status.set_text(&e),
                }
            });
        });
    }
    {
        let c = cancel.clone();
        cancel.connect_clicked(move |_| {
            c.set_sensitive(false);
            if let Some(e) = engine() {
                let _ = std::process::Command::new(e.program()).args(["kill", NAME]).status();
            }
        });
    }
    {
        let (status, log, log_scroll, cancel, use_it, result, ok_board) = (status.clone(), log.clone(), log_scroll.clone(), cancel.clone(), use_it.clone(), result.clone(), ok_board.clone());
        go.connect_clicked(move |go| {
            if !b.confirm.is_empty() && !ok_board.is_active() {
                status.set_text("Tick the box above first.");
                return;
            }
            let Some((backup, _)) = full.clone() else { return };
            go.set_sensitive(false);
            cancel.set_visible(true);
            cancel.set_sensitive(true);
            use_it.set_visible(false);
            log_scroll.set_visible(true);
            log.buffer().set_text("");
            status.set_text("Building\u{2026}");
            let setup = setup_now();
            let pic = picture.borrow().clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let r = run(b, &setup, &backup, pic.as_deref(), &tx);
                let _ = tx.send(Msg::Done(r));
            });
            let (status, log, cancel, use_it, result, go) = (status.clone(), log.clone(), cancel.clone(), use_it.clone(), result.clone(), go.clone());
            glib::timeout_add_local(Duration::from_millis(150), move || {
                let buf = log.buffer();
                for m in rx.try_iter() {
                    match m {
                        Msg::Line(l) => {
                            buf.insert(&mut buf.end_iter(), &format!("{l}\n"));
                            // Keep the last 2000 lines.
                            if buf.line_count() > 2000 {
                                let mut start = buf.start_iter();
                                let mut cut = buf.iter_at_line(buf.line_count() - 2000).unwrap_or(buf.start_iter());
                                buf.delete(&mut start, &mut cut);
                            }
                            log.scroll_to_iter(&mut buf.end_iter(), 0.0, false, 0.0, 1.0);
                        }
                        Msg::Done(r) => {
                            cancel.set_visible(false);
                            go.set_sensitive(true);
                            match r {
                                Ok(p) => {
                                    status.set_text(&format!("Built and checked: {}. Press \u{201c}Use this image\u{201d}, then type FLASH in the write step.", p.display()));
                                    *result.borrow_mut() = Some(p);
                                    use_it.set_visible(true);
                                }
                                Err(e) => status.set_text(&e),
                            }
                            return glib::ControlFlow::Break;
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        });
    }
    {
        let d = dialog.clone();
        use_it.connect_clicked(move |_| {
            if let Some(p) = result.borrow().clone() {
                d.close();
                use_image(p);
            }
        });
    }
    dialog.present(Some(parent));
}
