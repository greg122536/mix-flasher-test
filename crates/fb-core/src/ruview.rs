//! RuView (github.com/ruvnet/RuView, MIT): WiFi sensing nodes on ESP32-S3, C6 and C5.
//!
//! Three parts:
//! - **Firmware**: which release bundle fits which chip, and checks that every file's header names
//!   the chip that is actually plugged in before anything is written.
//! - **Packets**: the UDP packets a node sends (raw CSI, vitals, features...), read with strict
//!   bounds so a stray or hostile packet can't crash the viewer.
//! - **Motion avatar**: a 17-point figure animated from motion and breathing. It is an animation
//!   driven by real signal levels, NOT a tracked body pose: RuView itself ships no trained pose model.
//!
//! Layouts come from the firmware source (csi_collector.c, edge_processing.h, rv_feature_state.h,
//! wasm_runtime.h at tag v0.8.18-esp32), not from its README, which is out of date on 0xC5110004.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

// ---------------------------------------------------------------- chips and firmware

/// Chip IDs as written in byte 12..14 of every ESP image header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Esp32,
    Esp32S2,
    Esp32C3,
    Esp32S3,
    Esp32C2,
    Esp32C6,
    Esp32H2,
    Esp32C5,
    Esp32P4,
    Other(u16),
}

impl Chip {
    pub fn from_image_id(id: u16) -> Chip {
        match id {
            0 => Chip::Esp32,
            2 => Chip::Esp32S2,
            5 => Chip::Esp32C3,
            9 => Chip::Esp32S3,
            12 => Chip::Esp32C2,
            13 => Chip::Esp32C6,
            16 => Chip::Esp32H2,
            23 => Chip::Esp32C5,
            18 => Chip::Esp32P4,
            n => Chip::Other(n),
        }
    }
    /// The name esptool uses (`--chip`) and prints from `chip-id`.
    pub fn esptool_name(self) -> Option<&'static str> {
        Some(match self {
            Chip::Esp32 => "esp32",
            Chip::Esp32S2 => "esp32s2",
            Chip::Esp32C3 => "esp32c3",
            Chip::Esp32S3 => "esp32s3",
            Chip::Esp32C2 => "esp32c2",
            Chip::Esp32C6 => "esp32c6",
            Chip::Esp32H2 => "esp32h2",
            Chip::Esp32C5 => "esp32c5",
            Chip::Esp32P4 => "esp32p4",
            Chip::Other(_) => return None,
        })
    }
    pub fn from_esptool_name(s: &str) -> Option<Chip> {
        let s = s.trim().to_ascii_lowercase().replace(['-', ' '], "");
        [Chip::Esp32, Chip::Esp32S2, Chip::Esp32C3, Chip::Esp32S3, Chip::Esp32C2, Chip::Esp32C6, Chip::Esp32H2, Chip::Esp32C5, Chip::Esp32P4]
            .into_iter()
            .find(|c| c.esptool_name() == Some(s.as_str()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maturity {
    /// RuView's production target.
    Main,
    /// Works, but RuView calls it a research target.
    Research,
    /// RuView calls it experimental (variable packet rate).
    Experimental,
}

/// One RuView release bundle.
#[derive(Debug, Clone, Copy)]
pub struct Variant {
    pub id: &'static str,
    pub title: &'static str,
    pub chip: Chip,
    pub maturity: Maturity,
    pub bundle: &'static str,
    /// Flash size the bundle's layout needs, in bytes; the board must have at least this much.
    pub min_flash: u64,
    pub flash_size_arg: &'static str,
    /// (offset, file in the bundle), in write order.
    pub files: &'static [(u32, &'static str)],
    pub note: &'static str,
}

const MB: u64 = 1024 * 1024;

pub static VARIANTS: &[Variant] = &[
    Variant {
        id: "s3-4mb",
        title: "ESP32-S3 (no screen)",
        chip: Chip::Esp32S3,
        maturity: Maturity::Main,
        bundle: "esp32-csi-node-firmware-4mb.tar.gz",
        min_flash: 4 * MB,
        flash_size_arg: "4MB",
        files: &[(0x0, "bootloader.bin"), (0x8000, "partition-table-4mb.bin"), (0xf000, "ota_data_initial.bin"), (0x20000, "esp32-csi-node-4mb.bin")],
        note: "The right choice for plain S3 boards (DevKitC, XIAO, SuperMini). The screen build wrongly detects a panel on these and stops sensing.",
    },
    Variant {
        id: "s3-8mb-display",
        title: "ESP32-S3 with a built-in screen (8 MB)",
        chip: Chip::Esp32S3,
        maturity: Maturity::Main,
        bundle: "esp32-csi-node-firmware-8mb.tar.gz",
        min_flash: 8 * MB,
        flash_size_arg: "8MB",
        files: &[(0x0, "bootloader.bin"), (0x8000, "partition-table.bin"), (0xf000, "ota_data_initial.bin"), (0x20000, "esp32-csi-node.bin")],
        note: "Only for S3 boards that have a screen.",
    },
    Variant {
        id: "c6-4mb",
        title: "ESP32-C6",
        chip: Chip::Esp32C6,
        maturity: Maturity::Research,
        bundle: "esp32-csi-node-firmware-c6-4mb.tar.gz",
        min_flash: 4 * MB,
        flash_size_arg: "4MB",
        files: &[(0x0, "bootloader.bin"), (0x8000, "partition-table-c6.bin"), (0xf000, "ota_data_initial.bin"), (0x20000, "esp32-csi-node-c6.bin")],
        note: "RuView calls the C6 a research target. Use the board's own USB port for its console.",
    },
    Variant {
        id: "c5-4mb",
        title: "ESP32-C5",
        chip: Chip::Esp32C5,
        maturity: Maturity::Experimental,
        bundle: "esp32-csi-node-firmware-c5-4mb.tar.gz",
        min_flash: 4 * MB,
        flash_size_arg: "4MB",
        // The C5's ROM boots from 0x2000, not 0x0.
        files: &[(0x2000, "bootloader.bin"), (0x8000, "partition-table-c5.bin"), (0xf000, "ota_data_initial.bin"), (0x20000, "esp32-csi-node-c5.bin")],
        note: "Experimental in RuView: the packet rate can drop below what sensing needs.",
    },
];

/// Why a chip can't run RuView, for the chips it doesn't support.
pub fn unsupported_reason(chip: Chip) -> Option<&'static str> {
    match chip {
        Chip::Esp32S3 | Chip::Esp32C6 | Chip::Esp32C5 => None,
        Chip::Esp32 | Chip::Esp32S2 | Chip::Esp32C3 => Some("RuView only publishes firmware for the ESP32-S3, C6 and C5. This chip can see WiFi signal data, but RuView isn't built for it."),
        _ => Some("RuView doesn't support this chip."),
    }
}

