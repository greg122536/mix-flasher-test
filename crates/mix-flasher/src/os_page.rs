//! "Install a system": pick an operating system, where it goes (a USB stick, or the Pi helper
//! that acts as the other computer's keyboard, mouse and USB drive), optionally hands-off
//! settings for Ubuntu Server, then one button downloads, checks, writes and checks again.
//! Laid out like Raspberry Pi Imager: system, storage, settings, write.

use adw::prelude::*;
use fb_core::autoinstall;
use fb_core::disks::{self, Disk};
use fb_core::helper;
use fb_core::install::{sha256_file, Dirs};
use fb_core::oslist::{self, Image, Kind, Os, Source};
use fb_core::oswrite;
use fb_core::pihelper::{self, Start};
use fb_core::runner;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone)]
enum Choice {
    None,
    Catalog(&'static Os),
    File(PathBuf),
    Url(String),
}

pub(crate) enum Msg {
    Status(String),
    Progress(Option<f64>),
    Line(String),
    Done(Result<String, String>),
}

/// Where the SHA-256 of a file of the person's own stands.
#[derive(Clone)]
enum HashState {
    Running,
    Done(String),
    Failed(String),
}

/// A file of the person's own that was chosen: its check, and its SHA-256 once read.
#[derive(Clone)]
struct OwnFile {
    info: oswrite::OwnImage,
    hash: HashState,
}

const MISMATCH: &str = "This file isn't the one with that SHA-256. It may be damaged, or not the system its makers published. Nothing will be written. Download it again, or check the SHA-256.";

/// The hands-off answers, as typed.
struct Hands {
    host: String,
    user: String,
    pass: String,
    keys: Vec<String>,
    disk: Option<autoinstall::DiskMatch>,
}

/// Where on the Pi a job goes: started now, or kept for the Pi to start.
struct PiJob {
    target: String,
    keep: Option<(Start, u64)>,
    key: String,
}

struct St {
    choice: Choice,
    disks: Vec<Disk>,
    busy: bool,
    /// Set for a chosen file of the person's own; `own_gen` lets a late hash result be ignored.
    own: Option<OwnFile>,
    own_gen: u32,
}

pub struct OsPage {
    pub widget: gtk::Widget,
    st: RefCell<St>,
    chosen: gtk::Label,
    clear_os: RefCell<Option<Box<dyn Fn()>>>,
    url: gtk::Entry,
    url_sha: gtk::Entry,
    // a file of the person's own
    own_box: gtk::Box,
    own_sha: gtk::Entry,
    own_bar: gtk::ProgressBar,
    own_note: gtk::Label,
    // hands-off
    hands_group: adw::PreferencesGroup,
    hands_on: adw::SwitchRow,
    host: adw::EntryRow,
    user: adw::EntryRow,
    pass1: adw::PasswordEntryRow,
    pass2: adw::PasswordEntryRow,
    keys: gtk::TextView,
    erase: adw::EntryRow,
    disk_model: adw::EntryRow,
    disk_gb: adw::EntryRow,
    // a job the Pi keeps and runs on its own
    pi_keep: gtk::CheckButton,
    pi_unlock: gtk::DropDown,
    pi_expiry: gtk::DropDown,
    boot_brand: gtk::DropDown,
    // where
    to_pi: gtk::CheckButton,
    drive: gtk::DropDown,
    pi_addr: gtk::Entry,
    pi_box: gtk::Box,
    pi_status: gtk::Label,
    pi_images: gtk::DropDown,
    // go
    go: gtk::Button,
    hint: gtk::Label,
    status: gtk::Label,
    bar: gtk::ProgressBar,
    log: gtk::TextView,
    after: gtk::Label,
}

impl OsPage {
    #[allow(clippy::too_many_lines)]
    pub fn new() -> Rc<OsPage> {
        let col = gtk::Box::new(gtk::Orientation::Vertical, 18);
        col.set_margin_top(24);
        col.set_margin_bottom(24);
        col.set_margin_start(24);
        col.set_margin_end(24);
        col.append(&gtk::Label::builder().label("Install a system on another computer").xalign(0.0).wrap(true).css_classes(["title-1"]).build());
        col.append(&gtk::Label::builder().label("Pick a system and where it goes. Mix Flasher downloads it, checks it against the checksum its makers publish, writes it, and reads it back to be sure.").xalign(0.0).wrap(true).css_classes(["dim-label"]).build());

        // 1. What
        // One fold per kind (Servers, Desktops, Tools), names sorted automatically. Choosing a
        // row selects it; rows carry the system's id as their name.
        let os_list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        let os_rows: Rc<RefCell<Vec<(adw::ActionRow, &'static Os)>>> = Rc::default();
        let folds: Rc<crate::fold::Folds> = Rc::default();
        let groups = fb_core::sorting::group(oslist::LIST.iter().collect::<Vec<&'static Os>>(), &[Kind::Server, Kind::Desktop, Kind::Tools], |k| k.name().to_string(), |o| o.kind, |o| o.name.to_string());
        for (kind, list) in groups {
            let fold = folds.make(kind.name(), list.len(), kind == Kind::Server, false);
            for o in list {
                let row = adw::ActionRow::builder().title(o.name).subtitle(o.about).activatable(true).build();
                let tick = gtk::Image::from_icon_name("object-select-symbolic");
                tick.set_visible(false);
                row.add_suffix(&tick);
                if matches!(o.source, Source::Page { .. }) {
                    row.add_suffix(&gtk::Label::builder().label("from its site").css_classes(["dim-label", "caption"]).build());
                }
                os_rows.borrow_mut().push((row.clone(), o));
                fold.add_row(&row);
            }
            os_list.append(&fold);
        }
        let chosen = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["heading"]).build();
        let file_btn = gtk::Button::with_label("Use a file on this computer\u{2026}");
        let url = gtk::Entry::builder().placeholder_text("Or an https address of an .iso").hexpand(true).build();
        let url_sha = gtk::Entry::builder().placeholder_text("Its SHA-256 (from the site)").width_chars(24).build();
        let other = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        other.append(&file_btn);
        other.append(&url);
        other.append(&url_sha);
        // A file of the person's own: its SHA-256 is optional, but without one the file can't be checked.
        let own_sha = gtk::Entry::builder().placeholder_text("Paste the 64-letter SHA-256 here").hexpand(true).build();
        let own_bar = gtk::ProgressBar::builder().show_text(true).visible(false).build();
        let own_note = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let own_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        own_box.set_visible(false);
        own_box.append(&gtk::Label::builder().label("SHA-256 from the publisher (recommended)").xalign(0.0).css_classes(["dim-label"]).build());
        own_box.append(&own_sha);
        own_box.append(&own_bar);
        own_box.append(&own_note);
        let sec1 = section("1. What to install", &[os_list.clone().upcast(), other.upcast(), chosen.clone().upcast(), own_box.clone().upcast()]);
        col.append(&sec1);

        // 2. Hands-off
        let hands_group = adw::PreferencesGroup::builder().title("2. Set it up for me (Ubuntu Server)").description("Your computer name, user, password and SSH are put in before writing. It then installs by itself, with nothing to answer, and turns off when it's done.").build();
        let hands_on = adw::SwitchRow::builder().title("Hands-off install").subtitle("Erases the biggest disk of the computer it starts on, without asking").build();
        let host = adw::EntryRow::builder().title("Computer name").text("homeserver").build();
        let user = adw::EntryRow::builder().title("Your user name").build();
        let pass1 = adw::PasswordEntryRow::builder().title("Password").build();
        let pass2 = adw::PasswordEntryRow::builder().title("Password again").build();
        let keys = gtk::TextView::builder().monospace(true).wrap_mode(gtk::WrapMode::Char).height_request(54).top_margin(6).left_margin(6).build();
        let use_key = gtk::Button::builder().label("Use this computer's SSH key").css_classes(["flat"]).halign(gtk::Align::Start).build();
        let erase = adw::EntryRow::builder().title(format!("Type {} to agree the other computer's disk is wiped", autoinstall::CONFIRM)).build();
        let disk_model = adw::EntryRow::builder().title("Only this disk: part of its model name (optional)").build();
        let disk_gb = adw::EntryRow::builder().title("Only this disk: its size in GB, such as 500 (optional)").build();
        hands_group.add(&hands_on);
        for r in [host.clone().upcast::<gtk::Widget>(), user.clone().upcast(), pass1.clone().upcast(), pass2.clone().upcast()] {
            hands_group.add(&r);
        }
        let keybox = gtk::Box::new(gtk::Orientation::Vertical, 4);
        keybox.set_margin_top(8);
        keybox.append(&gtk::Label::builder().label("SSH public keys allowed to log in (optional, one per line):").xalign(0.0).css_classes(["dim-label"]).build());
        let kf = gtk::Frame::new(None);
        kf.set_child(Some(&keys));
        keybox.append(&kf);
        keybox.append(&use_key);
        hands_group.add(&keybox);
        hands_group.add(&disk_model);
        hands_group.add(&disk_gb);
        hands_group.add(&erase);
        hands_group.set_visible(false);
        col.append(&hands_group);

        // 3. Where
        let to_usb = gtk::CheckButton::with_label("A USB stick or SD card plugged into this computer");
        let to_pi = gtk::CheckButton::with_label("The Pi helper (a Raspberry Pi plugged into the other computer as its keyboard, mouse and USB drive)");
        to_pi.set_group(Some(&to_usb));
        to_usb.set_active(true);
        let drive = gtk::DropDown::from_strings(&["Plug in a USB stick\u{2026}"]);
        drive.set_halign(gtk::Align::Start);
        let pi_addr = gtk::Entry::builder().placeholder_text("pi@raspberrypi.local").width_chars(30).build();
        let setup_pi = gtk::Button::with_label("Set up the Pi (once)\u{2026}");
        let check_pi = gtk::Button::with_label("Check the Pi");
        let pi_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        pi_row.append(&pi_addr);
        pi_row.append(&check_pi);
        pi_row.append(&setup_pi);
        let pi_status = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        let pi_images = gtk::DropDown::from_strings(&[]);
        let pi_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        pi_box.append(&pi_row);
        pi_box.append(&gtk::Label::builder().label("New helper? Make its SD card on the Pi helper page. Pi Zero and Zero 2 W: use the USB port marked \u{201c}USB\u{201d} (not PWR) to the other computer. Pi 4 / Pi 5: the USB-C port. CM4: the IO board's micro-USB port. A Pi 3 or 3B+ can't do this.").xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
        pi_box.append(&pi_status);
        let pi_now = gtk::CheckButton::with_label("Start it from here: the Pi does nothing until you press the button below");
        let pi_keep = gtk::CheckButton::with_label("Load it onto a \u{201c}carries everything\u{201d} helper, to run on its own after a deliberate start");
        pi_keep.set_group(Some(&pi_now));
        pi_now.set_active(true);
        let pi_unlock = gtk::DropDown::from_strings(&["Start with the button (hold 3 seconds)", "Start by typing a code on a keyboard in the Pi (Pi 4 / Pi 5)"]);
        let pi_expiry = gtk::DropDown::from_strings(&pihelper::EXPIRY.iter().map(|(n, _)| *n).collect::<Vec<_>>());
        pi_expiry.set_selected(1);
        let cancel_job = gtk::Button::with_label("Throw away the job on the Pi");
        let job_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        job_row.append(&pi_unlock);
        job_row.append(&gtk::Label::new(Some("Usable for:")));
        job_row.append(&pi_expiry);
        job_row.append(&cancel_job);
        job_row.set_visible(false);
        pi_box.append(&pi_now);
        pi_box.append(&pi_keep);
        pi_box.append(&job_row);
        pi_box.set_visible(false);
        let sec3 = section("3. Where it goes", &[to_usb.clone().upcast(), drive.clone().upcast(), to_pi.clone().upcast(), pi_box.clone().upcast()]);
        col.append(&sec3);

        // Go
        let go = gtk::Button::builder().label("Download and write").css_classes(["pill", "suggested-action"]).halign(gtk::Align::Start).build();
        let hint = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let bar = gtk::ProgressBar::builder().show_text(true).visible(false).build();
        let log = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(6).left_margin(6).build();
        let exp = gtk::Expander::builder().label("Details").child(&gtk::ScrolledWindow::builder().child(&log).height_request(140).build()).build();
        let after = gtk::Label::builder().xalign(0.0).wrap(true).use_markup(true).visible(false).build();
        col.append(&section("4. Write", &[go.clone().upcast(), hint.clone().upcast(), status.clone().upcast(), bar.clone().upcast(), exp.upcast(), after.clone().upcast()]));

        // Pi remote control
        let remote = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let brand = gtk::DropDown::from_strings(&oswrite::BOOT_KEYS.iter().map(|(b, _, _)| *b).collect::<Vec<_>>());
        let brand_text = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let press_boot = gtk::Button::with_label("Keep pressing it for 20 s");
        let r1 = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        r1.append(&gtk::Label::new(Some("Boot-menu key for:")));
        r1.append(&brand);
        r1.append(&press_boot);
        remote.append(&r1);
        remote.append(&brand_text);
        let drive_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let attach = gtk::Button::with_label("Plug in as USB drive");
        let detach = gtk::Button::with_label("Unplug the drive");
        drive_row.append(&gtk::Label::new(Some("Drive:")));
        drive_row.append(&pi_images);
        drive_row.append(&attach);
        drive_row.append(&detach);
        remote.append(&drive_row);
        let keys_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for (label, key) in [("Enter", "ENTER"), ("Esc", "ESC"), ("Tab", "TAB"), ("\u{2191}", "UP"), ("\u{2193}", "DOWN"), ("\u{2190}", "LEFT"), ("\u{2192}", "RIGHT"), ("Space", "SPACE"), ("Ctrl+Alt+Del", "ctrl+alt+delete")] {
            let b = gtk::Button::with_label(label);
            b.set_widget_name(key);
            keys_row.append(&b);
        }
        remote.append(&keys_row);
        let type_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let type_text = gtk::Entry::builder().placeholder_text("Text to type on the other computer").hexpand(true).build();
        let type_btn = gtk::Button::with_label("Type it");
        type_row.append(&type_text);
        type_row.append(&type_btn);
        remote.append(&type_row);
        let mouse_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        mouse_row.append(&gtk::Label::new(Some("Mouse:")));
        for (label, dx, dy) in [("\u{2190}", -40, 0), ("\u{2191}", 0, -40), ("\u{2193}", 0, 40), ("\u{2192}", 40, 0)] {
            let b = gtk::Button::with_label(label);
            b.set_widget_name(&format!("{dx},{dy}"));
            mouse_row.append(&b);
        }
        let lclick = gtk::Button::with_label("Click");
        let rclick = gtk::Button::with_label("Right-click");
        mouse_row.append(&lclick);
        mouse_row.append(&rclick);
        remote.append(&mouse_row);
        let remote_group = section("Control the other computer (Pi helper)", &[remote.clone().upcast()]);
        remote_group.set_visible(false);
        col.append(&remote_group);

        let clamp = adw::Clamp::builder().maximum_size(980).child(&col).build();
        let widget = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build().upcast();
        let page = Rc::new(OsPage {
            widget,
            st: RefCell::new(St { choice: Choice::None, disks: Vec::new(), busy: false, own: None, own_gen: 0 }),
            chosen,
            clear_os: RefCell::new(None),
            url,
            url_sha,
            own_box,
            own_sha,
            own_bar,
            own_note,
            hands_group,
            hands_on,
            host,
            user,
            pass1,
            pass2,
            keys,
            erase,
            disk_model,
            disk_gb,
            pi_keep,
            pi_unlock,
            pi_expiry,
            boot_brand: brand.clone(),
            to_pi,
            drive,
            pi_addr,
            pi_box,
            pi_status,
            pi_images,
            go,
            hint,
            status,
            bar,
            log,
            after,
        });

        // ----- wiring -----
        for (row, o) in os_rows.borrow().iter() {
            let (p, rows, me) = (page.clone(), os_rows.clone(), row.clone());
            let o: &'static Os = o;
            row.connect_activated(move |_| {
                for (r, _) in rows.borrow().iter() {
                    let on = r == &me;
                    if on { r.add_css_class("accent") } else { r.remove_css_class("accent") }
                    // The tick image is the first suffix added.
                    if let Some(img) = find_image(r) {
                        img.set_visible(on);
                    }
                }
                p.choose(Choice::Catalog(o));
            });
        }
        {
            let rows = os_rows.clone();
            *page.clear_os.borrow_mut() = Some(Box::new(move || {
                for (r, _) in rows.borrow().iter() {
                    r.remove_css_class("accent");
                    if let Some(img) = find_image(r) {
                        img.set_visible(false);
                    }
                }
            }));
        }
        {
            let p = page.clone();
            file_btn.connect_clicked(move |b| {
                let f = gtk::FileFilter::new();
                f.add_pattern("*.iso");
                f.add_pattern("*.img");
                f.set_name(Some("System images (.iso, .img)"));
                let filters = gio::ListStore::new::<gtk::FileFilter>();
                filters.append(&f);
                let d = gtk::FileDialog::builder().title("Choose a system image").filters(&filters).build();
                let p = p.clone();
                d.open(b.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |res| {
                    if let Some(path) = res.ok().and_then(|f| f.path()) {
                        p.clear_choice();
                        p.choose(Choice::File(path));
                    }
                });
            });
        }
        {
            let p = page.clone();
            page.url.connect_changed(move |e| {
                let t = e.text().trim().to_string();
                if !t.is_empty() {
                    p.clear_choice();
                    p.choose(Choice::Url(t));
                }
            });
        }
        let refresh = {
            let p = page.clone();
            move || p.refresh()
        };
        for w in [page.url_sha.clone(), page.own_sha.clone(), page.pi_addr.clone()] {
            let r = refresh.clone();
            w.connect_changed(move |_| r());
        }
        for w in [page.host.clone(), page.user.clone(), page.erase.clone(), page.disk_model.clone(), page.disk_gb.clone()] {
            let r = refresh.clone();
            w.connect_changed(move |_| r());
        }
        for w in [page.pass1.clone(), page.pass2.clone()] {
            let r = refresh.clone();
            w.connect_changed(move |_| r());
        }
        {
            let r = refresh.clone();
            page.keys.buffer().connect_changed(move |_| r());
        }
        {
            let p = page.clone();
            let fields: Vec<gtk::Widget> = vec![page.host.clone().upcast(), page.user.clone().upcast(), page.pass1.clone().upcast(), page.pass2.clone().upcast(), keybox.clone().upcast(), page.disk_model.clone().upcast(), page.disk_gb.clone().upcast(), page.erase.clone().upcast()];
            for f in &fields {
                f.set_visible(false);
            }
            page.hands_on.connect_active_notify(move |s| {
                for f in &fields {
                    f.set_visible(s.is_active());
                }
                p.refresh();
            });
        }
        {
            let (r, row) = (refresh.clone(), job_row.clone());
            page.pi_keep.connect_toggled(move |b| {
                row.set_visible(b.is_active());
                r();
            });
        }
        {
            let p = page.clone();
            cancel_job.connect_clicked(move |_| p.pi_cmd(vec!["job-cancel".into()], "The job on the Pi is gone."));
        }
        {
            let r = refresh.clone();
            page.drive.connect_selected_notify(move |_| r());
        }
        {
            let (p, rg) = (page.clone(), remote_group.clone());
            page.to_pi.connect_toggled(move |b| {
                p.pi_box.set_visible(b.is_active());
                p.drive.set_sensitive(!b.is_active());
                rg.set_visible(b.is_active());
                p.refresh();
            });
        }
        {
            let p = page.clone();
            use_key.connect_clicked(move |_| {
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                let found = ["id_ed25519.pub", "id_ecdsa.pub", "id_rsa.pub"].iter().find_map(|f| std::fs::read_to_string(home.join(".ssh").join(f)).ok());
                match found {
                    Some(k) => p.keys.buffer().set_text(k.trim()),
                    None => p.hint.set_text("This computer has no SSH key yet. Make one with: ssh-keygen -t ed25519"),
                }
            });
        }
        {
            let p = page.clone();
            setup_pi.connect_clicked(move |_| p.setup_pi());
        }
        {
            let p = page.clone();
            check_pi.connect_clicked(move |_| p.check_pi());
        }
        {
            let p = page.clone();
            page.go.connect_clicked(move |b| p.confirm(b));
        }
        {
            let bt = brand_text.clone();
            let show = move |i: u32| {
                if let Some((_, text, key)) = oswrite::BOOT_KEYS.get(i as usize) {
                    bt.set_text(&format!("Turn the other computer on and press {text}{}", if key.is_some() { ". Or let the Pi press it: press the button, then turn the computer on." } else { ". (The Pi can't do this one for you.)" }));
                }
            };
            show(0);
            brand.connect_selected_notify(move |d| show(d.selected()));
        }
        {
            let (p, brand) = (page.clone(), brand.clone());
            press_boot.connect_clicked(move |_| {
                if let Some((_, _, Some(key))) = oswrite::BOOT_KEYS.get(brand.selected() as usize) {
                    p.pi_cmd(vec!["key".into(), (*key).into(), "130".into()], &format!("Pressing {key} for 20 seconds: turn the other computer on now."));
                }
            });
        }
        {
            let p = page.clone();
            attach.connect_clicked(move |_| {
                if let Some(name) = p.pi_images.selected_item().and_downcast::<gtk::StringObject>().map(|s| s.string().to_string()) {
                    p.pi_cmd(vec!["attach".into(), name.clone()], &format!("{name} is now plugged into the other computer as a USB drive."));
                }
            });
        }
        {
            let p = page.clone();
            detach.connect_clicked(move |_| p.pi_cmd(vec!["detach".into()], "The pretend USB drive is unplugged."));
        }
        let mut child = keys_row.first_child();
        while let Some(c) = child {
            if let Some(b) = c.downcast_ref::<gtk::Button>() {
                let p = page.clone();
                b.connect_clicked(move |b| p.pi_cmd(vec!["key".into(), b.widget_name().to_string()], ""));
            }
            child = c.next_sibling();
        }
        let mut child = mouse_row.first_child();
        while let Some(c) = child {
            if let Some(b) = c.downcast_ref::<gtk::Button>() {
                if let Some((dx, dy)) = b.widget_name().split_once(',').map(|(a, b)| (a.to_string(), b.to_string())) {
                    let p = page.clone();
                    b.connect_clicked(move |_| p.pi_cmd(vec!["mouse".into(), dx.clone(), dy.clone()], ""));
                }
            }
            child = c.next_sibling();
        }
        for (b, which) in [(lclick, "left"), (rclick, "right")] {
            let p = page.clone();
            b.connect_clicked(move |_| p.pi_cmd(vec!["click".into(), which.into()], ""));
        }
        {
            let (p, t) = (page.clone(), type_text.clone());
            type_btn.connect_clicked(move |_| {
                let text = t.text().to_string();
                if !text.is_empty() {
                    p.pi_cmd(vec!["type".into(), text], "Typed.");
                }
            });
        }
        page.refresh();
        page
    }

    /// Points the page at a helper that was just set up.
    pub fn use_helper(self: &Rc<Self>, address: &str, carries: bool) {
        self.pi_addr.set_text(address);
        self.to_pi.set_active(true);
        self.pi_keep.set_active(carries);
        self.check_pi();
    }

    fn clear_choice(&self) {
        if let Some(f) = self.clear_os.borrow().as_ref() {
            f();
        }
    }

    fn choose(self: &Rc<Self>, c: Choice) {
        // A file of the person's own is checked first; one that isn't a system image is refused, with the reason.
        let own = match &c {
            Choice::File(p) => match oswrite::check_own_file(p) {
                Ok(info) => Some(info),
                Err(e) => {
                    self.chosen.set_text(&e);
                    let mut st = self.st.borrow_mut();
                    st.choice = Choice::None;
                    st.own = None;
                    st.own_gen += 1;
                    drop(st);
                    self.own_box.set_visible(false);
                    self.refresh();
                    return;
                }
            },
            _ => None,
        };
        let text = match (&c, &own) {
            (Choice::Catalog(o), _) => match o.source {
                Source::Page { url } => format!("{}: its site lists the newest file. Download it there, then press \u{201c}Use a file on this computer\u{201d}.", o.name).replace("there", &format!("there ({url})")),
                _ => format!("Chosen: {}. The newest version is found when you press the button.", o.name),
            },
            (Choice::File(p), Some(info)) => format!("Chosen file: {} ({})", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), oswrite::human_size(info.bytes)),
            (Choice::Url(u), _) => format!("Chosen: {u}"),
            _ => String::new(),
        };
        if let Choice::Catalog(o) = &c {
            if let Source::Page { url } = o.source {
                let _ = gio::AppInfo::launch_default_for_uri(url, gio::AppLaunchContext::NONE);
            }
        }
        self.chosen.set_text(&text);
        let hands = matches!(&c, Choice::Catalog(o) if o.autoinstall);
        self.hands_group.set_visible(hands);
        if !hands {
            self.hands_on.set_active(false);
        }
        let file = match (&c, own) {
            (Choice::File(p), Some(info)) => Some((p.clone(), info)),
            _ => None,
        };
        {
            let mut st = self.st.borrow_mut();
            st.choice = c;
            st.own = None;
            st.own_gen += 1;
        }
        self.own_box.set_visible(file.is_some());
        self.refresh();
        if let Some((path, info)) = file {
            self.start_hash(path, info);
        }
    }

    /// Reads a chosen file once in the background, to get its SHA-256 and show progress.
    fn start_hash(self: &Rc<Self>, path: PathBuf, info: oswrite::OwnImage) {
        let gen = {
            let mut st = self.st.borrow_mut();
            st.own_gen += 1;
            st.own = Some(OwnFile { info: info.clone(), hash: HashState::Running });
            st.own_gen
        };
        self.own_bar.set_fraction(0.0);
        self.own_bar.set_text(Some("Checking the file\u{2026}"));
        self.own_bar.set_visible(true);
        let total = info.bytes.max(1) as f64;
        let (tx, rx) = mpsc::channel::<Msg>();
        std::thread::spawn(move || {
            let r = oswrite::sha256_with_progress(&path, |n| {
                let _ = tx.send(Msg::Progress(Some(n as f64 / total)));
            })
            .map_err(|e| format!("Couldn't read the file: {e}"));
            let _ = tx.send(Msg::Done(r));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || loop {
            match rx.try_recv() {
                Ok(Msg::Progress(Some(f))) => {
                    if p.st.borrow().own_gen == gen {
                        p.own_bar.set_fraction(f.clamp(0.0, 1.0));
                        p.own_bar.set_text(Some(&format!("Checking the file: {:.0}%", f * 100.0)));
                    }
                }
                Ok(Msg::Done(r)) => {
                    if p.st.borrow().own_gen == gen {
                        let hash = match r {
                            Ok(h) => HashState::Done(h),
                            Err(e) => HashState::Failed(e),
                        };
                        if let Some(o) = p.st.borrow_mut().own.as_mut() {
                            o.hash = hash;
                        }
                        p.own_bar.set_visible(false);
                        p.refresh();
                    }
                    return glib::ControlFlow::Break;
                }
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(_) => return glib::ControlFlow::Break,
            }
        });
    }

    /// What stops the chosen file of the person's own from being written: still being read, unreadable,
    /// a SHA-256 typed in that it doesn't match, or a typed SHA-256 that isn't one. `None` when fine
    /// (or when no such file is chosen).
    fn own_block(&self) -> Option<String> {
        let st = self.st.borrow();
        let o = st.own.as_ref()?;
        let h = match &o.hash {
            HashState::Running => return Some("Still checking the file. Wait for the bar to finish.".into()),
            HashState::Failed(e) => return Some(e.clone()),
            HashState::Done(h) => h,
        };
        let typed = self.own_sha.text().trim().to_lowercase();
        if typed.is_empty() {
            return None;
        }
        if !is_sha(&typed) {
            return Some("The SHA-256 should be 64 letters and digits.".into());
        }
        (&typed != h).then(|| MISMATCH.to_string())
    }

    /// The line under the file's SHA-256 box: the problem that blocks it, or the warning when nothing was typed.
    fn own_note_text(&self) -> String {
        if self.st.borrow().own.is_none() {
            return String::new();
        }
        if let Some(problem) = self.own_block() {
            return problem;
        }
        if self.own_sha.text().trim().is_empty() {
            "This file couldn't be checked: no SHA-256 was typed in. Only use files from the system's official site.".into()
        } else {
            "It matches the SHA-256 you typed.".into()
        }
    }

    /// New drive list from the 1-second scan.
    pub fn set_disks(self: &Rc<Self>, now: &[Disk]) {
        let usable: Vec<Disk> = now.iter().filter(|d| d.blocked.is_none()).cloned().collect();
        let same = {
            let st = self.st.borrow();
            st.disks.len() == usable.len() && st.disks.iter().zip(&usable).all(|(a, b)| a.name == b.name && a.bytes == b.bytes)
        };
        if same {
            return;
        }
        let names: Vec<String> = if usable.is_empty() { vec!["Plug in a USB stick or SD card\u{2026}".into()] } else { usable.iter().map(|d| format!("{} \u{2014} {} ({})", d.model, d.size_text(), d.path())).collect() };
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        self.st.borrow_mut().disks = usable;
        self.drive.set_model(Some(&gtk::StringList::new(&refs)));
        self.refresh();
    }

    /// What still stops the button, if anything.
    fn blocker(&self) -> Option<String> {
        let st = self.st.borrow();
        if st.busy {
            return Some("Working\u{2026}".into());
        }
        match &st.choice {
            Choice::None => return Some("Pick a system to install.".into()),
            Choice::Catalog(o) if matches!(o.source, Source::Page { .. }) => return Some("Download it from its site, then choose the file.".into()),
            Choice::File(_) if st.own.is_none() => return Some("Choose the file again.".into()),
            Choice::File(_) => {
                if let Some(problem) = self.own_block() {
                    return Some(problem);
                }
            }
            Choice::Url(u) if !u.starts_with("https://") => return Some("Addresses must start with https://".into()),
            Choice::Url(_) if !self.url_sha.text().trim().is_empty() && !is_sha(self.url_sha.text().trim()) => return Some("The SHA-256 should be 64 letters and digits.".into()),
            _ => {}
        }
        if self.hands_on.is_active() {
            if let Err(e) = autoinstall::check_hostname(self.host.text().trim()) {
                return Some(e);
            }
            if let Err(e) = autoinstall::check_username(self.user.text().trim()) {
                return Some(e);
            }
            if self.pass1.text().chars().count() < 8 {
                return Some("Choose a password of at least 8 characters.".into());
            }
            if self.pass1.text() != self.pass2.text() {
                return Some("The two passwords don't match.".into());
            }
            let b = self.keys.buffer();
            if let Err(e) = autoinstall::check_keys(&b.text(&b.start_iter(), &b.end_iter(), false)) {
                return Some(e);
            }
            if let Err(e) = autoinstall::DiskMatch::parse(&self.disk_model.text(), &self.disk_gb.text()) {
                return Some(e);
            }
            if self.erase.text().trim() != autoinstall::CONFIRM {
                return Some(format!("Type {} to agree the other computer's disk is wiped.", autoinstall::CONFIRM));
            }
        }
        if self.to_pi.is_active() {
            if let Err(e) = fb_core::myrepos::check_ssh_target(self.pi_addr.text().trim()) {
                return Some(if self.pi_addr.text().is_empty() { "Type the Pi's address.".into() } else { e });
            }
        } else if st.disks.is_empty() {
            return Some("Plug in a USB stick or SD card. Everything on it will be replaced.".into());
        } else if let (Choice::File(_), Some(o), Some(d)) = (&st.choice, &st.own, st.disks.get(self.drive.selected() as usize)) {
            if let Err(e) = oswrite::fits(o.info.bytes, d.bytes) {
                return Some(e);
            }
        }
        None
    }

    fn refresh(&self) {
        let b = self.blocker();
        self.go.set_sensitive(b.is_none());
        self.go.set_label(match (self.to_pi.is_active(), self.pi_keep.is_active()) {
            (false, _) => "Download and write",
            (true, false) => "Send to the Pi and start the install",
            (true, true) => "Download and load onto the Pi",
        });
        self.hint.set_text(&b.unwrap_or_else(|| if self.to_pi.is_active() && self.pi_keep.is_active() { "Ready. The Pi keeps it and does nothing until you start it there.".into() } else if self.to_pi.is_active() { "Ready. It's sent to the Pi, which shows it to the other computer as a USB drive and presses its boot-menu key.".into() } else { "Ready. Everything on the chosen drive will be replaced.".into() }));
        self.own_note.set_text(&self.own_note_text());
    }

    fn confirm(self: &Rc<Self>, anchor: &gtk::Button) {
        let (target, body) = if self.to_pi.is_active() {
            let what = if self.pi_keep.is_active() {
                "It will be copied to the Pi and checked there. The Pi keeps it until you start it on the Pi, it expires, or you throw it away."
            } else {
                "It will be copied to the Pi (unless it's there already) and checked, then the Pi starts the install. Turn on or restart the other computer when told."
            };
            let wipes = if self.hands_on.is_active() { "\n\nThis is a hands-off install: it erases a disk of the computer the Pi is plugged into." } else { "" };
            (format!("the Pi helper at {}", self.pi_addr.text().trim()), format!("{what}{wipes}"))
        } else {
            let st = self.st.borrow();
            let Some(d) = st.disks.get(self.drive.selected() as usize) else { return };
            (format!("{} ({}, {})", d.model, d.size_text(), d.path()), "Everything on this drive will be replaced. Your system will ask for your password to write it.".to_string())
        };
        let mut body = body;
        if matches!(self.st.borrow().choice, Choice::File(_)) && self.own_sha.text().trim().is_empty() {
            body.push_str("\n\nThis file couldn't be checked against a SHA-256. Only write it if it came from the system's official site.");
        }
        let to_pi = self.to_pi.is_active();
        let dialog = adw::AlertDialog::new(Some(if to_pi { "Go ahead?" } else { "Write it now?" }), Some(&format!("To: {target}\n\n{body}")));
        dialog.add_responses(&[("cancel", "Cancel"), ("go", if to_pi { "Go" } else { "Write" })]);
        dialog.set_response_appearance("go", if self.to_pi.is_active() { adw::ResponseAppearance::Suggested } else { adw::ResponseAppearance::Destructive });
        dialog.set_close_response("cancel");
        let p = self.clone();
        dialog.connect_response(None, move |_, r| {
            if r == "go" {
                p.run();
            }
        });
        dialog.present(Some(anchor));
    }

    fn run(self: &Rc<Self>) {
        let choice = self.st.borrow().choice.clone();
        let disk = if self.to_pi.is_active() { None } else { self.st.borrow().disks.get(self.drive.selected() as usize).cloned() };
        let pi = if self.to_pi.is_active() {
            let keep = if self.pi_keep.is_active() {
                let start = if self.pi_unlock.selected() == 1 { Start::new_code() } else { Ok(Start::Button) };
                match start {
                    Ok(s) => Some((s, pihelper::EXPIRY[(self.pi_expiry.selected() as usize).min(pihelper::EXPIRY.len() - 1)].1)),
                    Err(e) => return self.status.set_text(&e),
                }
            } else {
                None
            };
            // The boot-menu key for the chosen maker; F12 where there is none to press.
            let key = oswrite::BOOT_KEYS.get(self.boot_brand.selected() as usize).and_then(|b| b.2).unwrap_or("F12").to_string();
            Some(PiJob { target: self.pi_addr.text().trim().to_string(), keep, key })
        } else {
            None
        };
        let url_sha = self.url_sha.text().trim().to_lowercase();
        let own = self.st.borrow().own.clone();
        let hands = if self.hands_on.is_active() {
            let b = self.keys.buffer();
            Some(Hands {
                host: self.host.text().trim().to_string(),
                user: self.user.text().trim().to_string(),
                pass: self.pass1.text().to_string(),
                keys: autoinstall::check_keys(&b.text(&b.start_iter(), &b.end_iter(), false)).unwrap_or_default(),
                disk: autoinstall::DiskMatch::parse(&self.disk_model.text(), &self.disk_gb.text()).ok().flatten(),
            })
        } else {
            None
        };
        self.pass1.set_text("");
        self.pass2.set_text("");
        self.st.borrow_mut().busy = true;
        self.refresh();
        self.log.buffer().set_text("");
        self.after.set_visible(false);
        self.bar.set_visible(true);
        let (tx, rx) = mpsc::channel::<Msg>();
        std::thread::spawn(move || {
            let r = job(&tx, choice, disk, pi, &url_sha, hands, own);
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
                    p.st.borrow_mut().busy = false;
                    p.bar.set_visible(false);
                    match r {
                        Ok(next) => {
                            p.status.set_markup("<b>Done and checked.</b>");
                            p.after.set_markup(&next);
                            p.after.set_visible(true);
                            if p.to_pi.is_active() {
                                p.check_pi();
                            }
                        }
                        Err(e) => p.status.set_text(&e),
                    }
                    p.refresh();
                    return glib::ControlFlow::Break;
                }
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(_) => return glib::ControlFlow::Break,
            }
        });
    }

