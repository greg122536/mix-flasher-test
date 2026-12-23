//! The BIOS guide: what to do after the CH341A is plugged in.
//!
//! Steps, in order (each one must pass before the next opens):
//! 1. Choose what's being worked on (a supported computer, or a loose chip for practice).
//! 2. The one-time 3.3 V check of the programmer (remembered per programmer).
//! 3. Getting the computer ready (power out, batteries out) and finding the chip by its marking.
//! 4. Clip on, then USB, then a connection test: the chip must be found the same way every time.
//! 5. Backup: three reads that must match exactly, saved with a SHA-256.
//! 6. Optional: write a firmware file or restore a backup, only with a matching backup of that
//!    same chip, a size that matches, and a typed confirmation.
//!
//! Only the CH341A on the clip is ever used (see [`crate::programmer`]).

use crate::programmer;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// A computer Mix Flasher has a guide for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Computer {
    pub id: &'static str,
    pub name: &'static str,
    /// Chip sizes in bytes, largest first (the order they're done in).
    pub chips: &'static [u64],
    /// How to get to the chips.
    pub open_up: &'static str,
    /// Anything special.
    pub note: &'static str,
}

const MB: u64 = 1024 * 1024;

pub const COMPUTERS: &[Computer] = &[
    Computer {
        id: "practice",
        name: "A loose chip in the programmer's socket (practice first)",
        chips: &[],
        open_up: "Put a spare 25-series chip (a W25Q64 costs a couple of dollars) into the CH341A's socket in the \u{201c}25\u{201d} area, pin 1 (the dot) towards the lever. No clip needed. This is the safest way to learn the steps.",
        note: "Nothing on a computer is touched.",
    },
    Computer {
        id: "x230",
        name: "ThinkPad X230 / X230T",
        chips: &[8 * MB, 4 * MB],
        open_up: "Take out the keyboard and the palmrest. The two chips are on the board under a black film near the ExpressCard slot. Lift the film; don't tear it off.",
        note: "Two chips: an 8 MB one and a 4 MB one. Each is backed up on its own.",
    },
    Computer {
        id: "t430",
        name: "ThinkPad T430",
        chips: &[8 * MB, 4 * MB],
        open_up: "Take out the keyboard and the palmrest. The two chips are on the board under the palmrest, under a black film.",
        note: "Two chips: an 8 MB one and a 4 MB one. Each is backed up on its own.",
    },
    Computer {
        id: "t440p",
        name: "ThinkPad T440p / W541",
        chips: &[8 * MB, 4 * MB],
        open_up: "Take off the big cover on the bottom. The two chips are on the board under it.",
        note: "Two chips: an 8 MB one and a 4 MB one. Each is backed up on its own.",
    },
    Computer {
        id: "x200",
        name: "ThinkPad X200",
        chips: &[8 * MB],
        open_up: "Take out the keyboard and the palmrest. The chip is on the board under the palmrest.",
        note: "Some X200s have a flat chip with no legs (WSON-8). A clip can't grip that one: you need a probe adapter instead. Stop here if your chip has no legs.",
    },
    Computer {
        id: "t400",
        name: "ThinkPad T400",
        chips: &[8 * MB],
        open_up: "The chip is on the underside of the main board, so the board has to come out. Follow a T400 disassembly guide (the hardware maintenance manual) first.",
        note: "This is the hardest one: take your time and photograph each step.",
    },
    Computer {
        id: "optiplex",
        name: "Dell OptiPlex 7010 / 9010",
        chips: &[8 * MB, 4 * MB],
        open_up: "Open the case. The two chips are 8-pin chips on the main board; read their markings to tell which is which.",
        note: "Two chips: an 8 MB one and a 4 MB one. Each is backed up on its own.",
    },
    Computer {
        id: "other",
        name: "Another computer or board",
        chips: &[],
        open_up: "Find the 8-pin 25-series chip on the board (it usually says 25Q, 25L or 25X on top). It's often near the coin battery.",
        note: "Mix Flasher can read and back up any 3.3 V 25-series chip. Writing needs a file made for that exact board.",
    },
];

