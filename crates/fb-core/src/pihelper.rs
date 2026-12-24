//! Making a Pi helper's SD card, and the job a "carries everything" helper keeps.
//!
//! The card is the official Raspberry Pi OS Lite image with three small files put on its first
//! (FAT) partition before it's written: cloud-init's `user-data`, `meta-data` and, for Wi-Fi,
//! `network-config`. On its first start the Pi installs `fb-helper`, lets only this computer's
//! SSH key in (no passwords), allows that user to run only `fb-helper` as root, and restarts.

use sha1::{Digest as _, Sha1};
use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The user on a helper made here. It has no password.
pub const USER: &str = "fbhelper";
/// The Pi's address over the USB cable.
pub const USB_ADDRESS: &str = "10.55.0.1";
/// Where the button goes (header pin numbers) and the pin's name. Must match `fb-helper`.
pub const BUTTON_PINS: (u8, u8, u8) = (11, 9, 17);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub name: &'static str,
    /// 32-bit system (the first Zero and Zero W can't run the 64-bit one).
    pub armhf: bool,
    pub wifi: bool,
    pub ethernet: bool,
    /// Has a USB port left over for a keyboard, so a start code can be typed.
    pub keyboard: bool,
    /// How to build it, one step per line.
    pub build: &'static [&'static str],
}

const ZERO_BUILD: &[&str] = &[
    "Parts: the Pi, a microSD card (16 GB or more), a USB cable with a micro-USB plug for the Pi, and for the button a push button and two female jumper wires (a Pi without header pins needs them soldered on).",
    "The other computer's cable goes in the port marked USB, not PWR.",
    "Best: also plug a phone charger into the PWR port, so the Pi stays on while the other computer restarts.",
];
const PI4_BUILD: &[&str] = &[
    "Parts: the Pi, a microSD card (16 GB or more), a USB-C cable that carries data, and for the button a push button and two female jumper wires.",
    "The other computer's cable goes in the USB-C port (the one you'd power it from). Use a USB-C port on the other computer, or one that can give enough power; a Pi 4 or 5 may restart on a weak port.",
    "The other USB ports stay free for a keyboard.",
];
const CM4_BUILD: &[&str] = &[
    "Parts: a CM4 with a microSD slot (CM4 Lite; a CM4 with built-in eMMC storage isn't covered here) on an IO board with a micro-USB device port, its power supply, and for the button a push button and two jumper wires.",
    "The other computer's cable goes in the IO board's micro-USB port; power the board from its own supply.",
    "The IO board's USB-A ports don't work while it acts as a helper, so use the button, not a typed code.",
];

/// Every Pi that can act as a USB device. A Pi 3, 3B+ or 2 can't and isn't listed.
pub const MODELS: &[Model] = &[
    Model { name: "Pi Zero 2 W", armhf: false, wifi: true, ethernet: false, keyboard: false, build: ZERO_BUILD },
    Model { name: "Pi Zero W", armhf: true, wifi: true, ethernet: false, keyboard: false, build: ZERO_BUILD },
    Model { name: "Pi Zero (no Wi-Fi)", armhf: true, wifi: false, ethernet: false, keyboard: false, build: ZERO_BUILD },
    Model { name: "Pi 4 Model B", armhf: false, wifi: true, ethernet: true, keyboard: true, build: PI4_BUILD },
    Model { name: "Pi 5", armhf: false, wifi: true, ethernet: true, keyboard: true, build: PI4_BUILD },
    Model { name: "Compute Module 4 (with microSD)", armhf: false, wifi: true, ethernet: true, keyboard: false, build: CM4_BUILD },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Controlled,
    Carries,
}

impl Kind {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Kind::Controlled => "controlled",
            Kind::Carries => "carries",
        }
    }
}

/// How the Pi reaches this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// `key` is the 64-hex-digit WPA key derived from the password, not the password itself.
    Wifi { ssid: String, key: String, country: String },
    Cable,
    Usb,
}

/// The Raspberry Pi OS Lite download and its published checksum.
#[must_use]
pub fn os_urls(m: &Model) -> (String, String) {
    let image = format!("https://downloads.raspberrypi.com/raspios_lite_{}_latest", if m.armhf { "armhf" } else { "arm64" });
    let sum = format!("{image}.sha256");
    (image, sum)
}

