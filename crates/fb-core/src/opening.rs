//! "How to open it": what you need after writing a project that has a web page or an app, and
//! the "Things you've set up" list that keeps it.
//!
//! The list is a small file in the private data folder (only you can read it). It holds which
//! project went on which board, when, and the address and hotspot name the board reported.
//! It never holds a password: there is no field for one.

use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::path::Path;

use serde_json::{json, Value};

use crate::connect::Board;

/// What's known before anything is written, for one catalogue entry.
#[derive(Debug)]
pub struct Opening {
    pub id: &'static str,
    /// The Wi-Fi network the board makes itself, as its name looks.
    pub hotspot: Option<&'static str>,
    /// The page's usual address.
    pub address: Option<&'static str>,
    pub login: Option<&'static str>,
    pub app: &'static str,
    pub links: &'static [(&'static str, &'static str)],
    /// The board prints its hotspot password over USB (so it can be shown again, not stored).
    pub serial_password: bool,
}

const FLIPPER_LINKS: &[(&str, &str)] = &[("qFlipper download", "https://flipperzero.one/update")];

pub static OPENINGS: &[Opening] = &[
    Opening {
        id: "esp-wifi-light-switch",
        hotspot: Some("MixFlasher-XXXX"),
        address: Some("http://192.168.4.1/"),
        login: Some("Wi-Fi password: the board makes a new one each time it starts and shows it over USB. Nothing else to log in to."),
        app: "Join the board\u{2019}s Wi-Fi network with your phone or computer, then open the address in any web browser.",
        links: &[],
        serial_password: true,
    },
    Opening {
        id: "esp-ctf-box",
        hotspot: Some("CTF-box-XXXX"),
        address: Some("http://192.168.4.1/"),
        login: Some("Wi-Fi password: the board makes a new one each time it starts and shows it over USB."),
        app: "Join the board\u{2019}s Wi-Fi network, then open the address in a web browser and start hunting for flags.",
        links: &[],
        serial_password: true,
    },
    Opening {
        id: "pico-picow-light-switch",
        hotspot: Some("MixFlasher-Pico-XXXX"),
        address: Some("http://192.168.42.1/"),
        login: Some("Wi-Fi password: the board makes a new one each time it starts and shows it over USB. Nothing else to log in to."),
        app: "Needs a Pico W or Pico 2 W. Join its Wi-Fi network with your phone or computer, then open the address in any web browser.",
        links: &[],
        serial_password: true,
    },
    Opening {
        id: "esp-bluetooth-name-tag",
        hotspot: None,
        address: None,
        login: None,
        app: "Open Bluetooth settings on your phone and look for \u{201c}Mix Flasher board\u{201d} (or the name you gave it). There is nothing to pair or log in to.",
        links: &[],
        serial_password: false,
    },
    Opening {
        id: "circuitpython",
        hotspot: None,
        address: None,
        login: None,
        app: "On a Pico or ESP32-S3 the board shows up as a drive called CIRCUITPY: open code.py on it in any text editor and save. Other ESP32 boards have no drive: use the web editor over USB. The web editor also shows what your program prints (it needs Chrome or Edge).",
        links: &[("CircuitPython web editor", "https://code.circuitpython.org"), ("CircuitPython help", "https://circuitpython.org")],
        serial_password: false,
    },
    Opening {
        id: "gp2040-ce",
        hotspot: None,
        address: Some("http://192.168.7.1/"),
        login: None,
        app: "It works as a game controller straight away. For the settings page: unplug it, hold the Start (S2) button while plugging it into this computer, then open the address.",
        links: &[("GP2040-CE help", "https://gp2040-ce.info")],
        serial_password: false,
    },
    Opening {
        id: "wled",
        hotspot: Some("WLED-AP"),
        address: Some("http://4.3.2.1/"),
        login: Some("First-time Wi-Fi password, the same on every new WLED: wled1234. Change it in WLED\u{2019}s Wi-Fi settings."),
        app: "Join WLED-AP with your phone and type the address into its browser, or use the WLED app. In WLED\u{2019}s Wi-Fi settings you can then put it on your home network, where the WLED app finds it.",
        links: &[("WLED help", "https://kno.wled.ge")],
        serial_password: false,
    },
    Opening {
        id: "nerdminer",
        hotspot: Some("NerdMinerAP"),
        address: Some("http://192.168.4.1/"),
        login: Some("First-time Wi-Fi password, the same on every new NerdMiner: MineYourCoins."),
        app: "Join NerdMinerAP with your phone. The setup page usually opens by itself; if not, open the address. Enter your Wi-Fi and wallet address there.",
        links: &[],
        serial_password: false,
    },
    Opening {
        id: "esp32-bus-pirate",
        hotspot: None,
        address: None,
        login: None,
        app: "Type commands in a serial terminal over USB (the web one works in Chrome or Edge). For its web page instead: press reset, then within 3 seconds press the board\u{2019}s BOOT button (a short press joins your Wi-Fi, holding it makes its own). The terminal shows the address to open.",
        links: &[("Web serial terminal", "https://geo-tp.github.io/ESP32-Bit-Pirate/web-tools/web-serial-terminal/")],
        serial_password: false,
    },
    Opening {
        id: "meshtastic",
        hotspot: None,
        address: None,
        login: None,
        app: "Open the Meshtastic web client in Chrome or Edge and connect over USB (serial), then set your region. A plain Pico has no Bluetooth link to the phone app.",
        links: &[("Meshtastic web client", "https://client.meshtastic.org"), ("Meshtastic help", "https://meshtastic.org")],
        serial_password: false,
    },
    Opening {
        id: "flipper-unleashed",
        hotspot: None,
        address: None,
        login: None,
        app: "Manage the Flipper with qFlipper on this computer or the Flipper Mobile App on your phone.",
        links: FLIPPER_LINKS,
        serial_password: false,
    },
    Opening {
        id: "flipper-momentum",
        hotspot: None,
        address: None,
        login: None,
        app: "Manage the Flipper with qFlipper on this computer or the Flipper Mobile App on your phone.",
        links: FLIPPER_LINKS,
        serial_password: false,
    },
];