    fn setup_pi(self: &Rc<Self>) {
        let t = self.pi_addr.text().trim().to_string();
        if let Err(e) = fb_core::myrepos::check_ssh_target(&t) {
            self.pi_status.set_text(&e);
            return;
        }
        let agent = Dirs::standard().work.join("fb-helper");
        if let Err(e) = std::fs::create_dir_all(agent.parent().unwrap_or(Path::new("."))).and_then(|()| std::fs::write(&agent, helper::AGENT)) {
            self.pi_status.set_text(&e.to_string());
            return;
        }
        match crate::github_page::open_terminal(&helper::setup_script(&t, &agent)) {
            Ok(()) => self.pi_status.set_text("Follow the terminal. When the Pi has restarted, press \u{201c}Check the Pi\u{201d}."),
            Err(e) => self.pi_status.set_text(&e),
        }
    }

    fn check_pi(self: &Rc<Self>) {
        let t = self.pi_addr.text().trim().to_string();
        self.pi_status.set_text("Asking the Pi\u{2026}");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(helper::run(&t, &["status"]));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || match rx.try_recv() {
            Ok(Ok(out)) => {
                match helper::parse_status(&out) {
                    Some(s) => {
                        let refs: Vec<&str> = s.images.iter().map(String::as_str).collect();
                        p.pi_images.set_model(Some(&gtk::StringList::new(&refs)));
                        if let Some(i) = s.images.iter().position(|n| *n == s.drive) {
                            p.pi_images.set_selected(u32::try_from(i).unwrap_or(0));
                        }
                        // A "controlled" helper keeps no jobs.
                        p.pi_keep.set_sensitive(s.kind == "carries");
                        if s.kind != "carries" {
                            p.pi_keep.set_active(false);
                            if let Some(first) = p.pi_keep.prev_sibling().and_downcast::<gtk::CheckButton>() {
                                first.set_active(true);
                            }
                        }
                        let job = if s.job.is_empty() { String::new() } else { format!("\n{}", s.job) };
                        let text = if !s.gadget {
                            "The Pi is set up but its USB gadget mode isn't on yet: restart the Pi.".to_string()
                        } else if s.connected {
                            format!("Connected to the other computer.{}", if s.drive.is_empty() { String::new() } else { format!(" Showing {} as a USB drive.", s.drive) })
                        } else {
                            "Ready, but not plugged into the other computer (or it's off). Use the Pi's USB data port.".to_string()
                        };
                        p.pi_status.set_text(&format!("{text}{job}"));
                    }
                    None => p.pi_status.set_text("The Pi answered something Mix Flasher didn't understand."),
                }
                glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                p.pi_status.set_text(&e);
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }

    fn pi_cmd(self: &Rc<Self>, words: Vec<String>, ok: &str) {
        let t = self.pi_addr.text().trim().to_string();
        let ok = ok.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let w: Vec<&str> = words.iter().map(String::as_str).collect();
            let _ = tx.send(helper::run(&t, &w));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(100), move || match rx.try_recv() {
            Ok(r) => {
                match r {
                    Ok(_) if !ok.is_empty() => p.pi_status.set_text(&ok),
                    Ok(_) => {}
                    Err(e) => p.pi_status.set_text(&e),
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }
}

/// The tick shown on the chosen system's row.
fn find_image(row: &adw::ActionRow) -> Option<gtk::Image> {
    let mut stack = vec![row.clone().upcast::<gtk::Widget>()];
    while let Some(w) = stack.pop() {
        if let Ok(img) = w.clone().downcast::<gtk::Image>() {
            if img.icon_name().as_deref() == Some("object-select-symbolic") {
                return Some(img);
            }
        }
        let mut c = w.first_child();
        while let Some(ch) = c {
            c = ch.next_sibling();
            stack.push(ch);
        }
    }
    None
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn section(title: &str, children: &[gtk::Widget]) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["title-4"]).build());
    for c in children {
        b.append(c);
    }
    b
}

/// Downloads `url` to `to` with curl, reporting progress, then checks the SHA-256.
pub(crate) fn download(tx: &mpsc::Sender<Msg>, url: &str, sha: Option<&str>, to: &Path) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https downloads are allowed.".into());
    }
    if let Some(h) = sha {
        if to.exists() && sha256_file(to).map(|g| g == h).unwrap_or(false) {
            let _ = tx.send(Msg::Status("Already downloaded and checked.".into()));
            return Ok(());
        }
    }
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    let total: Option<u64> = std::process::Command::new("curl")
        .args(["-sIL", "--proto", "=https", "--proto-redir", "=https", "--max-time", "20", url])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).next_back());
    let part = runner::part_file(to, sha);
    let mut child = std::process::Command::new("curl")
        .args(["-sS", "-fL", "--proto", "=https", "--proto-redir", "=https", "--retry", "3", "-C", "-", "-o"])
        .arg(&part)
        .arg(url)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start curl: {e}"))?;
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            if !st.success() {
                let mut e = String::new();
                if let Some(mut s) = child.stderr.take() {
                    use std::io::Read as _;
                    let _ = s.read_to_string(&mut e);
                }
                return Err(format!("The download stopped: {}", e.lines().last().unwrap_or("no answer")));
            }
            break;
        }
        let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let _ = tx.send(Msg::Status(format!("Downloading {name}: {} of {}", fb_core::bios::size_text(have), total.map_or("?".into(), fb_core::bios::size_text))));
        let _ = tx.send(Msg::Progress(total.map(|t| have as f64 / t.max(1) as f64)));
        std::thread::sleep(Duration::from_millis(400));
    }
    let _ = tx.send(Msg::Status("Checking the download against the published SHA-256\u{2026}".into()));
    let _ = tx.send(Msg::Progress(None));
    if let Some(h) = sha {
        let got = sha256_file(&part).map_err(|e| e.to_string())?;
        if got != h {
            let _ = std::fs::remove_file(&part);
            return Err(format!("The download doesn't match the SHA-256 its makers publish (got {got}). It was deleted; nothing was written."));
        }
        let _ = tx.send(Msg::Line(format!("SHA-256 matches: {h}")));
    }
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