/// The hash and file name in that checksum file.
#[must_use]
pub fn parse_os_sum(text: &str) -> Option<(String, String)> {
    let mut w = text.split_whitespace();
    let hash = w.next().filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))?;
    let name = w.next()?.trim_start_matches('*');
    (name.ends_with(".img.xz") && !name.contains('/') && !name.starts_with('.')).then(|| (hash.to_lowercase(), name.to_string()))
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..20].copy_from_slice(&Sha1::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let inner = Sha1::new().chain_update(k.map(|b| b ^ 0x36)).chain_update(data).finalize();
    Sha1::new().chain_update(k.map(|b| b ^ 0x5c)).chain_update(inner).finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// The key WPA2 makes from a Wi-Fi name and password (PBKDF2-HMAC-SHA1, 4096 rounds).
pub fn wifi_key(ssid: &str, password: &str) -> Result<String, String> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(char::is_control) {
        return Err("Type your Wi-Fi network's name (up to 32 characters).".into());
    }
    if !(8..=63).contains(&password.len()) || !password.chars().all(|c| (' '..='~').contains(&c)) {
        return Err("The Wi-Fi password is 8 to 63 ordinary characters.".into());
    }
    let mut out = Vec::new();
    for block in 1u32..=2 {
        let mut u = hmac_sha1(password.as_bytes(), &[ssid.as_bytes(), &block.to_be_bytes()].concat());
        let mut t = u;
        for _ in 1..4096 {
            u = hmac_sha1(password.as_bytes(), &u);
            t.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
        }
        out.extend(t);
    }
    Ok(hex(&out[..32]))
}

pub fn check_country(c: &str) -> Result<String, String> {
    let c = c.trim().to_ascii_uppercase();
    if c.len() == 2 && c.chars().all(|x| x.is_ascii_uppercase()) { Ok(c) } else { Err("Wi-Fi country: two letters, such as US, GB or DE.".into()) }
}

/// Everything that goes into the card's three files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub hostname: String,
    pub kind: Kind,
    pub link: Link,
    /// This computer's public SSH key.
    pub login_key: String,
    /// The Pi's own SSH host key, made here so this computer knows the Pi from the first moment.
    pub host_private: String,
    pub host_public: String,
}

const NM_USB: &str = "[connection]\nid=fb-usb\ntype=ethernet\ninterface-name=usb0\nautoconnect=true\n\n[ipv4]\nmethod=shared\naddress1=10.55.0.1/24\n\n[ipv6]\nmethod=link-local\n";
/// Hands out an address over the USB cable but no gateway or DNS, so it never takes over the
/// other end's internet connection.
const DNSMASQ_USB: &str = "dhcp-option=3\ndhcp-option=6\n";

/// cloud-init's `user-data` (JSON is valid YAML).
#[must_use]
pub fn user_data(c: &Card) -> String {
    let file = |path: &str, mode: &str, content: &str| serde_json::json!({ "path": path, "owner": "root:root", "permissions": mode, "content": content });
    let config = format!("{}\n", serde_json::json!({ "kind": c.kind.word(), "usbnet": c.link == Link::Usb }));
    let mut files = vec![
        file("/usr/local/bin/fb-helper", "0755", crate::helper::AGENT),
        file("/etc/fb-helper.json", "0644", &config),
        file("/etc/sudoers.d/fb-helper", "0440", &format!("{USER} ALL=(root) NOPASSWD: /usr/local/bin/fb-helper\n")),
        file("/etc/fb-hostkey/ssh_host_ed25519_key", "0600", &c.host_private),
        file("/etc/fb-hostkey/ssh_host_ed25519_key.pub", "0644", &c.host_public),
    ];
    if c.link == Link::Usb {
        files.push(file("/etc/NetworkManager/system-connections/fb-usb.nmconnection", "0600", NM_USB));
        files.push(file("/etc/NetworkManager/dnsmasq-shared.d/fb-helper.conf", "0644", DNSMASQ_USB));
    }
    let mut run = vec![
        "systemctl disable regenerate_ssh_host_keys.service || true".to_string(),
        "install -m 600 /etc/fb-hostkey/ssh_host_ed25519_key /etc/ssh/ssh_host_ed25519_key".into(),
        "install -m 644 /etc/fb-hostkey/ssh_host_ed25519_key.pub /etc/ssh/ssh_host_ed25519_key.pub".into(),
        "rm -rf /etc/fb-hostkey".into(),
        "systemctl enable ssh && systemctl restart ssh".into(),
    ];
    if let Link::Wifi { country, .. } = &c.link {
        run.push(format!("raspi-config nonint do_wifi_country {country} || true"));
    }
    run.push(format!("SUDO_USER={USER} /usr/local/bin/fb-helper setup"));
    let v = serde_json::json!({
        "hostname": c.hostname,
        "manage_etc_hosts": true,
        "users": [{ "name": USER, "shell": "/bin/bash", "lock_passwd": true, "ssh_authorized_keys": [c.login_key] }],
        "ssh_pwauth": false,
        "enable_ssh": true,
        "write_files": files,
        "runcmd": run,
        "power_state": { "mode": "reboot" },
    });
    format!("#cloud-config\n# Made by Mix Flasher for a Pi helper.\n{}\n", serde_json::to_string_pretty(&v).unwrap_or_default())
}