#[must_use]
pub fn find(id: &str) -> Option<&'static Opening> {
    OPENINGS.iter().find(|o| o.id == id)
}

/// The only web sites "Open" will go to.
const OFFICIAL: &[&str] = &["client.meshtastic.org", "meshtastic.org", "code.circuitpython.org", "circuitpython.org", "kno.wled.ge", "flipperzero.one", "geo-tp.github.io", "gp2040-ce.info"];

/// True if "Open" may hand this to the web browser: http or https, to an address on your own
/// network or one of the projects' own sites.
#[must_use]
pub fn may_open(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) else { return false };
    if url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\') {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = match authority.split_once(':') {
        Some((h, port)) if port.parse::<u16>().is_ok() => h,
        Some(_) => return false,
        None => authority,
    };
    host.parse::<Ipv4Addr>().map_or_else(|_| OFFICIAL.contains(&host), |ip| ip.is_private() || ip.is_link_local())
}

/// What a board said about itself over USB.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Seen {
    pub address: Option<String>,
    pub hotspot: Option<String>,
    /// Shown on screen once, never saved.
    pub password: Option<String>,
}

fn safe_network_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 32 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An address on your own network (anything else a board prints is ignored).
fn local_address(url: &str) -> Option<String> {
    (url.starts_with("http://") && url.len() <= 64 && may_open(url)).then(|| format!("{}/", url.trim_end_matches('/')))
}

/// Picks up "Open http://<ip>/" and "WIFI <name> PASSWORD <password> ADDRESS <url>" lines.
pub fn read_line(seen: &mut Seen, line: &str) {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["Open", url] => seen.address = local_address(url).or(seen.address.take()),
        ["WIFI", name, "PASSWORD", pass, "ADDRESS", url] => {
            if safe_network_name(name) {
                seen.hotspot = Some((*name).to_string());
            }
            if pass.len() <= 63 && pass.chars().all(|c| c.is_ascii_graphic()) {
                seen.password = Some((*pass).to_string());
            }
            seen.address = local_address(url).or(seen.address.take());
        }
        _ => {}
    }
}

/// One thing in the "Things you've set up" list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    pub board: Board,
    /// The date it was written, for the person to tell entries apart.
    pub date: String,
    pub address: Option<String>,
    pub hotspot: Option<String>,
}