/// The whole job, in the background.
fn job(tx: &mpsc::Sender<Msg>, choice: Choice, disk: Option<Disk>, pi: Option<PiJob>, url_sha: &str, hands: Option<Hands>, own: Option<OwnFile>) -> Result<String, String> {
    let dirs = Dirs::standard();
    let os_dir = dirs.cache.join("systems");
    let say = |s: &str| {
        let _ = tx.send(Msg::Status(s.to_string()));
        let _ = tx.send(Msg::Line(s.to_string()));
    };
    // 1. The image.
    let (mut image, mut sha): (PathBuf, String) = match &choice {
        Choice::Catalog(os) => {
            say(&format!("Finding the newest {}\u{2026}", os.name));
            let _ = tx.send(Msg::Progress(None));
            let Image { name, url, sha256 } = oslist::resolve(os)?;
            let _ = tx.send(Msg::Line(format!("{name}\n{url}")));
            let to = os_dir.join(fb_core::install::safe_name(&name));
            download(tx, &url, Some(&sha256), &to)?;
            (to, sha256)
        }
        Choice::Url(u) => {
            let name = fb_core::install::safe_name(u.rsplit('/').next().unwrap_or("system.iso"));
            let to = os_dir.join(if name.is_empty() { "system.iso".into() } else { name });
            let sha = (!url_sha.is_empty()).then_some(url_sha);
            if sha.is_none() {
                say("No SHA-256 was given, so the download can't be checked against its makers' one.");
            }
            download(tx, u, sha, &to)?;
            let s = match sha {
                Some(s) => s.to_string(),
                None => sha256_file(&to).map_err(|e| e.to_string())?,
            };
            (to, s)
        }
        Choice::File(p) => {
            // The SHA-256 was read when the file was chosen; the file must still be the same one.
            let Some(o) = own else { return Err("Choose the file again. Nothing was written.".into()) };
            let HashState::Done(h) = o.hash else { return Err("The file is still being checked. Nothing was written.".into()) };
            let now = oswrite::check_own_file(p)?;
            if now.bytes != o.info.bytes || now.modified != o.info.modified {
                return Err("The file changed since you chose it. Choose it again. Nothing was written.".into());
            }
            (p.clone(), h)
        }
        Choice::None => return Err("Pick a system first.".into()),
    };

    // 2. Hands-off settings.
    if let Some(Hands { host, user, pass, keys, disk }) = hands {
        say("Adding your settings for a hands-off install\u{2026}");
        let _ = tx.send(Msg::Progress(None));
        let hash = autoinstall::hash_password(&pass)?;
        drop(pass);
        let work = dirs.work.join("handsoff");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let yaml = work.join("autoinstall.yaml");
        let grub = work.join("grub.cfg");
        let settings = autoinstall::Settings { hostname: host.clone(), username: user.clone(), real_name: user.clone(), password_hash: hash, ssh_password: keys.is_empty(), ssh_keys: keys, disk };
        {
            use std::io::Write as _;
            use std::os::unix::fs::OpenOptionsExt as _;
            let _ = std::fs::remove_file(&yaml);
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&yaml).map_err(|e| e.to_string())?;
            f.write_all(autoinstall::autoinstall_yaml(&settings).as_bytes()).map_err(|e| e.to_string())?;
        }
        let run = |a: Vec<String>| -> Result<(), String> {
            let (code, out) = runner::exec_streaming(&a[0], &a[1..], None, |l| {
                let _ = tx.send(Msg::Line(l.to_string()));
            })
            .map_err(|e| format!("Couldn't start {}: {e} (install it on the Setup page)", a[0]))?;
            if code == 0 { Ok(()) } else { Err(format!("{} failed: {}", a[0], out.lines().last().unwrap_or(""))) }
        };
        let _ = std::fs::remove_file(&grub);
        run(autoinstall::extract_argv(&image, &grub))?;
        let cfg = std::fs::read_to_string(&grub).map_err(|e| e.to_string())?;
        std::fs::write(&grub, autoinstall::edit_grub(&cfg)).map_err(|e| e.to_string())?;
        let stem = image.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let out = os_dir.join(format!("{stem}-handsoff-{host}.iso"));
        let _ = std::fs::remove_file(&out);
        let r = run(autoinstall::remaster_argv(&image, &out, &yaml, &grub));
        let _ = std::fs::remove_file(&yaml);
        r?;
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o600));
        }
        say("Checking the new image\u{2026}");
        sha = sha256_file(&out).map_err(|e| e.to_string())?;
        image = out;
    }
    let bytes = std::fs::metadata(&image).map_err(|e| e.to_string())?.len();
    let name = image.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    // 3a. The Pi helper.
    if let Some(PiJob { target, keep, key }) = pi {
        return to_helper(tx, &target, keep, &key, &image, &name, &sha, bytes);
    }

    // 3b. A USB stick.
    let disk = disk.ok_or("Choose a drive.")?;
    write_to_drive(tx, &image, &name, &disk, &sha, bytes)?;
    Ok(format!(
        "<b>Next:</b> unplug the drive and plug it into the other computer. Turn it on and press its boot-menu key (Dell F12, HP F9, Lenovo F12, ASUS Esc or F8, MSI F11, Acer F12), then pick the USB drive.{}",
        hands_note(&image)
    ))
}