#[must_use]
pub fn computer(id: &str) -> Option<&'static Computer> {
    COMPUTERS.iter().find(|c| c.id == id)
}

/// What a chip's marking says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipInfo {
    pub family: &'static str,
    pub bytes: u64,
    /// 1.8 V chips need a 1.8 V adapter; the CH341A alone would damage them.
    pub low_voltage: bool,
}

/// Reads a marking like "W25Q64FV", "25Q64", "MX25L6406E", "GD25Q32", "W25Q64FW" (1.8 V).
#[must_use]
pub fn chip_from_marking(marking: &str) -> Option<ChipInfo> {
    let m: String = marking.to_uppercase().chars().filter(char::is_ascii_alphanumeric).collect();
    // (prefix, family, low voltage)
    const FAMILIES: &[(&str, &str, bool)] = &[
        ("MX25U", "Macronix MX25U (1.8 V)", true),
        ("GD25LQ", "GigaDevice GD25LQ (1.8 V)", true),
        ("GD25LB", "GigaDevice GD25LB (1.8 V)", true),
        ("W25Q", "Winbond W25Q", false),
        ("MX25L", "Macronix MX25L", false),
        ("GD25Q", "GigaDevice GD25Q", false),
        ("GD25B", "GigaDevice GD25B", false),
        ("EN25QH", "Eon EN25QH", false),
        ("EN25Q", "Eon EN25Q", false),
        ("EN25F", "Eon EN25F", false),
        ("S25FL", "Spansion/Cypress S25FL", false),
        ("AT25DF", "Atmel/Adesto AT25DF", false),
        ("SST25VF", "SST25VF", false),
        ("XM25QH", "XMC XM25QH", false),
        ("IS25LP", "ISSI IS25LP", false),
        ("BY25Q", "Boya BY25Q", false),
        ("ZB25VQ", "Zbit ZB25VQ", false),
        ("FM25Q", "Fudan FM25Q", false),
        ("PM25LQ", "PMC PM25LQ", false),
        // Bare markings last, so a longer name above wins.
        ("25Q", "Winbond W25Q", false),
        ("25L", "Macronix MX25L", false),
    ];
    let pos_fam = FAMILIES.iter().find_map(|(p, f, lv)| m.find(p).map(|i| (i + p.len(), *f, *lv)))?;
    let (start, family, mut low) = pos_fam;
    let rest = &m[start..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = &rest[digits.len()..];
    // Macronix and others write the size as the first 2-3 digits of a 4-digit number: 6406 -> 64, 3206 -> 32, 12835 -> 128.
    let mbit: u64 = ["512", "256", "128", "64", "32", "16", "80", "40", "20", "10"]
        .iter()
        .find(|s| digits.starts_with(*s))
        .and_then(|s| s.parse().ok())?;
    let mbit = match mbit {
        80 => 8,
        40 => 4,
        20 => 2,
        10 => 1,
        n => n,
    };
    // Winbond's 1.8 V parts end in W (W25Q64FW, W25Q128JW); "FV/JV/BV/CV" are 3.3 V.
    if family.starts_with("Winbond") && (after.starts_with("FW") || after.starts_with("JW") || after.starts_with("DW") || after.starts_with("NW")) {
        low = true;
    }
    Some(ChipInfo { family, bytes: mbit * MB / 8, low_voltage: low })
}

/// Human size: "8 MB", "512 KB".
#[must_use]
pub fn size_text(bytes: u64) -> String {
    if bytes >= MB { format!("{} MB", bytes / MB) } else { format!("{} KB", bytes / 1024) }
}

/// The socket holes measured in the 3.3 V check, with what they are.
pub const VOLT_HOLES: &[(u8, &str)] = &[(8, "VCC (power)"), (1, "CS"), (5, "MOSI / DI"), (6, "CLK")];

/// Judges the multimeter readings (volts, in the order of [`VOLT_HOLES`]).
pub fn judge_volts(readings: &[f32]) -> Result<(), String> {
    if readings.len() != VOLT_HOLES.len() {
        return Err("Fill in all four readings.".into());
    }
    if readings.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 20.0) {
        return Err("A reading looks wrong. Measure again with the black probe on hole 4 (GND).".into());
    }
    let power = readings[0];
    if power < 2.9 {
        return Err(format!(
            "Hole 8 shows {power:.1} V: the programmer isn't giving power. Make sure it's plugged into USB, the yellow jumper is on 1-2 (3.3 V), and the black probe is on hole 4."
        ));
    }
    let bad: Vec<String> = VOLT_HOLES.iter().zip(readings).filter(|(_, v)| **v > 3.6).map(|((h, n), v)| format!("hole {h} ({n}) = {v:.1} V")).collect();
    if !bad.is_empty() {
        return Err(format!(
            "Too high: {}. This programmer sends 5 V on the data lines, which can damage the chip and the computer. Don't use it on a computer. Fix it with the well-known 3.3 V modification, buy a 3.3 V-fixed CH341A (often green, \u{201c}v1.7\u{201d}), or use a Raspberry Pi Pico as the programmer.",
            bad.join(", ")
        ));
    }
    Ok(())
}

