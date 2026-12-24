//! Devices in the room: what kind each one probably is, and roughly where it is.
//!
//! Positions come from signal strength (RSSI) measured by three or more nodes: a rough fix, about a
//! metre or two at best. By default only devices on your own home network are located; others are
//! only counted. Kind comes from clues: the maker (first half of the network ID), the device's
//! name, the services it announces, and whether its network ID is a private random one.

use crate::room::{Room, V3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Phone,
    Tablet,
    Computer,
    Tv,
    Speaker,
    Printer,
    Camera,
    Watch,
    GameConsole,
    Router,
    SmartHome,
    Sensor,
    Unknown,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::Phone => "Phone",
            DeviceKind::Tablet => "Tablet",
            DeviceKind::Computer => "Computer",
            DeviceKind::Tv => "TV or streamer",
            DeviceKind::Speaker => "Speaker",
            DeviceKind::Printer => "Printer",
            DeviceKind::Camera => "Possible camera (unsure)",
            DeviceKind::Watch => "Watch",
            DeviceKind::GameConsole => "Game console",
            DeviceKind::Router => "Router or access point",
            DeviceKind::SmartHome => "Smart-home device",
            DeviceKind::Sensor => "Sensor node",
            DeviceKind::Unknown => "Unknown device",
        }
    }
    /// A short tag drawn on the map.
    pub fn tag(self) -> &'static str {
        match self {
            DeviceKind::Phone => "PH",
            DeviceKind::Tablet => "TB",
            DeviceKind::Computer => "PC",
            DeviceKind::Tv => "TV",
            DeviceKind::Speaker => "SP",
            DeviceKind::Printer => "PR",
            DeviceKind::Camera => "C?",
            DeviceKind::Watch => "WA",
            DeviceKind::GameConsole => "GC",
            DeviceKind::Router => "AP",
            DeviceKind::SmartHome => "IO",
            DeviceKind::Sensor => "SN",
            DeviceKind::Unknown => "??",
        }
    }
}

/// What is known about a device.
#[derive(Debug, Clone, Default)]
pub struct Clues {
    pub mac: [u8; 6],
    pub hostname: Option<String>,
    /// mDNS service types it announces, e.g. `_airplay._tcp`.
    pub services: Vec<String>,
    /// Maker, from the OUI list.
    pub vendor: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub kind: DeviceKind,
    /// 0..1.
    pub confidence: f32,
    pub reason: String,
}

/// Phones, tablets and modern laptops use a random "private" network ID (locally administered bit).
pub fn is_private_mac(mac: &[u8; 6]) -> bool {
    mac[0] & 0x02 != 0
}

pub fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let parts: Vec<&str> = s.trim().split([':', '-']).collect();
    if parts.len() != 6 {
        return None;
    }
    let mut m = [0u8; 6];
    for (i, p) in parts.iter().enumerate() {
        if p.len() != 2 {
            return None;
        }
        m[i] = u8::from_str_radix(p, 16).ok()?;
    }
    Some(m)
}

/// Looks up the maker in an IEEE OUI list as shipped by `hwdata` (`/usr/share/hwdata/oui.txt`) or
/// `ieee-data` (`/usr/share/ieee-data/oui.txt`): lines like `00-1A-11   (hex)\t\tGoogle, Inc.`.
pub fn vendor_in(oui_txt: &str, mac: &[u8; 6]) -> Option<String> {
    let key = format!("{:02X}-{:02X}-{:02X}", mac[0], mac[1], mac[2]);
    oui_txt.lines().find_map(|l| {
        let l = l.trim_start();
        l.strip_prefix(key.as_str()).and_then(|rest| rest.trim_start().strip_prefix("(hex)")).map(|v| v.trim().to_string())
    })
}

/// The system's OUI list, if one is installed.
pub fn system_oui() -> Option<String> {
    ["/usr/share/hwdata/oui.txt", "/usr/share/ieee-data/oui.txt", "/usr/share/misc/oui.txt"].iter().find_map(|p| std::fs::read_to_string(p).ok())
}