pub fn variants_for(chip: Chip) -> Vec<&'static Variant> {
    VARIANTS.iter().filter(|v| v.chip == chip).collect()
}

/// The facts in an ESP image header that matter before flashing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageHeader {
    pub chip: Chip,
    /// Flash size the image was built for, in bytes.
    pub flash: u64,
}

pub fn image_header(bytes: &[u8]) -> Result<ImageHeader, String> {
    if bytes.len() < 24 || bytes[0] != 0xE9 {
        return Err("not an ESP32 firmware image".into());
    }
    let chip = Chip::from_image_id(u16::from_le_bytes([bytes[12], bytes[13]]));
    let flash = match bytes[3] >> 4 {
        0 => MB,
        1 => 2 * MB,
        2 => 4 * MB,
        3 => 8 * MB,
        4 => 16 * MB,
        5 => 32 * MB,
        6 => 64 * MB,
        7 => 128 * MB,
        n => return Err(format!("unknown flash size code {n}")),
    };
    Ok(ImageHeader { chip, flash })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Reads a `SHA256SUMS.txt` (`<hex>  <name>` per line).
pub fn parse_sums(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (h, n) = (it.next()?, it.next()?);
            (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| (n.trim_start_matches(['*', '.', '/']).to_string(), h.to_ascii_lowercase()))
        })
        .collect()
}