/// Where the "this programmer passed the 3.3 V check" notes are kept.
#[must_use]
pub fn checked_file(data_dir: &Path) -> PathBuf {
    data_dir.join("programmers-checked.txt")
}

/// True if the programmer with `key` (see `Device::key`) passed the 3.3 V check before.
#[must_use]
pub fn was_checked(data_dir: &Path, key: &str) -> bool {
    fs::read_to_string(checked_file(data_dir)).is_ok_and(|t| t.lines().any(|l| l.split('\t').next() == Some(key)))
}

pub fn remember_checked(data_dir: &Path, key: &str, readings: &[f32]) -> std::io::Result<()> {
    use std::io::Write as _;
    fs::create_dir_all(data_dir)?;
    let mut f = fs::OpenOptions::new().create(true).append(true).open(checked_file(data_dir))?;
    let r: Vec<String> = readings.iter().map(|v| format!("{v:.2}")).collect();
    writeln!(f, "{key}\t{}", r.join(","))
}

/// What one flashprog probe said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// One chip definition matched.
    Found { name: String, bytes: u64 },
    /// Several definitions fit the same chip; any of them reads it. `bytes` is their size if they all agree.
    Several { names: Vec<String>, bytes: Option<u64> },
    /// Nothing answered (or garbage answered).
    NotFound,
    /// The programmer itself couldn't be used.
    NoProgrammer(String),
}

/// Reads flashprog's (or flashrom's) output from a probe or read.
#[must_use]
pub fn parse_probe(out: &str) -> Probe {
    let lower = out.to_lowercase();
    if lower.contains("could not find usb device") || lower.contains("couldn't open device") || lower.contains("access denied") || lower.contains("permission denied") || lower.contains("libusb_open") {
        let why = if lower.contains("access denied") || lower.contains("permission denied") {
            "Mix Flasher isn't allowed to open the CH341A. Install the udev rule (Setup tab), then unplug it and plug it back in."
        } else {
            "The CH341A didn't answer. Unplug it, wait a few seconds and plug it back in."
        };
        return Probe::NoProgrammer(why.into());
    }
    let mut found: Vec<(String, u64)> = Vec::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Found ") else { continue };
        let Some(q1) = rest.find('"') else { continue };
        let Some(q2) = rest[q1 + 1..].find('"') else { continue };
        let name = rest[q1 + 1..q1 + 1 + q2].to_string();
        let after = &rest[q1 + 2 + q2..];
        let kb: u64 = after.trim_start_matches([' ', '(']).split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        // A chip whose ID didn't make sense (bad contact) shows as "unknown" with no size.
        if kb == 0 || name.to_lowercase().contains("unknown") {
            continue;
        }
        if !found.iter().any(|(n, _)| *n == name) {
            found.push((name, kb * 1024));
        }
    }
    match found.len() {
        0 => Probe::NotFound,
        1 => Probe::Found { name: found[0].0.clone(), bytes: found[0].1 },
        _ => {
            let size = found[0].1;
            let bytes = found.iter().all(|(_, b)| *b == size).then_some(size);
            Probe::Several { names: found.into_iter().map(|(n, _)| n).collect(), bytes }
        }
    }
}