fn has(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.contains(w))
}

/// Makers known for network cameras (some make other things too, so it's only ever "possible").
const CAMERA_MAKERS: &[&str] = &["hikvision", "dahua", "reolink", "amcrest", "axis communications", "wyze", "ezviz", "foscam", "uniview", "arlo", "ring llc"];

/// Like `has`, but each word must start a word, so "arlo" doesn't match "Carlo".
fn has_word(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.match_indices(w).any(|(i, _)| !s[..i].chars().next_back().is_some_and(char::is_alphanumeric)))
}

/// Best guess at what a device is, with how sure and why.
pub fn classify(c: &Clues) -> Guess {
    let host = c.hostname.as_deref().unwrap_or("").to_lowercase();
    let vendor = c.vendor.as_deref().unwrap_or("").to_lowercase();
    let svc = c.services.join(" ").to_lowercase();
    let g = |kind, confidence, reason: &str| Guess { kind, confidence, reason: reason.to_string() };

    // Names are the strongest clue.
    let by_name: &[(&[&str], DeviceKind, &str)] = &[
        (&["iphone", "android", "galaxy-s", "galaxy-a", "galaxy-z", "pixel-", "oneplus", "redmi", "moto-", "phone"], DeviceKind::Phone, "its name"),
        (&["ipad", "galaxy-tab", "tablet", "fire-hd", "kindle"], DeviceKind::Tablet, "its name"),
        (&["apple-watch", "watch"], DeviceKind::Watch, "its name"),
        (&["macbook", "imac", "mac-mini", "desktop-", "laptop", "thinkpad", "-pc", "workstation", "archlinux", "cachyos", "ubuntu", "fedora"], DeviceKind::Computer, "its name"),
        (&["chromecast", "roku", "firetv", "fire-tv", "appletv", "apple-tv", "-tv", "tv-", "bravia", "shield"], DeviceKind::Tv, "its name"),
        (&["echo", "homepod", "sonos", "google-home", "nest-mini", "nest-audio"], DeviceKind::Speaker, "its name"),
        (&["printer", "epson", "brother", "canon", "hp-", "officejet", "laserjet"], DeviceKind::Printer, "its name"),
        (&["xbox", "playstation", "ps4", "ps5", "nintendo", "switch", "steamdeck", "steam-deck"], DeviceKind::GameConsole, "its name"),
        (&["camera", "cam-", "ipcam", "wyze", "ring-", "blink", "reolink", "eufy", "hikvision", "dahua", "amcrest", "ezviz", "foscam", "arlo-"], DeviceKind::Camera, "its name"),
        (&["ruview-node", "esp32", "esp-", "mix-flasher", "meshtastic"], DeviceKind::Sensor, "its name"),
        (&["tasmota", "shelly", "esphome", "openbeken", "wled", "tuya", "smartplug", "bulb", "hue"], DeviceKind::SmartHome, "its name"),
        (&["router", "gateway", "openwrt", "unifi", "eero", "orbi", "deco"], DeviceKind::Router, "its name"),
    ];
    for (words, kind, why) in by_name {
        if !host.is_empty() && has(&host, words) {
            // A name alone never makes a camera sure.
            return g(*kind, if *kind == DeviceKind::Camera { 0.6 } else { 0.85 }, why);
        }
    }
    // Camera makers come before services: cameras often offer SSH or file sharing too.
    if has_word(&vendor, CAMERA_MAKERS) {
        return g(DeviceKind::Camera, 0.6, "its maker makes cameras");
    }
    // Services it announces.
    if has(&svc, &["_googlecast", "_airplay", "_raop"]) && !has(&svc, &["_companion-link"]) {
        return g(DeviceKind::Tv, 0.7, "it announces casting or AirPlay");
    }
    if has(&svc, &["_ipp", "_printer", "_pdl-datastream", "_scanner"]) {
        return g(DeviceKind::Printer, 0.8, "it announces printing");
    }
    if has(&svc, &["_hap", "_matter", "_matterc", "_esphomelib", "_hue"]) {
        return g(DeviceKind::SmartHome, 0.75, "it announces a smart-home service");
    }
    if has(&svc, &["_ruview-node"]) {
        return g(DeviceKind::Sensor, 0.95, "it announces itself as a RuView node");
    }
    if has(&svc, &["_ssh", "_smb", "_workstation", "_rfb", "_sftp-ssh"]) {
        return g(DeviceKind::Computer, 0.65, "it offers computer services (SSH, file sharing)");
    }
    // Maker.
    let by_vendor: &[(&[&str], DeviceKind, f32)] = &[
        (&["espressif", "tuya", "shelly", "allterco", "beken", "realtek semiconductor", "bouffalo", "itead", "signify", "philips lighting", "lifx", "wiz"], DeviceKind::SmartHome, 0.6),
        (&["raspberry pi"], DeviceKind::Computer, 0.6),
        (&["sonos"], DeviceKind::Speaker, 0.7),
        (&["roku", "vizio", "tcl", "hisense"], DeviceKind::Tv, 0.6),
        (&["nintendo", "sony interactive", "microsoft corporation"], DeviceKind::GameConsole, 0.4),
        (&["intel corporate", "dell", "lenovo", "hewlett packard", "asustek", "micro-star", "gigabyte", "framework"], DeviceKind::Computer, 0.5),
        (&["netgear", "tp-link", "ubiquiti", "eero", "arris", "technicolor", "sagemcom", "linksys"], DeviceKind::Router, 0.4),
        (&["seiko epson", "brother industries", "canon inc"], DeviceKind::Printer, 0.6),
    ];
    for (words, kind, conf) in by_vendor {
        if has(&vendor, words) {
            return g(*kind, *conf, "its maker");
        }
    }
    if has(&vendor, &["apple", "samsung", "google", "xiaomi", "oneplus", "motorola", "huawei", "oppo", "vivo"]) {
        return g(DeviceKind::Phone, 0.35, "its maker usually makes phones (could be another of their devices)");
    }
    if is_private_mac(&c.mac) {
        return g(DeviceKind::Phone, 0.3, "it uses a private random network ID, as phones and tablets do");
    }
    g(DeviceKind::Unknown, 0.0, "no clues")
}

