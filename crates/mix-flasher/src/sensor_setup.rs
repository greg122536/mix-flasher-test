//! "Add a sensor": puts RuView on an ESP32-S3, C6 or C5 and points it at this computer.
//!
//! Order: check the board → download the pinned release and check every file against the board
//! → back up the whole board → write the firmware → write the settings (Wi-Fi, this computer's
//! address, node number). The Wi-Fi password only ever sits in a private file that's deleted
//! straight after; it never goes on a command line or in the log.

use adw::prelude::*;
use gtk::glib;
use fb_core::install::Dirs;
use fb_core::ruview::{self, Chip, Variant};
use fb_core::runner;
use std::cell::RefCell;
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

enum Msg {
    Status(String),
    Board(Result<(Chip, u64), String>),
    Done(Result<String, String>),
}

fn esptool() -> &'static str {
    if fb_core::deps::on_path("esptool") || !fb_core::deps::on_path("esptool.py") {
        "esptool"
    } else {
        "esptool.py"
    }
}

fn serial_ports() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("ttyUSB") || n.starts_with("ttyACM"))
        .map(|n| format!("/dev/{n}"))
        .collect();
    v.sort();
    v
}

/// This computer's address on the home network, found without sending anything (a UDP
/// "connect" only picks the route).
fn this_computer() -> Option<std::net::Ipv4Addr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.255.255:9").or_else(|_| s.connect("10.255.255.255:9")).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(a) if a.is_private() => Some(a),
        _ => None,
    }
}

/// A private working folder for the download and the settings file.
fn work_dir() -> Result<PathBuf, String> {
    let d = Dirs::standard().cache.join("ruview");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    if std::fs::symlink_metadata(&d).map_err(|e| e.to_string())?.file_type().is_symlink() {
        return Err("The download folder is a link; refusing to use it.".into());
    }
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    Ok(d)
}

fn run(args: &[String], tx: &mpsc::Sender<Msg>) -> Result<String, String> {
    let (code, out) = runner::exec_streaming(esptool(), args, None, |_| {}).map_err(|e| format!("Couldn't start esptool: {e}. Open Setup and install it."))?;
    if code != 0 {
        let last = out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
        let _ = tx.send(Msg::Status(last.clone()));
        return Err(format!("esptool stopped: {last}"));
    }
    Ok(out)
}

fn check_board(port: &str) -> Result<(Chip, u64), String> {
    let (code, out) = runner::exec_streaming(esptool(), &["--port".into(), port.into(), "flash_id".into()], None, |_| {}).map_err(|e| format!("Couldn't start esptool: {e}. Open Setup and install it."))?;
    let (chip, flash) = ruview::parse_board(&out);
    match (code, chip, flash) {
        (0, Some(c), Some(f)) => Ok((c, f)),
        (0, Some(c), None) => Ok((c, 4 * 1024 * 1024)),
        _ => Err("The board didn't answer. Hold BOOT, press and release RESET (EN), let go of BOOT, then check again.".into()),
    }
}