impl Probe {
    /// The chip definition to pass with `-c`, and the size.
    #[must_use]
    pub fn chip(&self) -> Option<(String, u64)> {
        match self {
            Probe::Found { name, bytes } => Some((name.clone(), *bytes)),
            Probe::Several { names, bytes: Some(b) } => names.first().map(|n| (n.clone(), *b)),
            _ => None,
        }
    }
}

/// Plain advice when the chip isn't found.
pub const NOT_FOUND_ADVICE: &[&str] = &[
    "Is everything still unplugged from the computer (charger, main battery, coin battery)? A powered board pulls the chip away from the programmer.",
    "Is the red wire (pin 1) on the corner of the chip with the dot?",
    "Is the clip square on the chip, with every tooth on a leg? Take it off and press it on again firmly.",
    "Is the clip's ribbon in the \u{201c}25\u{201d} area of the socket, pin 1 towards the lever?",
    "Try the other chip if there are two: you may be on the wrong one.",
];

/// The flashprog/flashrom arguments to probe the chip on the clip.
pub fn probe_args() -> Result<Vec<String>, String> {
    Ok(vec!["-p".into(), programmer::programmer_arg("ch341a_spi", None)?])
}

/// Arguments to read the chip into `file`.
pub fn read_args(chip: &str, file: &Path) -> Result<Vec<String>, String> {
    Ok(vec!["-p".into(), programmer::programmer_arg("ch341a_spi", None)?, "-c".into(), chip.into(), "-r".into(), file.display().to_string()])
}

/// Arguments to write `file` (flashprog checks what it wrote by reading it back).
pub fn write_args(chip: &str, file: &Path) -> Result<Vec<String>, String> {
    Ok(vec!["-p".into(), programmer::programmer_arg("ch341a_spi", None)?, "-c".into(), chip.into(), "-w".into(), file.display().to_string()])
}

/// True if flashprog said the write was checked.
#[must_use]
pub fn write_verified(out: &str) -> bool {
    out.contains("VERIFIED")
}

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a read: it must be the chip's size and not blank (all 0xFF or all 0x00 means the clip
/// wasn't touching).
pub fn check_read(bytes: &[u8], expected: u64) -> Result<(), String> {
    if bytes.len() as u64 != expected {
        return Err(format!("The read was {} but the chip is {}. Try again.", size_text(bytes.len() as u64), size_text(expected)));
    }
    if bytes.iter().all(|b| *b == 0xFF) || bytes.iter().all(|b| *b == 0) {
        return Err("The read came back blank. That almost always means the clip lost contact. Press it on again and retry.".into());
    }
    Ok(())
}

/// Compares the reads. All must be identical; returns their SHA-256.
pub fn reads_agree(hashes: &[String]) -> Result<String, String> {
    match hashes.first() {
        None => Err("Nothing was read.".into()),
        Some(h) if hashes.iter().all(|x| x == h) => Ok(h.clone()),
        Some(_) => Err("The reads didn't match each other, so the connection isn't steady. Press the clip on again (or reseat it) and retry. Nothing has been changed on the chip.".into()),
    }
}

/// A saved backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub file: PathBuf,
    pub sha256: String,
    pub chip: String,
    pub bytes: u64,
}