#[must_use]
pub fn meta_data(c: &Card) -> String {
    let id = hex(&Sha1::digest(c.host_public.as_bytes()));
    format!("instance-id: mix-flasher-{}\n", &id[..16])
}

/// cloud-init's `network-config`; only Wi-Fi needs one (a network cable works by itself).
#[must_use]
pub fn network_config(c: &Card) -> Option<String> {
    let Link::Wifi { ssid, key, country } = &c.link else { return None };
    let v = serde_json::json!({ "network": { "version": 2, "wifis": { "wlan0": {
        "dhcp4": true, "optional": true, "regulatory-domain": country,
        "access-points": { ssid: { "password": key } },
    } } } });
    Some(format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default()))
}

/// Everything that will be put on the card, for reading before writing. Secret keys are hidden.
#[must_use]
pub fn preview(c: &Card) -> String {
    let mut c = c.clone();
    c.host_private = "(a new secret key for the Pi, made when you press Write)\n".into();
    if let Link::Wifi { key, .. } = &mut c.link {
        *key = "(your Wi-Fi key, hidden)".into();
    }
    let mut out = "Raspberry Pi OS Lite, downloaded from raspberrypi.com and checked, plus these files.\n\n".to_string();
    let data = user_data(&c);
    // The files inside user-data are shown as ordinary text, which is easier to read than JSON.
    let json = data.lines().skip(2).collect::<Vec<_>>().join("\n");
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
        for f in v["write_files"].as_array().into_iter().flatten() {
            let _ = write!(out, "===== {} =====\n{}\n", f["path"].as_str().unwrap_or(""), f["content"].as_str().unwrap_or(""));
        }
        out.push_str("===== Run once on the first start, then the Pi restarts =====\n");
        for r in v["runcmd"].as_array().into_iter().flatten() {
            let _ = writeln!(out, "{}", r.as_str().unwrap_or(""));
        }
        let _ = write!(out, "\n===== User =====\n{USER}: no password; only this SSH key may log in:\n{}\n", c.login_key);
    }
    if let Some(n) = network_config(&c) {
        let _ = write!(out, "\n===== network-config =====\n{n}");
    }
    out
}

/// The `known_hosts` line for the new Pi.
#[must_use]
pub fn known_hosts_line(c: &Card) -> String {
    let key = c.host_public.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    format!("{} {key}\n", host_names(c).join(","))
}

#[must_use]
pub fn host_names(c: &Card) -> Vec<String> {
    let mut v = vec![format!("{}.local", c.hostname)];
    if c.link == Link::Usb {
        v.push(USB_ADDRESS.into());
    }
    v
}

/// What to type as the Pi's address.
#[must_use]
pub fn address(c: &Card) -> String {
    match c.link {
        Link::Usb => format!("{USER}@{USB_ADDRESS}"),
        _ => format!("{USER}@{}.local", c.hostname),
    }
}

// ----- putting the files on the image -----

/// One partition of an image file, seen as a disk of its own.
struct Part {
    file: std::fs::File,
    start: u64,
    len: u64,
    pos: u64,
}