/// The board that was found: its chip, flash size and the RuView builds that fit it.
type Found = Rc<RefCell<Option<(Chip, u64, Vec<&'static Variant>)>>>;

/// What one install needs.
struct Job {
    v: &'static Variant,
    port: String,
    chip: Chip,
    flash: u64,
    ssid: String,
    password: String,
    node: u8,
    me: std::net::Ipv4Addr,
}

fn install(job: Job, tx: mpsc::Sender<Msg>) -> Result<String, String> {
    let Job { v, port, chip, flash, ssid, password, node, me } = job;
    let say = |t: &str| {
        let _ = tx.send(Msg::Status(t.into()));
    };
    // Build the settings first, so a wrong Wi-Fi entry stops everything before the board is touched.
    let nvs = ruview::node_nvs(&ssid, &password, node, me)?;
    drop(password);
    let dir = work_dir()?;
    let (url, _, _) = ruview::bundle_download(v).ok_or("No pinned download.")?;
    let tgz = dir.join(v.bundle);
    say("Downloading RuView\u{2026}");
    let (code, _) = runner::exec_streaming("curl", &["-sSfL", "--proto", "=https", "--proto-redir", "=https", "--retry", "3", "-o", &tgz.display().to_string(), &url].map(String::from), None, |_| {})
        .map_err(|e| format!("Couldn't start curl: {e}"))?;
    if code != 0 {
        return Err("The download didn't work. Check the internet connection and try again.".into());
    }
    say("Checking every file against your board\u{2026}");
    let files = ruview::open_bundle(v, &tgz, chip, flash)?;
    let unpacked = dir.join(format!("{}-{}", v.id, ruview::RELEASE));
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir(&unpacked).map_err(|e| e.to_string())?;
    for (name, body) in &files {
        std::fs::write(unpacked.join(name), body).map_err(|e| e.to_string())?;
    }
    let backups = Dirs::data().join("esp-backups");
    std::fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let backup = backups.join(format!("before-ruview-node{node}-{stamp}.bin"));
    let [read, write] = ruview::flash_commands(v, &port, &unpacked.display().to_string(), &backup.display().to_string())?;
    say("Backing up the whole board first (a few minutes)\u{2026}");
    run(&read, &tx)?;
    let _ = std::fs::set_permissions(&backup, std::fs::Permissions::from_mode(0o600));
    say("Writing RuView\u{2026}");
    run(&write, &tx)?;
    say("Writing the settings\u{2026}");
    let nvs_file = dir.join("settings.bin");
    let _ = std::fs::remove_file(&nvs_file);
    let res = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&nvs_file).map_err(|e| e.to_string())?;
        f.write_all(&nvs).map_err(|e| e.to_string())?;
        drop(f);
        let chip_name = chip.esptool_name().ok_or("unknown chip")?;
        run(&["--chip", chip_name, "--port", &port, "write_flash", &format!("0x{:x}", ruview::NVS_OFFSET), &nvs_file.display().to_string()].map(String::from), &tx)
    })();
    // The settings hold the Wi-Fi password: never left behind.
    let _ = std::fs::remove_file(&nvs_file);
    res?;
    let _ = std::fs::remove_dir_all(&unpacked);
    Ok(format!(
        "Sensor {node} is set up. It joins \u{201c}{ssid}\u{201d} and sends to this computer ({me}); it appears in the Live view within a minute. The board's old contents are saved in {}.",
        backup.display()
    ))
}