/// The chosen drive, checked again, written, and read back. Shared with the Pi helper's SD card.
pub(crate) fn write_to_drive(tx: &mpsc::Sender<Msg>, image: &Path, name: &str, disk: &Disk, sha: &str, bytes: u64) -> Result<(), String> {
    let say = |s: &str| {
        let _ = tx.send(Msg::Status(s.to_string()));
        let _ = tx.send(Msg::Line(s.to_string()));
    };
    oswrite::recheck(disk, &disks::scan(), bytes)?;
    say(&format!("Writing {name} to {} ({}). Your system asks for your password\u{2026}", disk.model, disk.path()));
    let _ = tx.send(Msg::Progress(Some(0.0)));
    let a = oswrite::write_argv(image, disk, bytes);
    let (code, out) = runner::exec_streaming(&a[0], &a[1..], None, |l| {
        if let Some(n) = oswrite::progress(l) {
            let _ = tx.send(Msg::Progress(Some(n as f64 / bytes.max(1) as f64)));
            let _ = tx.send(Msg::Status(format!("Writing: {} of {}", fb_core::bios::size_text(n), fb_core::bios::size_text(bytes))));
        } else if l.starts_with("Checking") {
            let _ = tx.send(Msg::Status("Reading it back to check\u{2026}".into()));
            let _ = tx.send(Msg::Progress(None));
        } else if !l.trim().is_empty() {
            let _ = tx.send(Msg::Line(l.to_string()));
        }
    })
    .map_err(|e| format!("Couldn't ask for the password: {e}"))?;
    if code == 126 || code == 127 {
        return Err("The password window was closed, so nothing was written.".into());
    }
    if let Some(l) = out.lines().find(|l| l.starts_with("REFUSED")) {
        return Err(format!("Nothing was written: {}", l.trim_start_matches("REFUSED: ")));
    }
    if code != 0 {
        return Err(format!("Writing failed: {}", out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("")));
    }
    match oswrite::read_back(&out) {
        Some(h) if h == sha => Ok(()),
        Some(_) => Err("What's on the drive doesn't match the image. The drive may be failing; try another one.".into()),
        None => Err("Couldn't read the drive back to check it.".into()),
    }
}