impl Read for Part {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(usize::try_from(self.len.saturating_sub(self.pos)).unwrap_or(usize::MAX));
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = self.file.read(&mut buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Write for Part {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = buf.len().min(usize::try_from(self.len.saturating_sub(self.pos)).unwrap_or(usize::MAX));
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = self.file.write(&buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Part {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = p.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

/// Where the first partition of the image is, if it's a FAT one.
fn boot_partition(file: &mut std::fs::File) -> Result<(u64, u64), String> {
    let mut mbr = [0u8; 512];
    file.read_exact(&mut mbr).map_err(|e| format!("Couldn't read the image: {e}"))?;
    let e = &mbr[446..462];
    let word = |i: usize| u64::from(u32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]));
    if mbr[510..] != [0x55, 0xaa] || !matches!(e[4], 0x0b | 0x0c | 0x0e) || word(8) == 0 {
        return Err("This image has no boot partition Mix Flasher understands.".into());
    }
    Ok((word(8) * 512, word(12) * 512))
}

/// Puts the three files on the image's boot partition. Refuses an image that doesn't set itself
/// up from those files (older than late 2025), so a helper is never written half set up.
pub fn customize_image(image: &Path, c: &Card) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new().read(true).write(true).open(image).map_err(|e| format!("Couldn't open the image: {e}"))?;
    let (start, len) = boot_partition(&mut file)?;
    let fail = |e: std::io::Error| format!("Couldn't put the settings on the image: {e}");
    let fs = fatfs::FileSystem::new(Part { file, start, len, pos: 0 }, fatfs::FsOptions::new()).map_err(fail)?;
    {
        let root = fs.root_dir();
        for needed in ["user-data", "meta-data"] {
            if root.open_file(needed).is_err() {
                return Err("This Raspberry Pi OS image doesn't use cloud-init, so it can't be set up by itself. Nothing was written.".into());
            }
        }
        let mut files = vec![("user-data", user_data(c)), ("meta-data", meta_data(c))];
        if let Some(n) = network_config(c) {
            files.push(("network-config", n));
        }
        for (name, text) in files {
            let mut f = root.create_file(name).map_err(fail)?;
            f.truncate().map_err(fail)?;
            f.write_all(text.as_bytes()).map_err(fail)?;
            f.flush().map_err(fail)?;
        }
    }
    fs.unmount().map_err(fail)
}

// ----- the job a "carries everything" helper keeps -----

/// How a job is started on the Pi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Button,
    /// A code typed on a keyboard plugged into the Pi.
    Code { code: String, salt: String },
}

/// Choices for how long a loaded job stays usable.
pub const EXPIRY: &[(&str, u64)] = &[("1 day", 86_400), ("3 days", 3 * 86_400), ("7 days", 7 * 86_400), ("30 days", 30 * 86_400)];

fn random(n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| format!("Couldn't get random numbers: {e}"))?;
    Ok(b)
}

impl Start {
    /// A new random 6-digit code.
    pub fn new_code() -> Result<Start, String> {
        let b = random(12)?;
        let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000;
        Ok(Start::Code { code: format!("{n:06}"), salt: hex(&b[4..]) })
    }
}