/// Opens the "Add a sensor" window.
pub fn open(parent: &gtk::Window) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let intro = gtk::Label::builder()
        .label("Puts RuView on an ESP32-S3, ESP32-C6 or ESP32-C5 so it can sense this space, and points it at this computer. Only for your own home, with the agreement of everyone who lives there.")
        .wrap(true)
        .xalign(0.0)
                .build();
    body.append(&intro);

    let board = adw::PreferencesGroup::builder().title("1. The board").description("Plug it in with a USB cable that carries data.").build();
    let ports = serial_ports();
    let port = adw::EntryRow::builder().title("Port").text(ports.first().cloned().unwrap_or_default()).build();
    board.add(&port);
    let check = gtk::Button::with_label("Check the board");
    check.set_halign(gtk::Align::Start);
    let found = gtk::Label::builder().wrap(true).xalign(0.0).build();
    let kind = gtk::DropDown::from_strings(&[]);
    kind.set_visible(false);
    body.append(&board);
    body.append(&check);
    body.append(&found);
    body.append(&kind);

    let net = adw::PreferencesGroup::builder().title("2. Your home Wi-Fi").description("The sensor joins it to send to this computer. The password is written to the board only, never saved here.").build();
    let ssid = adw::EntryRow::builder().title("Wi-Fi name").build();
    let pass = adw::PasswordEntryRow::builder().title("Wi-Fi password").build();
    let me = adw::EntryRow::builder().title("This computer's address").text(this_computer().map(|a| a.to_string()).unwrap_or_default()).build();
    let node = adw::SpinRow::builder().title("Sensor number").adjustment(&gtk::Adjustment::new(1.0, 1.0, 16.0, 1.0, 1.0, 0.0)).build();
    for r in [ssid.upcast_ref::<gtk::Widget>(), pass.upcast_ref(), me.upcast_ref(), node.upcast_ref()] {
        net.add(r);
    }
    body.append(&net);

    let go = gtk::Button::with_label("Back up and install");
    go.add_css_class("suggested-action");
    go.set_halign(gtk::Align::Start);
    go.set_sensitive(false);
    let status = gtk::Label::builder().wrap(true).xalign(0.0).selectable(true).build();
    body.append(&go);
    body.append(&status);

    // (chip, flash, the variants that fit)
    let found_board: Found = Rc::new(RefCell::new(None));

    let listen = {
        let (found, status, go, check, kind, found_board) = (found.clone(), status.clone(), go.clone(), check.clone(), kind.clone(), found_board.clone());
        Rc::new(move |rx: mpsc::Receiver<Msg>| {
            let (found, status, go, check, kind, found_board) = (found.clone(), status.clone(), go.clone(), check.clone(), kind.clone(), found_board.clone());
            glib::timeout_add_local(Duration::from_millis(150), move || loop {
                match rx.try_recv() {
                    Ok(Msg::Status(t)) => status.set_text(&t),
                    Ok(Msg::Board(Ok((chip, flash)))) => {
                        check.set_sensitive(true);
                        if let Some(why) = ruview::unsupported_reason(chip) {
                            found.set_text(&format!("Found {chip:?}. {why}"));
                            continue;
                        }
                        let fits: Vec<&'static Variant> = ruview::variants_for(chip).into_iter().filter(|v| v.min_flash <= flash).collect();
                        if fits.is_empty() {
                            found.set_text(&format!("Found {chip:?} with {} MB of flash: too little for RuView.", flash / (1024 * 1024)));
                            continue;
                        }
                        found.set_text(&format!("\u{2714} Found {chip:?} with {} MB of flash. {}", flash / (1024 * 1024), fits[0].note));
                        let titles: Vec<&str> = fits.iter().map(|v| v.title).collect();
                        kind.set_model(Some(&gtk::StringList::new(&titles)));
                        kind.set_visible(fits.len() > 1);
                        *found_board.borrow_mut() = Some((chip, flash, fits));
                        go.set_sensitive(true);
                    }
                    Ok(Msg::Board(Err(e))) => {
                        check.set_sensitive(true);
                        found.set_text(&e);
                    }
                    Ok(Msg::Done(r)) => {
                        go.set_sensitive(true);
                        check.set_sensitive(true);
                        status.set_text(&match r {
                            Ok(t) => t,
                            Err(e) => format!("Stopped: {e}"),
                        });
                        return glib::ControlFlow::Break;
                    }
                    Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => return glib::ControlFlow::Break,
                }
            });
        })
    };

    {
        let (port, found, listen, go) = (port.clone(), found.clone(), listen.clone(), go.clone());
        check.connect_clicked(move |b| {
            let p = port.text().to_string();
            if !(p.starts_with("/dev/ttyUSB") || p.starts_with("/dev/ttyACM")) || !Path::new(&p).exists() {
                found.set_text("Choose the board's port (like /dev/ttyACM0). Is it plugged in?");
                return;
            }
            b.set_sensitive(false);
            go.set_sensitive(false);
            found.set_text("Asking the board what it is\u{2026}");
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Board(check_board(&p)));
            });
            listen(rx);
        });
    }
    {
        let (port, kind, ssid, pass, me, node, status, check, found_board, listen) = (port.clone(), kind.clone(), ssid.clone(), pass.clone(), me.clone(), node.clone(), status.clone(), check.clone(), found_board.clone(), listen.clone());
        go.connect_clicked(move |b| {
            let Some((chip, flash, fits)) = found_board.borrow().clone() else { return };
            let v = fits[(kind.selected() as usize).min(fits.len() - 1)];
            let Ok(addr) = me.text().parse::<std::net::Ipv4Addr>() else {
                status.set_text("This computer's address doesn't look right (like 192.168.1.20).");
                return;
            };
            let job = Job { v, port: port.text().to_string(), chip, flash, ssid: ssid.text().to_string(), password: pass.text().to_string(), node: node.value() as u8, me: addr };
            pass.set_text("");
            b.set_sensitive(false);
            check.set_sensitive(false);
            let (tx, rx) = mpsc::channel();
            let t2 = tx.clone();
            std::thread::spawn(move || {
                let r = install(job, t2);
                let _ = tx.send(Msg::Done(r));
            });
            listen(rx);
        });
    }

    body.set_margin_top(12);
    body.set_margin_bottom(18);
    body.set_margin_start(18);
    body.set_margin_end(18);
    let scroller = gtk::ScrolledWindow::builder().child(&body).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroller));
    let d = adw::Dialog::builder().title("Set up a sensor board").content_width(600).content_height(720).child(&view).build();
    d.present(Some(parent));
}