impl Record {
    #[must_use]
    pub fn new(id: &str, board: Board, date: &str, seen: &Seen) -> Record {
        Record { id: id.into(), board, date: date.into(), address: seen.address.clone(), hotspot: seen.hotspot.clone() }
    }
}

/// One line of "How to open it".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub title: String,
    pub text: String,
    /// What the Copy button copies.
    pub copy: Option<String>,
    /// What the Open button opens.
    pub open: Option<String>,
}

fn line(title: &str, text: &str, copy: Option<&str>, open: Option<&str>) -> Line {
    Line { title: title.into(), text: text.into(), copy: copy.map(Into::into), open: open.filter(|u| may_open(u)).map(Into::into) }
}

/// Everything to show for a record. `password` is only ever what the board has just said.
#[must_use]
pub fn lines(r: &Record, password: Option<&str>) -> Vec<Line> {
    let Some(o) = find(&r.id) else { return Vec::new() };
    let mut out = vec![line("What to use", o.app, None, None)];
    if let Some(pattern) = o.hotspot {
        match &r.hotspot {
            Some(name) => out.push(line("Its Wi-Fi network", name, Some(name), None)),
            None if pattern.contains("XXXX") => out.push(line("Its Wi-Fi network", &format!("{pattern} (XXXX is different on every board)"), None, None)),
            None => out.push(line("Its Wi-Fi network", pattern, Some(pattern), None)),
        }
    }
    if let Some(a) = r.address.as_deref().or(o.address) {
        out.push(line("Address", a, Some(a), Some(a)));
    }
    if let Some(p) = password {
        out.push(line("Wi-Fi password right now", &format!("{p} (not saved; it changes when the board restarts)"), Some(p), None));
    }
    if let Some(l) = o.login {
        out.push(line("Login", l, None, None));
    }
    for (name, url) in o.links {
        out.push(line(name, url, Some(url), Some(url)));
    }
    out
}

const FILE: &str = "things-set-up.json";
const MOST: usize = 100;
const BIGGEST: u64 = 64 * 1024;

fn check_folder(dir: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(dir) {
        Ok(m) if !m.is_dir() => Err(format!("{} isn\u{2019}t a plain folder, so the list isn\u{2019}t used.", dir.display())),
        _ => Ok(()),
    }
}

/// The saved list, newest first. A missing file is an empty list.
pub fn load(dir: &Path) -> Result<Vec<Record>, String> {
    use std::os::unix::fs::OpenOptionsExt;
    check_folder(dir)?;
    let path = dir.join(FILE);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Couldn\u{2019}t read {}: {e}", path.display())),
    };
    if !meta.is_file() || meta.len() > BIGGEST {
        return Err(format!("{} isn\u{2019}t the list Mix Flasher wrote (a link, or too big), so it isn\u{2019}t used.", path.display()));
    }
    let mut text = String::new();
    // O_NOFOLLOW: a link put there after the check isn't followed either.
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .and_then(|f| f.take(BIGGEST).read_to_string(&mut text))
        .map_err(|e| format!("Couldn\u{2019}t read {}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|_| format!("{} is damaged.", path.display()))?;
    let text_of = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let id = text_of(e, "id")?;
            find(&id)?;
            let name = text_of(e, "board")?;
            let board = Board::ALL.into_iter().find(|b| b.name() == name)?;
            let date: String = text_of(e, "date")?.chars().filter(|c| c.is_ascii_digit() || *c == '-').take(10).collect();
            let address = text_of(e, "address").and_then(|a| local_address(&a));
            let hotspot = text_of(e, "hotspot").filter(|n| safe_network_name(n));
            Some(Record { id, board, date, address, hotspot })
        })
        .take(MOST)
        .collect())
}

fn save(dir: &Path, list: &[Record]) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    check_folder(dir)?;
    let v: Vec<Value> = list.iter().take(MOST).map(|r| json!({ "id": r.id, "board": r.board.name(), "date": r.date, "address": r.address, "hotspot": r.hotspot })).collect();
    let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        f.write_all(Value::Array(v.clone()).to_string().as_bytes())?;
        // Renaming replaces a link at the destination rather than writing through it.
        std::fs::rename(&tmp, dir.join(FILE))
    };
    write().map_err(|e| format!("Couldn\u{2019}t save the list: {e}"))
}