/// Checks an extracted bundle against the board before anything is written:
/// every file present and matching the bundle's own checksums, both images built for the connected
/// chip, the layout fitting the board's flash, and a real partition table.
pub fn check_bundle(v: &Variant, files: &BTreeMap<String, Vec<u8>>, board: Chip, board_flash: u64) -> Result<(), String> {
    if board != v.chip {
        return Err(format!("This firmware is for {:?}, but the board is {:?}. Nothing was written.", v.chip, board));
    }
    if board_flash < v.min_flash {
        return Err(format!("The board has {} MB of flash; this firmware needs {} MB.", board_flash / MB, v.min_flash / MB));
    }
    let sums = parse_sums(&String::from_utf8_lossy(files.get("SHA256SUMS.txt").ok_or("The bundle has no SHA256SUMS.txt.")?));
    for (_, name) in v.files {
        let data = files.get(*name).ok_or_else(|| format!("{name} is missing from the bundle."))?;
        let want = sums.get(*name).ok_or_else(|| format!("{name} isn't listed in SHA256SUMS.txt."))?;
        if &sha256_hex(data) != want {
            return Err(format!("{name} doesn't match its checksum. The download is damaged or changed."));
        }
        if name.ends_with(".bin") && !name.starts_with("partition") && !name.starts_with("ota_data") {
            let h = image_header(data).map_err(|e| format!("{name}: {e}"))?;
            if h.chip != board {
                return Err(format!("{name} was built for {:?}, not {:?}.", h.chip, board));
            }
            if h.flash > board_flash {
                return Err(format!("{name} expects {} MB of flash.", h.flash / MB));
            }
        }
        if name.starts_with("partition") && data.get(..2) != Some(&[0xAA, 0x50][..]) {
            return Err(format!("{name} isn't a partition table."));
        }
    }
    Ok(())
}

/// esptool arguments: first the full backup, then the write. Port must be a USB serial port.
pub fn flash_commands(v: &Variant, port: &str, dir: &str, backup: &str) -> Result<[Vec<String>; 2], String> {
    if !(port.starts_with("/dev/ttyUSB") || port.starts_with("/dev/ttyACM")) || port.contains([',', ' ']) {
        return Err("Not a USB serial port.".into());
    }
    let chip = v.chip.esptool_name().ok_or("unknown chip")?;
    let base = |s: &[&str]| -> Vec<String> { s.iter().map(|x| (*x).to_string()).collect() };
    let backup_cmd = {
        let mut c = base(&["--chip", chip, "--port", port, "--baud", "460800", "read_flash", "0", "ALL"]);
        c.push(backup.to_string());
        c
    };
    let mut write = base(&["--chip", chip, "--port", port, "--baud", "460800", "write_flash", "--flash_mode", "dio", "--flash_size", v.flash_size_arg]);
    for (off, name) in v.files {
        write.push(format!("0x{off:x}"));
        write.push(format!("{dir}/{name}"));
    }
    Ok([backup_cmd, write])
}

/// Settings written to a node at setup. The LED defaults to steady: RuView's own default is a 40 Hz
/// flicker, which its docs call a bad thing to have in a bedroom.
pub fn setup_settings(node_id: u8, this_computer: std::net::Ipv4Addr) -> Result<Vec<(&'static str, String)>, String> {
    if !(this_computer.is_private() || this_computer.is_loopback()) {
        return Err("Nodes may only send to this computer's home-network address.".into());
    }
    Ok(vec![
        ("target_ip", this_computer.to_string()),
        ("target_port", UDP_PORT.to_string()),
        ("node_id", node_id.to_string()),
        ("led_mode", "1".into()),
        ("led_brightness", "10".into()),
    ])
}

/// The UDP port Mix Flasher listens on (RuView's default).
pub const UDP_PORT: u16 = 5005;

/// Only accept packets from the home network.
pub fn sender_allowed(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(a) => a.is_private() || a.is_loopback() || a.is_link_local(),
        std::net::IpAddr::V6(a) => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
    }
}

// ---------------------------------------------------------------- packets