/// Saves a checked read as a backup, with a `.sha256` file beside it. Never overwrites.
pub fn save_backup(dir: &Path, computer: &str, chip: &str, stamp: &str, data: &[u8]) -> Result<Backup, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Couldn't make the backup folder: {e}"))?;
    let safe = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect::<String>();
    let name = format!("{}-{}-{}-{}", safe(computer), safe(chip), size_text(data.len() as u64).replace(' ', ""), safe(stamp));
    let file = dir.join(format!("{name}.bin"));
    if file.exists() {
        return Err(format!("{} already exists; nothing was overwritten.", file.display()));
    }
    let sha = sha256_hex(data);
    let mut f = {
        use std::os::unix::fs::OpenOptionsExt as _;
        // Owner-only: a BIOS image can hold serial numbers and network addresses.
        fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file)
    }.map_err(|e| format!("Couldn't save the backup: {e}"))?;
    std::io::Write::write_all(&mut f, data).map_err(|e| format!("Couldn't save the backup: {e}"))?;
    f.sync_all().map_err(|e| e.to_string())?;
    fs::write(dir.join(format!("{name}.bin.sha256")), format!("{sha}  {name}.bin\n")).map_err(|e| e.to_string())?;
    Ok(Backup { file, sha256: sha, chip: chip.into(), bytes: data.len() as u64 })
}

/// Backups already saved for a chip of `bytes`, newest first. A backup only counts if its
/// `.sha256` file still matches.
#[must_use]
pub fn backups_for(dir: &Path, bytes: u64) -> Vec<PathBuf> {
    let mut out: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "bin"))
        .filter(|p| fs::metadata(p).is_ok_and(|m| m.len() == bytes))
        .filter(|p| backup_intact(p))
        .map(|p| (fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.0));
    out.into_iter().map(|(_, p)| p).collect()
}

/// True if the backup's `.sha256` file matches its contents.
#[must_use]
pub fn backup_intact(file: &Path) -> bool {
    let sums = PathBuf::from(format!("{}.sha256", file.display()));
    let (Ok(want), Ok(data)) = (fs::read_to_string(sums), fs::read(file)) else { return false };
    want.split_whitespace().next() == Some(sha256_hex(&data).as_str())
}

/// The saved backup whose contents are exactly `sha256`, if there is one (its `.sha256` file must
/// still match too).
#[must_use]
pub fn backup_with(dir: &Path, bytes: u64, sha256: &str) -> Option<PathBuf> {
    backups_for(dir, bytes).into_iter().find(|p| fs::read(p).is_ok_and(|d| sha256_hex(&d) == sha256))
}

/// True if the data starts like a full Intel image (a flash descriptor at 0x10).
#[must_use]
pub fn has_descriptor(data: &[u8]) -> bool {
    data.get(0x10..0x14) == Some(&[0x5a, 0xa5, 0xf0, 0x0f])
}

/// Compares a new image with what's on the chip now. A chip that holds a full Intel image
/// (descriptor, ME, BIOS) must get a full image, and a chip that holds only part of one (the
/// second chip of a two-chip computer) must not get a full image: the wrong kind won't start.
pub fn same_layout(on_chip: &[u8], new: &[u8]) -> Result<(), String> {
    match (has_descriptor(on_chip), has_descriptor(new)) {
        (true, false) => Err("The chip holds a full image (it starts with Intel's flash descriptor), but this file doesn't. It's probably only the BIOS part, or for another computer: the computer wouldn't start with it.".into()),
        (false, true) => Err("This file is a full image (it starts with Intel's flash descriptor), but this chip only holds part of one. On a two-chip computer, write the part made for this chip.".into()),
        _ => Ok(()),
    }
}