/// Sends the image to the Pi if it isn't there, then either starts the install or leaves it
/// there as a job the Pi starts on its own.
#[allow(clippy::too_many_arguments)]
fn to_helper(tx: &mpsc::Sender<Msg>, target: &str, keep: Option<(Start, u64)>, key: &str, image: &Path, name: &str, sha: &str, bytes: u64) -> Result<String, String> {
    let say = |s: &str| {
        let _ = tx.send(Msg::Status(s.to_string()));
        let _ = tx.send(Msg::Line(s.to_string()));
    };
    let mut sent_name = helper::image_name(name);
    say("Checking whether the Pi already has it\u{2026}");
    let _ = tx.send(Msg::Progress(None));
    if !helper::has_image(target, &sent_name, sha) {
        say("Sending it to the Pi\u{2026}");
        sent_name = helper::send_image(target, image, sha, |n| {
            let _ = tx.send(Msg::Progress(Some(n as f64 / bytes.max(1) as f64)));
        })?;
    }
    if let Some((start, lasts)) = keep {
        say("Saving the job on the Pi (it checks the image once more)\u{2026}");
        let _ = tx.send(Msg::Progress(None));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        helper::run(target, &["job-load", &pihelper::job_json(&sent_name, sha, now, lasts, &start, key)])?;
        let (signal, ground, _) = pihelper::BUTTON_PINS;
        let how = match &start {
            Start::Button => format!("hold the button (wired to pins {signal} and {ground}, see the Pi helper page) for 3 seconds"),
            Start::Code { code, .. } => format!("plug a keyboard into the Pi, type <b><big>{code}</big></b> and press Enter. Write the code down now: it isn't shown again"),
        };
        return Ok(format!(
            "<b>Loaded.</b> Plug the Pi's USB data port into the other computer and wait for its light to give two short blinks, again and again (armed; this can take a few minutes). Then {how}. As soon as the light blinks fast, restart the other computer: the Pi presses {key} for 2 minutes. If a boot menu appears, choose the USB drive with that computer's keyboard. The job works once.{}",
            hands_note(image)
        ));
    }
    say("Plugging it in as a USB drive\u{2026}");
    helper::run(target, &["attach", &sent_name])?;
    say(&format!("Turn on or restart the other computer now. The Pi is pressing {key} for 20 seconds\u{2026}"));
    let _ = tx.send(Msg::Progress(None));
    let pressed = helper::run(target, &["key", key, "130"]);
    let next = match pressed {
        Ok(_) => format!("The Pi pressed {key}. If a boot menu is showing, choose the USB drive with the arrow keys and Enter below. Missed it? Press <b>Keep pressing it</b> below and restart the computer."),
        Err(_) => "The drive is plugged in, but the Pi couldn't press keys (is its USB cable in the other computer?). Plug it in, then use <b>Keep pressing it</b> below.".to_string(),
    };
    Ok(format!("<b>Started.</b> {next}{}", hands_note(image)))
}

fn hands_note(image: &Path) -> String {
    if image.to_string_lossy().contains("-handsoff-") {
        " It then installs by itself and turns off when finished; take the drive out and turn it on. Log in with the user and password you chose (or SSH in).".into()
    } else {
        String::new()
    }
}