// ---------------------------------------------------------------- position from signal strength

/// Signal strength to distance, log-distance model: `rssi = tx_1m - 10 n log10(d)`.
/// Indoors n is about 2.5-3.5; outdoors among trees about 2.5-3.
pub fn rssi_to_metres(rssi: f32, tx_1m: f32, n: f32) -> f32 {
    if !rssi.is_finite() {
        return 30.0;
    }
    10f32.powf((tx_1m - rssi) / (10.0 * n.max(1.0))).clamp(0.2, 100.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    pub x: f32,
    pub z: f32,
    /// Rough uncertainty radius, metres.
    pub radius: f32,
    pub nodes: usize,
}

/// Rough position from readings `(node id, rssi)`. Three or more nodes: a least-squares fix on the
/// floor. One or two: only "near" the strongest node, with a large radius.
pub fn locate(room: &Room, readings: &[(u8, f32)], tx_1m: f32, n: f32) -> Option<Fix> {
    let pts: Vec<(V3, f32)> = readings
        .iter()
        .filter(|(_, r)| r.is_finite() && *r < 0.0 && *r > -110.0)
        .filter_map(|(id, r)| room.nodes.iter().find(|nd| nd.id == *id).map(|nd| (nd.pos, rssi_to_metres(*r, tx_1m, n))))
        .collect();
    if pts.is_empty() {
        return None;
    }
    if pts.len() < 3 {
        let (p, d) = pts.iter().copied().fold((pts[0].0, f32::MAX), |best, (p, d)| if d < best.1 { (p, d) } else { best });
        return Some(Fix { x: p.x, z: p.z, radius: d.max(1.5), nodes: pts.len() });
    }
    // Start at the distance-weighted middle, then a few Gauss-Newton steps on the floor plane.
    let wsum: f32 = pts.iter().map(|(_, d)| 1.0 / d).sum();
    let mut x = pts.iter().map(|(p, d)| p.x / d).sum::<f32>() / wsum;
    let mut z = pts.iter().map(|(p, d)| p.z / d).sum::<f32>() / wsum;
    for _ in 0..20 {
        let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0f32, 0f32, 0f32, 0f32, 0f32);
        for (p, d) in &pts {
            let (dx, dz) = (x - p.x, z - p.z);
            let r = dx.hypot(dz).max(1e-3);
            let (jx, jz) = (dx / r, dz / r);
            let w = 1.0 / (d * d);
            let res = r - d;
            a11 += w * jx * jx;
            a12 += w * jx * jz;
            a22 += w * jz * jz;
            b1 += w * jx * res;
            b2 += w * jz * res;
        }
        let det = a11 * a22 - a12 * a12;
        if det.abs() < 1e-9 {
            break;
        }
        let sx = (a22 * b1 - a12 * b2) / det;
        let sz = (a11 * b2 - a12 * b1) / det;
        x -= sx;
        z -= sz;
        if sx.hypot(sz) < 1e-3 {
            break;
        }
    }
    let rms = (pts.iter().map(|(p, d)| ((x - p.x).hypot(z - p.z) - d).powi(2)).sum::<f32>() / pts.len() as f32).sqrt();
    Some(Fix { x: x.clamp(0.0, room.width), z: z.clamp(0.0, room.depth), radius: rms.max(1.0), nodes: pts.len() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::Node;

    fn clue(host: Option<&str>, vendor: Option<&str>, services: &[&str], mac: [u8; 6]) -> Clues {
        Clues { mac, hostname: host.map(str::to_string), services: services.iter().map(|s| (*s).to_string()).collect(), vendor: vendor.map(str::to_string) }
    }
    const PLAIN: [u8; 6] = [0x00, 0x1A, 0x11, 1, 2, 3];
    const RANDOM: [u8; 6] = [0x5A, 0x11, 0x22, 1, 2, 3];

    #[test]
    fn kinds_come_from_names_services_makers_and_private_ids() {
        assert_eq!(classify(&clue(Some("Sams-iPhone"), Some("Apple, Inc."), &[], RANDOM)).kind, DeviceKind::Phone);
        assert_eq!(classify(&clue(Some("DESKTOP-4KQ2"), None, &[], PLAIN)).kind, DeviceKind::Computer);
        assert_eq!(classify(&clue(Some("ruview-node-a1b2c3"), Some("Espressif Inc."), &[], PLAIN)).kind, DeviceKind::Sensor);
        assert_eq!(classify(&clue(None, None, &["_ipp._tcp"], PLAIN)).kind, DeviceKind::Printer);
        assert_eq!(classify(&clue(None, None, &["_googlecast._tcp"], PLAIN)).kind, DeviceKind::Tv);
        assert_eq!(classify(&clue(None, Some("Espressif Inc."), &[], PLAIN)).kind, DeviceKind::SmartHome);
        let apple = classify(&clue(None, Some("Apple, Inc."), &[], PLAIN));
        assert_eq!(apple.kind, DeviceKind::Phone);
        assert!(apple.confidence < 0.5, "a maker alone is a weak clue");
        let private = classify(&clue(None, None, &[], RANDOM));
        assert_eq!(private.kind, DeviceKind::Phone);
        assert!(private.reason.contains("private"));
        assert_eq!(classify(&clue(None, None, &[], PLAIN)).kind, DeviceKind::Unknown);
    }

    #[test]
    fn camera_makers_are_only_ever_possible_cameras() {
        for v in [
            "Hangzhou Hikvision Digital Technology Co.,Ltd.", "Zhejiang Dahua Technology Co., Ltd.", "Reolink Innovation Limited", "Amcrest Technologies", "Axis Communications AB",
            "Wyze Labs Inc", "Hangzhou Ezviz Software Co.,Ltd.", "Shenzhen Foscam Intelligent Technology", "Zhejiang Uniview Technologies", "Arlo Technology", "Ring LLC",
        ] {
            let got = classify(&clue(None, Some(v), &["_ssh._tcp"], PLAIN));
            assert_eq!(got.kind, DeviceKind::Camera, "{v}");
            assert!(got.confidence < 0.9);
            assert_eq!(got.kind.label(), "Possible camera (unsure)");
        }
        for v in ["Carlo Gavazzi", "Spring Engineering Ltd", "Praxis Communications"] {
            assert_ne!(classify(&clue(None, Some(v), &[], PLAIN)).kind, DeviceKind::Camera, "{v}");
        }
    }

    #[test]
    fn macs_and_the_oui_list_are_read() {
        assert_eq!(parse_mac("00:1a:11:aa:bb:cc"), Some([0, 0x1A, 0x11, 0xAA, 0xBB, 0xCC]));
        assert_eq!(parse_mac("00-1A-11-AA-BB-CC"), Some([0, 0x1A, 0x11, 0xAA, 0xBB, 0xCC]));
        assert!(parse_mac("00:1a:11:aa:bb").is_none() && parse_mac("zz:1a:11:aa:bb:cc").is_none() && parse_mac("001:a:11:aa:bb:cc").is_none());
        assert!(is_private_mac(&RANDOM) && !is_private_mac(&PLAIN));
        let oui = "OUI/MA-L\n\n00-1A-11   (hex)\t\tGoogle, Inc.\n001A11     (base 16)\t\tGoogle, Inc.\n24-0A-C4   (hex)\t\tEspressif Inc.\n";
        assert_eq!(vendor_in(oui, &PLAIN).as_deref(), Some("Google, Inc."));
        assert_eq!(vendor_in(oui, &[0x24, 0x0A, 0xC4, 0, 0, 0]).as_deref(), Some("Espressif Inc."));
        assert!(vendor_in(oui, &[1, 2, 3, 4, 5, 6]).is_none());
    }

    fn room3() -> Room {
        let mut r = Room { width: 6.0, depth: 6.0, ..Room::default() };
        for (id, x, z) in [(1u8, 0.0, 0.0), (2, 6.0, 0.0), (3, 0.0, 6.0), (4, 6.0, 6.0)] {
            r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: 0.0 });
        }
        r
    }

    fn rssi_at(d: f32) -> f32 {
        -45.0 - 10.0 * 2.7 * d.log10()
    }

    #[test]
    fn three_or_more_nodes_give_a_fix_near_the_truth() {
        let r = room3();
        let (tx, tz) = (4.0, 2.0);
        let readings: Vec<(u8, f32)> = r.nodes.iter().map(|n| (n.id, rssi_at((tx - n.pos.x).hypot(tz - n.pos.z)))).collect();
        let f = locate(&r, &readings, -45.0, 2.7).unwrap();
        assert!((f.x - tx).abs() < 0.2 && (f.z - tz).abs() < 0.2, "{f:?}");
        assert_eq!(f.nodes, 4);
        // Noisy readings still land in the right part of the room.
        let noisy: Vec<(u8, f32)> = readings.iter().enumerate().map(|(i, (id, v))| (*id, v + if i % 2 == 0 { 3.0 } else { -3.0 })).collect();
        let g = locate(&r, &noisy, -45.0, 2.7).unwrap();
        assert!((g.x - tx).hypot(g.z - tz) < 2.0 && g.x >= 0.0 && g.x <= 6.0);
    }

    #[test]
    fn fewer_nodes_only_say_near_and_bad_readings_are_ignored() {
        let r = room3();
        let f = locate(&r, &[(1, -50.0), (2, -80.0)], -45.0, 2.7).unwrap();
        assert_eq!((f.x, f.z, f.nodes), (0.0, 0.0, 2));
        assert!(f.radius >= 1.5);
        assert!(locate(&r, &[(9, -50.0), (1, f32::NAN), (2, 5.0)], -45.0, 2.7).is_none());
        assert!((rssi_to_metres(-45.0, -45.0, 2.7) - 1.0).abs() < 1e-4);
        assert!(rssi_to_metres(f32::NAN, -45.0, 2.7) > 10.0);
    }
}