#[derive(Debug, Clone, PartialEq)]
pub struct Vitals {
    pub node: u8,
    pub presence: bool,
    pub fall: bool,
    pub motion: bool,
    pub breathing_bpm: f32,
    pub heart_bpm: f32,
    pub rssi: i8,
    pub persons: u8,
    pub motion_energy: f32,
    pub presence_score: f32,
    pub timestamp_ms: u32,
    /// Only in fused packets (CSI plus an mmWave radar): distance to the nearest target, cm.
    pub radar_distance_cm: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    Csi { node: u8, antennas: u8, subcarriers: u16, freq_mhz: u32, seq: u32, rssi: i8, noise: i8, flags: u8, amplitudes: Vec<f32>, phases: Vec<f32> },
    Vitals(Vitals),
    Features { node: u8, seq: u16, ts_us: i64, values: [f32; 8] },
    State { node: u8, seq: u16, motion: f32, presence: f32, breathing_bpm: f32, breathing_conf: f32, heart_bpm: f32, heart_conf: f32, quality: u16 },
    Wasm { node: u8, module: u8, events: Vec<(u8, f32)> },
    Other { magic: u32 },
}

const MAX_IQ_PAIRS: usize = 1024;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn f32le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
/// A float from the wire, with NaN and infinities turned into 0 so charts never break.
fn fin(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// IEEE CRC-32, as the firmware computes it for feature-state packets.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// Reads one UDP packet. Err for anything malformed (wrong length, impossible sizes, bad CRC).
pub fn parse(b: &[u8]) -> Result<Packet, String> {
    if b.len() < 5 {
        return Err("too short".into());
    }
    let magic = u32le(b, 0);
    match magic {
        0xC511_0001 => {
            if b.len() < 20 {
                return Err("CSI header too short".into());
            }
            let antennas = b[5];
            let subcarriers = u16le(b, 6);
            if antennas == 0 || antennas > 4 {
                return Err("bad antenna count".into());
            }
            let pairs = usize::from(antennas) * usize::from(subcarriers);
            if pairs == 0 || pairs > MAX_IQ_PAIRS || b.len() != 20 + pairs * 2 {
                return Err("CSI size doesn't match its header".into());
            }
            let iq: Vec<(f32, f32)> = b[20..].as_chunks::<2>().0.iter().map(|p| (f32::from(p[0] as i8), f32::from(p[1] as i8))).collect();
            let amplitudes = iq.iter().map(|(x, y)| x.hypot(*y)).collect();
            // Phase (radians): breathing moves it more cleanly than it moves the amplitude.
            let phases = iq.iter().map(|(x, y)| y.atan2(*x)).collect();
            Ok(Packet::Csi { node: b[4], antennas, subcarriers, freq_mhz: u32le(b, 8), seq: u32le(b, 12), rssi: b[16] as i8, noise: b[17] as i8, flags: b[19], amplitudes, phases })
        }
        0xC511_0002 | 0xC511_0004 => {
            let fused = magic == 0xC511_0004;
            if b.len() != if fused { 48 } else { 32 } {
                return Err("vitals packet has the wrong size".into());
            }
            Ok(Packet::Vitals(Vitals {
                node: b[4],
                presence: b[5] & 1 != 0,
                fall: b[5] & 2 != 0,
                motion: b[5] & 4 != 0,
                breathing_bpm: f32::from(u16le(b, 6)) / 100.0,
                #[allow(clippy::cast_precision_loss)]
                heart_bpm: u32le(b, 8) as f32 / 10_000.0,
                rssi: b[12] as i8,
                persons: b[13],
                motion_energy: fin(f32le(b, 16)),
                presence_score: fin(f32le(b, 20)),
                timestamp_ms: u32le(b, 24),
                radar_distance_cm: fused.then(|| fin(f32le(b, 40))),
            }))
        }
        0xC511_0003 => {
            if b.len() != 48 {
                return Err("feature packet has the wrong size".into());
            }
            let mut values = [0f32; 8];
            for (i, v) in values.iter_mut().enumerate() {
                *v = fin(f32le(b, 16 + i * 4));
            }
            Ok(Packet::Features { node: b[4], seq: u16le(b, 6), ts_us: i64::from_le_bytes(b[8..16].try_into().unwrap_or_default()), values })
        }
        0xC511_0006 => {
            if b.len() != 60 {
                return Err("state packet has the wrong size".into());
            }
            if crc32(&b[..56]) != u32le(b, 56) {
                return Err("state packet failed its checksum".into());
            }
            Ok(Packet::State {
                node: b[4],
                seq: u16le(b, 6),
                motion: fin(f32le(b, 16)),
                presence: fin(f32le(b, 20)),
                breathing_bpm: fin(f32le(b, 24)),
                breathing_conf: fin(f32le(b, 28)),
                heart_bpm: fin(f32le(b, 32)),
                heart_conf: fin(f32le(b, 36)),
                quality: u16le(b, 52),
            })
        }
        0xC511_0007 => {
            if b.len() < 8 {
                return Err("WASM packet too short".into());
            }
            let n = usize::from(u16le(b, 6));
            if n > 16 || b.len() < 8 + n * 5 {
                return Err("WASM event count doesn't fit".into());
            }
            let events = (0..n).map(|i| (b[8 + i * 5], fin(f32le(b, 9 + i * 5)))).collect();
            Ok(Packet::Wasm { node: b[4], module: b[5], events })
        }
        _ => Ok(Packet::Other { magic }),
    }
}

// ---------------------------------------------------------------- motion avatar

/// COCO-17 joint order.
pub const JOINTS: [&str; 17] = [
    "nose", "left eye", "right eye", "left ear", "right ear", "left shoulder", "right shoulder", "left elbow", "right elbow",
    "left wrist", "right wrist", "left hip", "right hip", "left knee", "right knee", "left ankle", "right ankle",
];

/// Bones to draw between joints.
pub const BONES: [(usize, usize); 16] = [
    (0, 1), (0, 2), (1, 3), (2, 4), (5, 6), (5, 7), (7, 9), (6, 8), (8, 10), (5, 11), (6, 12), (11, 12), (11, 13), (13, 15), (12, 14), (14, 16),
];

/// Joint positions in metres for a standing 1.7 m figure, feet at the origin, y up, facing +z.
/// `motion` 0..1 drives a walking cycle above 0.55 (the threshold RuView uses); `breathing_bpm`
/// moves the chest. This is an illustration of the signal levels, not a measured pose.
pub fn avatar(motion: f32, breathing_bpm: f32, t: f32) -> [[f32; 3]; 17] {
    let m = motion.clamp(0.0, 1.0);
    let walking = m > 0.55;
    let step = if walking { (t * 6.0).sin() * 0.35 * m } else { 0.0 };
    let bpm = if breathing_bpm.is_finite() && breathing_bpm > 1.0 { breathing_bpm.clamp(4.0, 40.0) } else { 14.0 };
    let breath = (t * bpm / 60.0 * std::f32::consts::TAU).sin() * 0.012;
    let sway = if walking { 0.0 } else { (t * 0.7).sin() * 0.01 };
    let sh = 1.42 + breath;
    let hip = 0.95;
    let knee = |s: f32| [0.0, 0.5, s * 0.5];
    let ankle = |s: f32| [0.0, 0.05, s];
    let lk = knee(step);
    let rk = knee(-step);
    let la = ankle(step);
    let ra = ankle(-step);
    let arm = -step * 0.6;
    [
        [sway, 1.62 + breath, 0.08],
        [sway - 0.03, 1.65 + breath, 0.07],
        [sway + 0.03, 1.65 + breath, 0.07],
        [sway - 0.07, 1.63 + breath, 0.0],
        [sway + 0.07, 1.63 + breath, 0.0],
        [-0.19, sh, 0.0],
        [0.19, sh, 0.0],
        [-0.23, 1.15, arm * 0.5],
        [0.23, 1.15, -arm * 0.5],
        [-0.25, 0.88, arm],
        [0.25, 0.88, -arm],
        [-0.11, hip, 0.0],
        [0.11, hip, 0.0],
        [-0.12, lk[1], lk[2]],
        [0.12, rk[1], rk[2]],
        [-0.12, la[1], la[2]],
        [0.12, ra[1], ra[2]],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(chip: u16, size_code: u8) -> Vec<u8> {
        let mut b = vec![0u8; 32];
        b[0] = 0xE9;
        b[3] = size_code << 4;
        b[12..14].copy_from_slice(&chip.to_le_bytes());
        b
    }

    fn bundle(v: &Variant, chip: u16, size_code: u8) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut sums = String::new();
        for (_, name) in v.files {
            let data = if name.starts_with("partition") {
                let mut p = vec![0xAA, 0x50];
                p.resize(64, 0xFF);
                p
            } else if name.starts_with("ota_data") {
                vec![0xFF; 64]
            } else {
                header(chip, size_code)
            };
            sums.push_str(&format!("{}  {name}\n", sha256_hex(&data)));
            files.insert((*name).to_string(), data);
        }
        files.insert("SHA256SUMS.txt".into(), sums.into_bytes());
        files
    }

    #[test]
    fn chips_and_variants_line_up() {
        assert_eq!(Chip::from_image_id(9), Chip::Esp32S3);
        assert_eq!(Chip::from_image_id(13), Chip::Esp32C6);
        assert_eq!(Chip::from_image_id(23), Chip::Esp32C5);
        assert_eq!(Chip::from_esptool_name("ESP32-S3"), Some(Chip::Esp32S3));
        for v in VARIANTS {
            assert!(unsupported_reason(v.chip).is_none());
            assert_eq!(v.files.len(), 4);
            assert!(v.files.windows(2).all(|w| w[0].0 < w[1].0), "{} offsets in order", v.id);
            // The bootloader address is chip specific: 0x2000 on the C5, 0x0 on the others.
            assert_eq!(v.files[0].0, if v.chip == Chip::Esp32C5 { 0x2000 } else { 0 });
        }
        for c in [Chip::Esp32, Chip::Esp32S2, Chip::Esp32C3, Chip::Esp32H2] {
            assert!(unsupported_reason(c).is_some() && variants_for(c).is_empty());
        }
        assert_eq!(variants_for(Chip::Esp32S3).len(), 2);
    }

    #[test]
    fn a_good_bundle_passes_and_every_mismatch_is_refused() {
        let s3 = &VARIANTS[0];
        let good = bundle(s3, 9, 2);
        assert!(check_bundle(s3, &good, Chip::Esp32S3, 8 * MB).is_ok());
        // Wrong board, too little flash.
        assert!(check_bundle(s3, &good, Chip::Esp32C6, 8 * MB).is_err());
        assert!(check_bundle(s3, &good, Chip::Esp32S3, 2 * MB).is_err());
        // Images built for another chip, even with correct checksums.
        assert!(check_bundle(s3, &bundle(s3, 13, 2), Chip::Esp32S3, 8 * MB).unwrap_err().contains("built for"));
        // An 8 MB image on a 4 MB board.
        assert!(check_bundle(s3, &bundle(s3, 9, 3), Chip::Esp32S3, 4 * MB).is_err());
        // A changed byte.
        let mut bad = good.clone();
        bad.get_mut("esp32-csi-node-4mb.bin").unwrap()[20] ^= 1;
        assert!(check_bundle(s3, &bad, Chip::Esp32S3, 8 * MB).unwrap_err().contains("checksum"));
        // A missing file or missing sums.
        let mut missing = good.clone();
        missing.remove("bootloader.bin");
        assert!(check_bundle(s3, &missing, Chip::Esp32S3, 8 * MB).is_err());
        let mut nosums = good;
        nosums.remove("SHA256SUMS.txt");
        assert!(check_bundle(s3, &nosums, Chip::Esp32S3, 8 * MB).is_err());
    }

    #[test]
    fn real_release_sums_parse() {
        let text = "b2297f7bc0d3d4e8dda5c8a748ec2cfa85f552ba15e9f098677e9ead54cd674f  esp32-csi-node-firmware-4mb.tar.gz\nnot a line\n";
        let s = parse_sums(text);
        assert_eq!(s.len(), 1);
        assert!(s.contains_key("esp32-csi-node-firmware-4mb.tar.gz"));
    }

    #[test]
    fn flash_commands_back_up_first_and_refuse_odd_ports() {
        let [backup, write] = flash_commands(&VARIANTS[3], "/dev/ttyACM0", "/fw", "/b/backup.bin").unwrap();
        assert!(backup.contains(&"read_flash".to_string()) && backup.last().unwrap() == "/b/backup.bin");
        let i = write.iter().position(|a| a == "0x2000").unwrap();
        assert_eq!(write[i + 1], "/fw/bootloader.bin");
        assert!(write.contains(&"esp32c5".to_string()));
        assert!(!write.iter().any(|a| a.contains("efuse") || a == "erase_flash"));
        for p in ["/dev/sda", "/dev/ttyUSB0 --after", "/dev/ttyUSB0,x", "COM7"] {
            assert!(flash_commands(&VARIANTS[0], p, "/fw", "/b").is_err(), "{p}");
        }
    }

    #[test]
    fn setup_only_points_nodes_at_a_home_address_and_calms_the_led() {
        let s = setup_settings(3, "192.168.1.20".parse().unwrap()).unwrap();
        assert!(s.contains(&("target_ip", "192.168.1.20".into())));
        assert!(s.contains(&("led_mode", "1".into())));
        assert!(setup_settings(3, "8.8.8.8".parse().unwrap()).is_err());
        assert!(sender_allowed("10.0.0.5".parse().unwrap()));
        assert!(sender_allowed("fe80::1".parse().unwrap()));
        assert!(!sender_allowed("1.2.3.4".parse().unwrap()));
        assert!(!sender_allowed("2001:db8::1".parse().unwrap()));
    }

    fn csi_frame(node: u8, ant: u8, pairs: &[(i8, i8)]) -> Vec<u8> {
        let mut b = 0xC511_0001u32.to_le_bytes().to_vec();
        b.push(node);
        b.push(ant);
        b.extend_from_slice(&u16::try_from(pairs.len() / usize::from(ant)).unwrap().to_le_bytes());
        b.extend_from_slice(&2437u32.to_le_bytes());
        b.extend_from_slice(&7u32.to_le_bytes());
        b.push((-50i8) as u8);
        b.push((-95i8) as u8);
        b.push(0);
        b.push(0);
        for (i, q) in pairs {
            b.push(*i as u8);
            b.push(*q as u8);
        }
        b
    }

    #[test]
    fn csi_frames_decode_and_bad_sizes_are_refused() {
        let f = csi_frame(2, 1, &[(30, 40), (0, -50), (3, 4)]);
        match parse(&f).unwrap() {
            Packet::Csi { node, subcarriers, rssi, amplitudes, freq_mhz, seq, .. } => {
                assert_eq!((node, subcarriers, rssi, freq_mhz, seq), (2, 3, -50, 2437, 7));
                assert_eq!(amplitudes, vec![50.0, 50.0, 5.0]);
            }
            p => panic!("{p:?}"),
        }
        let mut short = f.clone();
        short.pop();
        assert!(parse(&short).is_err());
        let mut zero_ant = f.clone();
        zero_ant[5] = 0;
        assert!(parse(&zero_ant).is_err());
        let mut huge = f;
        huge[6] = 0xFF;
        huge[7] = 0xFF;
        assert!(parse(&huge).is_err());
    }

    #[test]
    fn vitals_use_the_firmware_scaling() {
        let mut b = 0xC511_0002u32.to_le_bytes().to_vec();
        b.extend_from_slice(&[4, 0b101]);
        b.extend_from_slice(&1550u16.to_le_bytes()); // 15.5 breaths/min
        b.extend_from_slice(&720_000u32.to_le_bytes()); // 72 beats/min
        b.extend_from_slice(&[(-60i8) as u8, 1, 0, 0]);
        b.extend_from_slice(&0.8f32.to_le_bytes());
        b.extend_from_slice(&f32::NAN.to_le_bytes());
        b.extend_from_slice(&1234u32.to_le_bytes());
        b.extend_from_slice(&[0; 4]);
        let Packet::Vitals(v) = parse(&b).unwrap() else { panic!() };
        assert!(v.presence && !v.fall && v.motion);
        assert!((v.breathing_bpm - 15.5).abs() < 1e-4 && (v.heart_bpm - 72.0).abs() < 1e-3);
        assert_eq!((v.node, v.rssi, v.persons, v.timestamp_ms), (4, -60, 1, 1234));
        assert!((v.presence_score - 0.0).abs() < f32::EPSILON, "NaN from the wire becomes 0");
        assert!(v.radar_distance_cm.is_none());
        b.pop();
        assert!(parse(&b).is_err());
    }

    #[test]
    fn state_packets_need_a_good_checksum() {
        let mut b = 0xC511_0006u32.to_le_bytes().to_vec();
        b.extend_from_slice(&[1, 0, 9, 0]);
        b.extend_from_slice(&[0; 8]);
        for x in [0.5f32, 0.9, 14.0, 0.7, 65.0, 0.4, 0.0, 0.0, 1.0] {
            b.extend_from_slice(&x.to_le_bytes());
        }
        b.extend_from_slice(&[3, 0, 0, 0]);
        let c = crc32(&b);
        b.extend_from_slice(&c.to_le_bytes());
        assert_eq!(b.len(), 60);
        assert!(matches!(parse(&b).unwrap(), Packet::State { node: 1, seq: 9, quality: 3, .. }));
        b[20] ^= 1;
        assert!(parse(&b).is_err());
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926); // the standard CRC-32 check value
    }

    #[test]
    fn random_bytes_never_crash_the_reader() {
        // A small deterministic generator, so the test needs no extra crates.
        let mut x = 0x1234_5678u32;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        for _ in 0..20_000 {
            let len = (next() % 200) as usize;
            let mut b: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if len >= 4 && next() % 2 == 0 {
                let magic = 0xC511_0001 + (next() % 8);
                b[..4].copy_from_slice(&magic.to_le_bytes());
            }
            let _ = parse(&b);
        }
    }

    /// Checks the real downloaded bundles: FB_RUVIEW_DIR=<dir with b-4mb, b-8mb, b-c6-4mb, b-c5-4mb>.
    #[test]
    #[ignore = "needs the downloaded RuView release"]
    fn real_bundles_pass_for_their_own_chip_only() {
        let dir = std::path::PathBuf::from(std::env::var("FB_RUVIEW_DIR").unwrap());
        let folder = |v: &Variant| match v.id {
            "s3-4mb" => "b-4mb",
            "s3-8mb-display" => "b-8mb",
            "c6-4mb" => "b-c6-4mb",
            _ => "b-c5-4mb",
        };
        for v in VARIANTS {
            let mut files = BTreeMap::new();
            for e in std::fs::read_dir(dir.join(folder(v))).unwrap() {
                let e = e.unwrap();
                files.insert(e.file_name().to_string_lossy().to_string(), std::fs::read(e.path()).unwrap());
            }
            check_bundle(v, &files, v.chip, 8 * MB).unwrap_or_else(|e| panic!("{}: {e}", v.id));
            for other in [Chip::Esp32S3, Chip::Esp32C6, Chip::Esp32C5].into_iter().filter(|c| *c != v.chip) {
                assert!(check_bundle(v, &files, other, 8 * MB).is_err());
            }
        }
    }

    #[test]
    fn avatar_walks_only_when_motion_is_high_and_stays_human_sized() {
        let still = avatar(0.1, 15.0, 1.3);
        let walk_a = avatar(0.9, 15.0, 0.2);
        let walk_b = avatar(0.9, 15.0, 0.7);
        assert!((still[15][2] - still[16][2]).abs() < 1e-6, "feet together when still");
        assert!((walk_a[15][2] - walk_b[15][2]).abs() > 0.05, "feet move when walking");
        for p in avatar(f32::NAN, f32::INFINITY, 3.0) {
            assert!(p.iter().all(|v| v.is_finite()));
            assert!((0.0..=1.8).contains(&p[1]));
        }
    }
}