/// Puts `new` at the top, replacing an earlier entry for the same project on the same board.
pub fn remember(dir: &Path, new: Record) -> Result<(), String> {
    let mut list = load(dir)?;
    list.retain(|r| !(r.id == new.id && r.board == new.board));
    list.insert(0, new);
    save(dir, &list)
}

pub fn forget(dir: &Path, id: &str, board: Board) -> Result<(), String> {
    let mut list = load(dir)?;
    list.retain(|r| !(r.id == id && r.board == board));
    save(dir, &list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use std::os::unix::fs::PermissionsExt;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("fb-opening-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn every_entry_is_a_real_project_and_every_link_may_be_opened() {
        for o in OPENINGS {
            assert!(catalog::find(o.id).is_some(), "{}", o.id);
            for (_, url) in o.links {
                assert!(may_open(url), "{url}");
            }
        }
    }

    #[test]
    fn open_only_goes_to_your_network_or_the_official_sites() {
        for good in ["http://192.168.4.1/", "http://10.1.2.3:8080/x", "https://client.meshtastic.org", "http://172.20.0.9"] {
            assert!(may_open(good), "{good}");
        }
        for bad in ["http://4.3.2.1/", "http://8.8.8.8/", "file:///etc/passwd", "javascript:alert(1)", "http://192.168.1.1@evil.example/", "https://client.meshtastic.org.evil.example/", "http://evil.example/?client.meshtastic.org", "http://192.168.1.1 x", "http://192.168.1.1:abc/"] {
            assert!(!may_open(bad), "{bad}");
        }
    }

    #[test]
    fn a_boards_serial_lines_are_read_and_odd_ones_ignored() {
        let mut s = Seen::default();
        read_line(&mut s, "WIFI MixFlasher-1A2B PASSWORD 01234567 ADDRESS http://192.168.4.1");
        assert_eq!(s.hotspot.as_deref(), Some("MixFlasher-1A2B"));
        assert_eq!(s.password.as_deref(), Some("01234567"));
        assert_eq!(s.address.as_deref(), Some("http://192.168.4.1/"));
        read_line(&mut s, "Open http://192.168.1.77/");
        read_line(&mut s, "Open http://evil.example/");
        assert_eq!(s.address.as_deref(), Some("http://192.168.1.77/"));
    }

    #[test]
    fn the_sketches_with_a_web_page_print_where_to_open_it() {
        for f in catalog::all() {
            if let catalog::How::Sketch { files, .. } = f.how {
                if files[0].body.contains("WebServer") {
                    assert!(files[0].body.contains("\"Open http://%s/\\n\""), "{}", f.id);
                    assert!(find(f.id).is_some(), "{} has a web page but no \"How to open it\"", f.id);
                }
            }
        }
    }

    #[test]
    fn the_list_is_private_and_never_holds_a_password() {
        let d = temp("private");
        let mut seen = Seen::default();
        read_line(&mut seen, "WIFI MixFlasher-00FF PASSWORD 99887766 ADDRESS http://192.168.4.1");
        remember(&d, Record::new("esp-wifi-light-switch", Board::Esp32, "2026-12-24", &seen)).unwrap();
        remember(&d, Record::new("wled", Board::Esp32, "2026-12-24", &Seen::default())).unwrap();
        // Writing the same thing again keeps one entry.
        remember(&d, Record::new("wled", Board::Esp32, "2026-12-25", &Seen::default())).unwrap();
        let file = d.join(FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("99887766") && !text.contains("wled1234"), "{text}");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let list = load(&d).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].id.as_str(), list[0].date.as_str()), ("wled", "2026-12-25"));
        forget(&d, "wled", Board::Esp32).unwrap();
        assert_eq!(load(&d).unwrap().len(), 1);
        assert!(lines(&load(&d).unwrap()[0], None).iter().any(|l| l.open.as_deref() == Some("http://192.168.4.1/")));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_link_in_place_of_the_list_is_refused() {
        let d = temp("link");
        let other = d.join("someone-elses-file");
        std::fs::write(&other, "[]").unwrap();
        std::os::unix::fs::symlink(&other, d.join(FILE)).unwrap();
        assert!(load(&d).is_err());
        assert!(remember(&d, Record::new("wled", Board::Esp32, "2026-12-24", &Seen::default())).is_err());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "[]");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