/// The job as `fb-helper job-load` takes it. Only a hash of the code is in it.
#[must_use]
pub fn job_json(image: &str, sha256: &str, now: u64, lasts: u64, start: &Start, boot_key: &str) -> String {
    let mut v = serde_json::json!({
        "version": 1, "image": image, "sha256": sha256.to_lowercase(),
        "created": now, "expires": now + lasts, "boot_key": boot_key,
        "method": "button",
    });
    if let Start::Code { code, salt } = start {
        v["method"] = "code".into();
        v["salt"] = salt.as_str().into();
        v["code_sha256"] = crate::bios::sha256_hex(format!("{salt}{code}").as_bytes()).into();
    }
    v.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn card(link: Link) -> Card {
        Card { hostname: "mixhelper".into(), kind: Kind::Carries, link, login_key: "ssh-ed25519 AAAAlogin me".into(), host_private: "SECRETHOSTKEY\n".into(), host_public: "ssh-ed25519 AAAAhost mixhelper\n".into() }
    }

    fn wifi() -> Link {
        Link::Wifi { ssid: "Home \"net\"".into(), key: wifi_key("IEEE", "password").unwrap(), country: "US".into() }
    }

    #[test]
    fn wifi_keys_match_the_standard_and_bad_entries_are_refused() {
        // The test vector from IEEE 802.11i.
        assert_eq!(wifi_key("IEEE", "password").unwrap(), "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e");
        assert!(wifi_key("", "password").is_err() && wifi_key("x", "short").is_err());
        assert_eq!(check_country(" gb ").unwrap(), "GB");
        assert!(check_country("Great Britain").is_err());
    }

    #[test]
    fn the_card_files_hold_no_password_and_only_the_limited_rule() {
        let u = user_data(&card(wifi()));
        assert!(u.starts_with("#cloud-config\n"));
        let v: serde_json::Value = serde_json::from_str(&u.lines().skip(2).collect::<Vec<_>>().join("\n")).unwrap();
        assert_eq!(v["users"][0]["lock_passwd"], true);
        assert_eq!(v["ssh_pwauth"], false);
        assert!(v["users"][0].get("sudo").is_none());
        let files = v["write_files"].as_array().unwrap();
        let get = |p: &str| files.iter().find(|f| f["path"] == p).map(|f| f["content"].as_str().unwrap().to_string());
        assert_eq!(get("/etc/sudoers.d/fb-helper").unwrap(), "fbhelper ALL=(root) NOPASSWD: /usr/local/bin/fb-helper\n");
        assert_eq!(get("/usr/local/bin/fb-helper").unwrap(), crate::helper::AGENT);
        assert_eq!(get("/etc/fb-helper.json").unwrap(), "{\"kind\":\"carries\",\"usbnet\":false}\n");
        assert!(!u.contains("password\":\"password"));
        let n = network_config(&card(wifi())).unwrap();
        assert!(n.contains("f42c6fc5") && n.contains("Home \\\"net\\\""));
        assert!(user_data(&card(Link::Usb)).contains("fb-usb.nmconnection"));
        assert!(network_config(&card(Link::Cable)).is_none());
    }

    #[test]
    fn the_preview_shows_everything_but_the_secrets() {
        let p = preview(&card(wifi()));
        assert!(p.contains("#!/usr/bin/env python3") && p.contains("NOPASSWD") && p.contains("AAAAlogin") && p.contains("network-config"));
        assert!(!p.contains("SECRETHOSTKEY") && !p.contains("f42c6fc5"));
    }

    #[test]
    fn addresses_and_known_hosts() {
        assert_eq!(address(&card(wifi())), "fbhelper@mixhelper.local");
        assert_eq!(address(&card(Link::Usb)), "fbhelper@10.55.0.1");
        assert_eq!(known_hosts_line(&card(Link::Usb)), "mixhelper.local,10.55.0.1 ssh-ed25519 AAAAhost\n");
        assert!(crate::myrepos::check_ssh_target(&address(&card(Link::Usb))).is_ok());
    }

    #[test]
    fn models_and_downloads() {
        assert!(MODELS.iter().all(|m| !m.name.contains("Pi 3")));
        assert_eq!(os_urls(&MODELS[0]).1, "https://downloads.raspberrypi.com/raspios_lite_arm64_latest.sha256");
        assert!(os_urls(&MODELS[1]).0.contains("armhf"));
        let h = "a".repeat(64);
        assert_eq!(parse_os_sum(&format!("{h}  2026-raspios-lite.img.xz\n")), Some((h.clone(), "2026-raspios-lite.img.xz".into())));
        assert_eq!(parse_os_sum(&format!("{h}  ../x.img.xz")), None);
        assert_eq!(parse_os_sum("<html>"), None);
    }

    /// An image with an MBR and one FAT partition holding the files a Pi OS image ships.
    fn fake_image(path: &Path, cloud_init: bool) {
        let (start, len) = (1u64 << 20, 8u64 << 20);
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path).unwrap();
        file.set_len(start + len).unwrap();
        let mut mbr = [0u8; 512];
        mbr[450] = 0x0c;
        mbr[454..458].copy_from_slice(&u32::try_from(start / 512).unwrap().to_le_bytes());
        mbr[458..462].copy_from_slice(&u32::try_from(len / 512).unwrap().to_le_bytes());
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        (&file).write_all(&mbr).unwrap();
        let mut part = Part { file, start, len, pos: 0 };
        fatfs::format_volume(&mut part, fatfs::FormatVolumeOptions::new()).unwrap();
        part.seek(SeekFrom::Start(0)).unwrap();
        let fs = fatfs::FileSystem::new(part, fatfs::FsOptions::new()).unwrap();
        if cloud_init {
            for n in ["user-data", "meta-data"] {
                fs.root_dir().create_file(n).unwrap().write_all(&[b'#'; 9000]).unwrap();
            }
        }
    }

    #[test]
    fn files_are_put_on_the_boot_partition() {
        let d = std::env::temp_dir().join(format!("fb-pi-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let img = d.join("os.img");
        fake_image(&img, true);
        let c = card(wifi());
        customize_image(&img, &c).unwrap();
        let mut file = std::fs::File::open(&img).unwrap();
        let (start, len) = boot_partition(&mut file).unwrap();
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&img).unwrap();
        let fs = fatfs::FileSystem::new(Part { file, start, len, pos: 0 }, fatfs::FsOptions::new()).unwrap();
        for (name, want) in [("user-data", user_data(&c)), ("meta-data", meta_data(&c)), ("network-config", network_config(&c).unwrap())] {
            let mut got = String::new();
            fs.root_dir().open_file(name).unwrap().read_to_string(&mut got).unwrap();
            assert_eq!(got, want, "{name}");
        }
        fake_image(&img, false);
        assert!(customize_image(&img, &c).unwrap_err().contains("cloud-init"));
        std::fs::write(&img, vec![0u8; 4096]).unwrap();
        assert!(customize_image(&img, &c).unwrap_err().contains("boot partition"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_job_holds_only_a_hash_of_the_code() {
        let Start::Code { code, salt } = Start::new_code().unwrap() else { panic!() };
        assert!(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()));
        let j = job_json("u.iso", &"A".repeat(64), 1000, 86_400, &Start::Code { code: "123456".into(), salt: salt.clone() }, "F12");
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!((v["expires"].as_u64(), v["method"].as_str()), (Some(87_400), Some("code")));
        assert!(!j.contains("123456"));
        assert_eq!(v["sha256"], "a".repeat(64));
    }

    /// The Pi's side of the job: the format made here is accepted; expiry, one use, the code,
    /// the button hold and the image guard behave (runs the helper's functions with Python).
    #[test]
    fn the_agent_checks_jobs() {
        if Command::new("python3").arg("-V").output().is_err() {
            return;
        }
        let job = job_json("u.iso", &"a".repeat(64), 1_000_000, 86_400, &Start::Code { code: "042917".into(), salt: "s1".into() }, "F12");
        let button = job_json("u.iso", &"a".repeat(64), 1_000_000, 86_400, &Start::Button, "ESC");
        let code = r#"
import sys, types, os, json
m = types.ModuleType("fbh"); exec(compile(sys.stdin.read(), "fb-helper", "exec"), m.__dict__)
now = 1000100
job = m.check_job(json.loads(os.environ["JOB"]), now)
m.check_job(json.loads(os.environ["BUTTON"]), now)
assert m.job_problem(job, now) is None
assert "expired" in m.job_problem(job, job["expires"])
assert "clock" in m.job_problem(job, 100)
assert "already been used" in m.job_problem(dict(job, used=True), now)
assert "power-ups" in m.job_problem(dict(job, boots=11), now)
assert "wrong codes" in m.job_problem(dict(job, wrong=5), now)
assert m.code_ok(job, "042917") and not m.code_ok(job, "042918")
for change in [{"version": 2}, {"sha256": "x"}, {"expires": 1000000 + 40 * 86400}, {"expires": now}, {"method": "plug"}, {"boot_key": "nope"}, {"code_sha256": None}]:
    try:
        m.check_job(dict(json.loads(os.environ["JOB"]), **change), now); raise SystemExit("allowed " + str(change))
    except ValueError:
        pass
h = m.Hold()
assert not h.update(True, 0) and not h.update(True, 10), "stuck button never starts"
assert not h.update(False, 11) and not h.update(True, 12) and not h.update(True, 14.9)
assert not h.update(False, 15) and not h.update(True, 16) and not h.update(True, 18), "a break starts over"
assert h.update(True, 19)
e = m.CodeEntry()
for k in [11, 5, 3, 10, 2, 8, 9, 14]:
    assert e.key(k) is None
assert e.key(28) == "042917" and e.key(28) is None
assert m.pin_is_low("17: ip    pu | lo // GPIO17 = input") and not m.pin_is_low("17: ip    pu | hi // GPIO17 = input")
assert m.BUTTON_GPIO == int(os.environ["GPIO"]) and m.HOLD_SECS == 3

stock = "[cm4]\notg_mode=1\n\n[cm5]\ndtoverlay=dwc2,dr_mode=host\n\n[all]"
fixed = m.boot_config(stock)
assert "\n#otg_mode=1\n" in fixed and fixed.endswith("[all]\ndtoverlay=dwc2,dr_mode=peripheral") and m.boot_config(fixed) == fixed

# The whole run on a pretend Pi: load, press, start once, and never again.
import tempfile, time
d = tempfile.mkdtemp()
m.JOB, m.STATE = d + "/job.json", d + "/state"
m.config = lambda: {"kind": "carries"}
m.image_sha = lambda name: "a" * 64
m.os.system = lambda c: 0
m.r = lambda path, default="": default
did = []
m.up = lambda: did.append("up")
m.attach = lambda name: did.append("attach " + name)
m.press = lambda key, times, gap=0: did.append("press " + key)
presses = iter([False] + [True] * 100)
m.button_pressed = lambda: next(presses)
clock = [0.0]
class Lit(Exception): pass
def sleep(s):
    clock[0] += s
    if s == 3600: raise Lit()
m.time = types.SimpleNamespace(time=lambda: now, monotonic=lambda: clock[0], sleep=sleep)
m.Blinker = lambda: types.SimpleNamespace(show=lambda n: did.append("light " + n))
m.job_load(os.environ["BUTTON"])
try:
    m.arm_wait()
except Lit:
    pass
assert did == ["light armed", "light running", "up", "attach u.iso", "press ESC", "light done"], did
assert m.load_job()["used"]
did.clear()
m.arm_wait()
assert did == ["light refused"], did
m.config = lambda: {}
try:
    m.job_load(os.environ["BUTTON"]); raise SystemExit("a controlled helper kept a job")
except ValueError:
    pass
print("OK")
"#;
        let mut c = Command::new("python3").args(["-I", "-c", code]).env("JOB", job).env("BUTTON", button).env("GPIO", BUTTON_PINS.2.to_string()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(crate::helper::AGENT.as_bytes()).unwrap();
        let out = c.wait_with_output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("OK"), "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// Attacks on the helper: a job that's refused must change nothing (not even the Pi's clock),
    /// and keys typed all at once must not buy extra guesses at the start code.
    #[test]
    fn the_agent_holds_up_against_bad_jobs_and_fast_typing() {
        if Command::new("python3").arg("-V").output().is_err() {
            return;
        }
        let code = r#"
import sys, types, os, json, struct, tempfile
m = types.ModuleType("fbh"); exec(compile(sys.stdin.read(), "fb-helper", "exec"), m.__dict__)
now = 1000
d = tempfile.mkdtemp()
m.JOB, m.STATE = d + "/job.json", d + "/state"
m.config = lambda: {"kind": "carries"}
ran = []
m.subprocess = types.SimpleNamespace(run=lambda a, **k: ran.append(a[0]), DEVNULL=None)
m.os.system = lambda c: 0
for bad in [{"version": 1, "created": 4000000000}, {"version": 9, "created": 4000000000}]:
    try:
        m.job_load(json.dumps(bad)); raise SystemExit("loaded " + str(bad))
    except ValueError:
        pass
assert ran == [], "a refused job set the clock: %s" % ran

# Twenty wrong codes and then the right one arrive in a single read.
job = {"created": now, "expires": now + 1000, "method": "code", "salt": "s", "wrong": 0,
       "code_sha256": __import__("hashlib").sha256(b"s777777").hexdigest()}
def keys(text):
    codes = [2 + "1234567890".index(c) for c in text] + [28]
    return b"".join(struct.pack("llHHi", 0, 0, 1, c, 1) for c in codes)
typed = keys("1") * 20 + keys("777777")
m.load_job = lambda: job
m.save_job = lambda j: None
m.keyboards = lambda: [99]
m.select = types.SimpleNamespace(select=lambda f, w, x, t: (f, [], []))
m.os.read = lambda fd, n: typed
m.os.close = lambda fd: None
m.time = types.SimpleNamespace(time=lambda: now, monotonic=lambda: 0.0, sleep=lambda s: None)
assert m.wait_for_start(job) is False, "started after too many wrong codes"
assert job["wrong"] == m.MAX_WRONG_CODES, job["wrong"]
print("OK")
"#;
        let mut c = Command::new("python3").args(["-I", "-c", code]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(crate::helper::AGENT.as_bytes()).unwrap();
        let out = c.wait_with_output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("OK"), "{}", String::from_utf8_lossy(&out.stderr));
    }

}