/// Checks a firmware file before it may be written to a chip of `chip_bytes`.
///
/// - the size must match the chip exactly;
/// - a blank file is refused;
/// - a full Intel image (it starts with a flash descriptor) whose Intel ME region is empty is
///   refused: release images that had the ME removed must be prepared first (for Libreboot, with
///   its "inject" step), or the computer won't start.
pub fn check_image(data: &[u8], chip_bytes: u64) -> Result<(), String> {
    if data.len() as u64 != chip_bytes {
        return Err(format!(
            "This file is {} but the chip is {}. Use a file made for this chip (for two-chip computers, Mix Flasher splits a full image for you).",
            size_text(data.len() as u64),
            size_text(chip_bytes)
        ));
    }
    if data.iter().all(|b| *b == 0xFF) || data.iter().all(|b| *b == 0) {
        return Err("This file is blank.".into());
    }
    if me_region_empty(data) == Some(true) {
        return Err("This image has an empty Intel ME region. The computer wouldn't start with it. Prepare it first (for Libreboot: run its \u{201c}inject\u{201d} step for your model), then come back.".into());
    }
    Ok(())
}

/// For a full Intel image (descriptor at the start): is the ME region present but all blank?
/// None if there's no descriptor or no ME region.
#[must_use]
pub fn me_region_empty(data: &[u8]) -> Option<bool> {
    let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if word(0x10)? != 0x0FF0_A55A {
        return None;
    }
    let flmap0 = word(0x14)?;
    let frba = (((flmap0 >> 16) & 0xFF) << 4) as usize;
    let reg = word(frba + 4 * 2)?;
    let base = ((reg & 0x7FFF) as usize) << 12;
    let limit = ((((reg >> 16) & 0x7FFF) as usize) << 12) | 0xFFF;
    if limit < base || limit >= data.len() {
        return None;
    }
    Some(data[base..=limit].iter().all(|b| *b == 0xFF))
}

/// Splits a full image for a two-chip computer: the first `first` bytes go on the bigger chip,
/// the rest on the smaller one (the usual layout of the X230, T430, T440p and OptiPlex).
pub fn split_image(data: &[u8], chips: &[u64]) -> Result<Vec<Vec<u8>>, String> {
    let total: u64 = chips.iter().sum();
    if data.len() as u64 != total {
        return Err(format!("A full image for this computer is {}; this file is {}.", size_text(total), size_text(data.len() as u64)));
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    for c in chips {
        let n = usize::try_from(*c).map_err(|_| "too big")?;
        out.push(data[at..at + n].to_vec());
        at += n;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_the_wrong_kind_for_the_chip_is_refused() {
        let mut full = vec![0xffu8; 4096];
        full[0x10..0x14].copy_from_slice(&[0x5a, 0xa5, 0xf0, 0x0f]);
        let part = vec![0xffu8; 4096];
        assert!(same_layout(&full, &full).is_ok() && same_layout(&part, &part).is_ok());
        assert!(same_layout(&full, &part).is_err());
        assert!(same_layout(&part, &full).is_err());
    }

    #[test]
    fn only_a_backup_of_exactly_whats_on_the_chip_counts() {
        let dir = std::env::temp_dir().join(format!("mf-bk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let data = vec![7u8; 1024];
        let b = save_backup(&dir, "x230", "W25Q64", "1", &data).unwrap();
        assert_eq!(backup_with(&dir, 1024, &sha256_hex(&data)), Some(b.file));
        assert_eq!(backup_with(&dir, 1024, &sha256_hex(&[8u8; 1024])), None, "same size from another chip doesn't count");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn markings_give_size_and_voltage() {
        let c = chip_from_marking("W25Q64FV").unwrap();
        assert_eq!((c.bytes, c.low_voltage), (8 * MB, false));
        assert_eq!(chip_from_marking("winbond 25Q32BVSIG").unwrap().bytes, 4 * MB);
        assert_eq!(chip_from_marking("MX25L6406E").unwrap().bytes, 8 * MB);
        assert_eq!(chip_from_marking("MX25L3206E").unwrap().bytes, 4 * MB);
        assert_eq!(chip_from_marking("MX25L12835F").unwrap().bytes, 16 * MB);
        assert_eq!(chip_from_marking("EN25QH128").unwrap().bytes, 16 * MB);
        assert_eq!(chip_from_marking("MX25L8005").unwrap().bytes, MB);
        assert!(chip_from_marking("W25Q64FW").unwrap().low_voltage, "W = 1.8 V");
        assert!(chip_from_marking("W25Q128JW").unwrap().low_voltage);
        assert!(chip_from_marking("MX25U6435F").unwrap().low_voltage);
        assert!(chip_from_marking("GD25LQ64").unwrap().low_voltage);
        assert!(chip_from_marking("hello").is_none());
        assert!(chip_from_marking("W25Q").is_none());
    }

    #[test]
    fn five_volt_programmers_are_stopped() {
        assert!(judge_volts(&[3.3, 3.3, 0.0, 0.1]).is_ok());
        let e = judge_volts(&[3.3, 4.9, 4.9, 0.0]).unwrap_err();
        assert!(e.contains("hole 1") && e.contains("hole 5") && e.contains("5 V"));
        assert!(judge_volts(&[0.2, 0.0, 0.0, 0.0]).unwrap_err().contains("isn't giving power"));
        assert!(judge_volts(&[5.0, 3.3, 3.3, 3.3]).is_err(), "5 V power is refused too");
        assert!(judge_volts(&[3.3, 3.3]).is_err());
        assert!(judge_volts(&[3.3, f32::NAN, 0.0, 0.0]).is_err());
    }

    #[test]
    fn the_check_is_remembered_per_programmer() {
        let d = std::env::temp_dir().join(format!("fb-bios-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        assert!(!was_checked(&d, "1a86:5512:1-2"));
        remember_checked(&d, "1a86:5512:1-2", &[3.3, 3.3, 0.0, 0.0]).unwrap();
        assert!(was_checked(&d, "1a86:5512:1-2"));
        assert!(!was_checked(&d, "1a86:5512:1-3"), "another port is another programmer");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn probe_output_is_understood() {
        let one = "flashprog v1.2 on Linux\nFound Winbond flash chip \"W25Q64BV/W25Q64CV/W25Q64FV\" (8192 kB, SPI) on ch341a_spi.\nNo operations were specified.\n";
        assert_eq!(parse_probe(one), Probe::Found { name: "W25Q64BV/W25Q64CV/W25Q64FV".into(), bytes: 8 * MB });
        let many = "Found Macronix flash chip \"MX25L6405\" (8192 kB, SPI) on ch341a_spi.\nFound Macronix flash chip \"MX25L6405D\" (8192 kB, SPI) on ch341a_spi.\nMultiple flash chip definitions match the detected chip(s): \"MX25L6405\", \"MX25L6405D\"\nPlease specify which chip definition to use with the -c <chipname> option.\n";
        let p = parse_probe(many);
        assert_eq!(p.chip(), Some(("MX25L6405".into(), 8 * MB)));
        assert_eq!(parse_probe("No EEPROM/flash device found.\n"), Probe::NotFound);
        assert_eq!(parse_probe("Found Generic flash chip \"unknown SPI chip (RDID)\" (0 kB, SPI) on ch341a_spi.\n"), Probe::NotFound, "garbage ID = bad contact");
        assert!(matches!(parse_probe("Could not find USB device (1a86:5512).\n"), Probe::NoProgrammer(_)));
        assert!(matches!(parse_probe("libusb: error [_get_usbfs_fd] libusb couldn't open USB device: Access denied\n"), Probe::NoProgrammer(w) if w.contains("udev")));
    }

    #[test]
    fn only_the_clip_programmer_is_used() {
        for a in [probe_args().unwrap(), read_args("W25Q64", Path::new("/tmp/x.bin")).unwrap(), write_args("W25Q64", Path::new("/tmp/x.bin")).unwrap()] {
            assert_eq!(&a[..2], &["-p".to_string(), "ch341a_spi".to_string()]);
            assert!(!a.iter().any(|x| x.contains("internal")));
        }
        assert!(write_verified("Erasing and writing flash chip... Erase/write done.\nVerifying flash... VERIFIED.\n"));
        assert!(!write_verified("Verifying flash... FAILED at 0x00001000!\n"));
    }

    #[test]
    fn reads_must_match_and_not_be_blank() {
        assert!(check_read(&vec![0xFF; 4096], 4096).unwrap_err().contains("blank"));
        assert!(check_read(&[1, 2, 3], 4096).is_err());
        let mut d = vec![0xFF; 4096];
        d[7] = 1;
        assert!(check_read(&d, 4096).is_ok());
        assert!(reads_agree(&["a".into(), "a".into(), "a".into()]).is_ok());
        assert!(reads_agree(&["a".into(), "b".into(), "a".into()]).is_err());
    }

    #[test]
    fn backups_are_kept_safe() {
        let d = std::env::temp_dir().join(format!("fb-bk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let data = vec![7u8; 4096];
        let b = save_backup(&d, "x230", "W25Q64BV/W25Q64CV", "2026-12-23-1200", &data).unwrap();
        assert!(b.file.file_name().unwrap().to_string_lossy().contains("W25Q64BV_W25Q64CV"));
        assert!(save_backup(&d, "x230", "W25Q64BV/W25Q64CV", "2026-12-23-1200", &data).is_err(), "never overwrites");
        assert_eq!(backups_for(&d, 4096), vec![b.file.clone()]);
        assert!(backups_for(&d, 8192).is_empty());
        fs::write(&b.file, vec![8u8; 4096]).unwrap();
        assert!(backups_for(&d, 4096).is_empty(), "a changed backup no longer counts");
        fs::remove_dir_all(&d).unwrap();
    }

    fn ifd_image(me_blank: bool) -> Vec<u8> {
        let mut d = vec![0x11u8; 0x10000];
        d[0x10..0x14].copy_from_slice(&0x0FF0_A55Au32.to_le_bytes());
        // FLMAP0: FRBA = 0x04 -> region table at 0x40.
        d[0x14..0x18].copy_from_slice(&(0x04u32 << 16).to_le_bytes());
        // Region 2 (ME): 0x3000..=0x5FFF.
        let reg: u32 = (0x5 << 16) | 0x3;
        d[0x48..0x4C].copy_from_slice(&reg.to_le_bytes());
        if me_blank {
            d[0x3000..0x6000].fill(0xFF);
        }
        d
    }

    #[test]
    fn images_without_the_intel_me_are_refused() {
        assert_eq!(me_region_empty(&ifd_image(true)), Some(true));
        assert_eq!(me_region_empty(&ifd_image(false)), Some(false));
        assert_eq!(me_region_empty(&[0u8; 100]), None);
        assert!(check_image(&ifd_image(true), 0x10000).unwrap_err().contains("inject"));
        assert!(check_image(&ifd_image(false), 0x10000).is_ok());
        assert!(check_image(&ifd_image(false), 0x20000).unwrap_err().contains("chip is"));
        assert!(check_image(&vec![0xFF; 0x10000], 0x10000).is_err());
    }

    #[test]
    fn full_images_are_split_for_two_chips() {
        let data: Vec<u8> = (0..12u8).collect();
        let parts = split_image(&data, &[8, 4]).unwrap();
        assert_eq!(parts, vec![(0..8u8).collect::<Vec<_>>(), (8..12u8).collect::<Vec<_>>()]);
        assert!(split_image(&data, &[8, 8]).is_err());
    }

    #[test]
    fn every_computer_has_a_guide() {
        for c in COMPUTERS {
            assert!(!c.open_up.is_empty() && !c.name.is_empty());
        }
        assert!(computer("x230").unwrap().chips.len() == 2);
    }
}
