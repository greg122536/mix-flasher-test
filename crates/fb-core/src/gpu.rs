//! Graphics card BIOS: find the cards, check BIOS files against them, and build the commands
//! for the card makers' own tools (nvflash for NVIDIA, amdvbflash for AMD). Nothing here
//! writes anything; the page runs the commands only after the backup and the typed FLASH.
//!
//! Why it's careful: a wrong BIOS turns the screen black for good unless there's another way
//! to get a picture (onboard graphics, a second card, or the CH341A and a clip). From GTX 10 /
//! Radeon RX 5000 on, cards only accept BIOS files signed by their maker, so only official
//! files are offered, and the tools' own "override" switches are refused.

use std::path::Path;

pub const NVIDIA: u16 = 0x10de;
pub const AMD: u16 = 0x1002;

/// A graphics card on this computer's PCI bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// PCI address, like 0000:01:00.0.
    pub slot: String,
    pub vendor: u16,
    pub device: u16,
    /// The card maker (ASUS, MSI, …) and their board number.
    pub sub_vendor: u16,
    pub sub_device: u16,
    /// True if the computer started its picture on this card.
    pub boots_screen: bool,
}

impl Card {
    #[must_use]
    pub fn brand(&self) -> &'static str {
        match self.vendor {
            NVIDIA => "NVIDIA",
            AMD => "AMD",
            _ => "Other",
        }
    }
    /// nvidia-smi's form of the address (8 hex digits of domain).
    #[must_use]
    pub fn smi_id(&self) -> String {
        format!("0000{}", self.slot.to_ascii_uppercase())
    }
}

fn hex16(s: &str) -> Option<u16> {
    u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok()
}

/// True for a well-formed PCI address (domain:bus:device.function).
#[must_use]
pub fn slot_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 12 && b[4] == b':' && b[7] == b':' && b[10] == b'.' && s.chars().enumerate().all(|(i, c)| matches!(i, 4 | 7 | 10) || c.is_ascii_hexdigit())
}

/// The NVIDIA and AMD graphics cards under `sys` (normally /sys/bus/pci/devices).
#[must_use]
pub fn cards_in(sys: &Path) -> Vec<Card> {
    let mut v: Vec<Card> = std::fs::read_dir(sys)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let slot = e.file_name().to_string_lossy().into_owned();
            let p = e.path();
            let read = |f: &str| std::fs::read_to_string(p.join(f)).ok();
            let class = read("class")?;
            // 0x0300xx VGA, 0x0302xx 3D controller (cards with no outputs, like many Quadros).
            let c = u32::from_str_radix(class.trim().trim_start_matches("0x"), 16).ok()?;
            if c >> 8 != 0x0300 && c >> 8 != 0x0302 {
                return None;
            }
            let vendor = hex16(&read("vendor")?)?;
            if vendor != NVIDIA && vendor != AMD || !slot_ok(&slot) {
                return None;
            }
            Some(Card {
                slot,
                vendor,
                device: hex16(&read("device")?)?,
                sub_vendor: read("subsystem_vendor").and_then(|s| hex16(&s)).unwrap_or(0),
                sub_device: read("subsystem_device").and_then(|s| hex16(&s)).unwrap_or(0),
                boots_screen: read("boot_vga").is_some_and(|s| s.trim() == "1"),
            })
        })
        .collect();
    v.sort_by(|a, b| a.slot.cmp(&b.slot));
    v
}

/// What a BIOS file says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomInfo {
    /// Where the first image starts (NVIDIA files from newer cards have a header before it).
    pub start: usize,
    pub vendor: u16,
    pub device: u16,
    /// Number of images chained in the file (legacy, UEFI, …).
    pub images: usize,
}

/// Reads a graphics BIOS file: the PCI option-ROM signature, its PCIR block, the chain of
/// images, and the checksum of the first (legacy) image. Err says what's wrong.
pub fn rom_info(data: &[u8]) -> Result<RomInfo, String> {
    let u16le = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let pcir_at = |o: usize| -> Option<usize> {
        if data.get(o..o + 2) != Some(&[0x55, 0xAA]) {
            return None;
        }
        let p = o + usize::from(u16le(o + 0x18)?);
        (data.get(p..p + 4) == Some(b"PCIR")).then_some(p)
    };
    // The first image starts on a 512-byte boundary in the first 64 KiB.
    let start = (0..data.len().min(0x10000)).step_by(512).find(|&o| pcir_at(o).is_some()).ok_or("This isn't a graphics card BIOS (no option-ROM signature).")?;
    let p = pcir_at(start).ok_or("bad header")?;
    let vendor = u16le(p + 4).ok_or("cut short")?;
    let device = u16le(p + 6).ok_or("cut short")?;
    if vendor != NVIDIA && vendor != AMD {
        return Err(format!("This BIOS is for a {vendor:04x} card, not NVIDIA or AMD."));
    }
    // Walk the image chain; each image gives its length in 512-byte units.
    let (mut o, mut images) = (start, 0);
    loop {
        let p = pcir_at(o).ok_or("The BIOS file's images don't chain together: it's damaged or cut short.")?;
        let len = usize::from(u16le(p + 0x10).ok_or("cut short")?) * 512;
        let code_type = *data.get(p + 0x14).ok_or("cut short")?;
        let last = data.get(p + 0x15).ok_or("cut short")? & 0x80 != 0;
        if len == 0 || o + len > data.len() {
            return Err("The BIOS file is cut short.".into());
        }
        // A legacy (x86) image's bytes add up to zero: a quick check the read or download is whole.
        if images == 0 && code_type == 0 && data[o..o + len].iter().fold(0u8, |s, &b| s.wrapping_add(b)) != 0 {
            return Err("The BIOS file's checksum is wrong: it's damaged.".into());
        }
        images += 1;
        if last || images >= 8 {
            break;
        }
        o += len;
        if pcir_at(o).is_none() {
            break; // NVIDIA puts other data after the last real image
        }
    }
    Ok(RomInfo { start, vendor, device, images })
}

/// Checks three backup reads: all identical, a real BIOS, and for this card.
pub fn check_reads(card: &Card, reads: &[Vec<u8>]) -> Result<RomInfo, String> {
    let first = reads.first().ok_or("No reads.")?;
    if reads.len() < 3 || reads.iter().any(|r| r != first) {
        return Err("The three reads of the card's BIOS weren't identical, so the backup can't be trusted. Nothing was saved.".into());
    }
    let info = rom_info(first)?;
    if (info.vendor, info.device) != (card.vendor, card.device) {
        return Err(format!("The read BIOS says it's for {:04x}:{:04x}, but the card is {:04x}:{:04x}.", info.vendor, info.device, card.vendor, card.device));
    }
    Ok(info)
}

/// Checks a new BIOS file against the card and its backup before it can be written.
pub fn check_new(card: &Card, backup: &[u8], new: &[u8]) -> Result<RomInfo, String> {
    let info = rom_info(new)?;
    if (info.vendor, info.device) != (card.vendor, card.device) {
        return Err(format!(
            "This BIOS is for a different graphics chip ({:04x}:{:04x}); your card is {:04x}:{:04x}. It would stop the card working.",
            info.vendor, info.device, card.vendor, card.device
        ));
    }
    if new.len() > backup.len() {
        return Err(format!("This BIOS ({} KiB) is bigger than your card's BIOS chip ({} KiB).", new.len() / 1024, backup.len() / 1024));
    }
    if new == backup {
        return Err("This is the BIOS your card already has.".into());
    }
    Ok(info)
}

/// Finds a card's index in `nvflash --list` output, by its PCI address
/// (lines like `<0> NVIDIA GeForce GTX 1070 (10DE,1B81,1462,3302) H:--:NRM S:00,B:01,D:00,F:00`).
#[must_use]
pub fn nvflash_index(list: &str, slot: &str) -> Option<u32> {
    list.lines().find_map(|l| {
        let l = l.trim();
        let idx: u32 = l.strip_prefix('<')?.split('>').next()?.parse().ok()?;
        let at = l.find("S:")?;
        let mut f = l[at..].split(',').map(|p| p.split(':').nth(1).unwrap_or("").trim());
        let (s, b, d, func) = (f.next()?, f.next()?, f.next()?, f.next()?.split_whitespace().next()?);
        let here = format!("{:04x}:{:02x}:{:02x}.{:x}", u32::from_str_radix(s, 16).ok()?, u32::from_str_radix(b, 16).ok()?, u32::from_str_radix(d, 16).ok()?, u32::from_str_radix(func, 16).ok()?);
        (here == slot).then_some(idx)
    })
}

/// Finds a card's adapter number in `amdvbflash -i` output, by bus/device/function
/// (rows like `  0    0000  03  00  00  73BF  Navi21 …`).
#[must_use]
pub fn amdvbflash_index(list: &str, slot: &str) -> Option<u32> {
    list.lines().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 6 {
            return None;
        }
        let idx: u32 = w[0].parse().ok()?;
        let n = |s: &str| u32::from_str_radix(s, 16).ok();
        let here = format!("{:04x}:{:02x}:{:02x}.{:x}", n(w[1])?, n(w[2])?, n(w[3])?, n(w[4])?);
        (here == slot).then_some(idx)
    })
}

/// The program and arguments that list the cards for the maker's tool.
#[must_use]
pub fn list_command(card: &Card) -> Vec<String> {
    match card.vendor {
        NVIDIA => vec!["pkexec".into(), "nvflash".into(), "--list".into()],
        _ => vec!["pkexec".into(), "amdvbflash".into(), "-i".into()],
    }
}

/// Saves the card's BIOS three times, into `base`.1, .2 and .3, owned by `uid` and private.
#[must_use]
pub fn backup_command(card: &Card, index: u32, base: &Path, uid: u32) -> Vec<String> {
    let save = match card.vendor {
        NVIDIA => r#"nvflash --index="$1" --save "$t/rom.$i""#,
        _ => r#"amdvbflash -s "$1" "$t/rom.$i""#,
    };
    // Root never writes or changes owners inside the user's folder: a link planted there would
    // send that to any file on the system. The tool saves into a folder only root can reach, and
    // the copy out is made with the user's own rights.
    let script = format!(
        r#"set -e; umask 077; t=$(mktemp -d); trap 'rm -rf "$t"' EXIT; for i in 1 2 3; do {save}; setpriv --reuid="$3" --regid="$(id -g "$3")" --clear-groups sh -c 'umask 077; rm -f "$1"; set -C; cat > "$1"' sh "$2.$i" < "$t/rom.$i"; done"#
    );
    vec!["pkexec".into(), "bash".into(), "-c".into(), script, "mix-flasher-gpu".into(), index.to_string(), base.display().to_string(), uid.to_string()]
}

/// The command for a terminal that writes `file` to the card. The maker's tool asks its own
/// question before writing; it's run in a terminal so the person sees and answers it.
pub fn write_script(card: &Card, index: u32, file: &Path) -> Result<String, String> {
    let f = file.display().to_string();
    if f.contains(['\'', '\n', '"', '$', '`', '\\']) {
        return Err("The file name has characters that aren't safe in a command.".into());
    }
    let (prog, args): (&str, Vec<String>) = match card.vendor {
        NVIDIA => ("nvflash", vec![format!("--index={index}"), f.clone()]),
        _ => ("amdvbflash", vec!["-p".into(), index.to_string(), f.clone()]),
    };
    if let Some(why) = crate::chipguard::refuse(prog, &args) {
        return Err(why);
    }
    Ok(format!(
        "echo 'Writing the BIOS. Answer the question below, then DO NOT turn the computer off until it says it is done.'; sudo {prog} {} ; echo; echo 'Restart the computer for the new BIOS to take effect.'; read -r -p 'Press Enter to close.' _",
        args.iter().map(|a| format!("'{a}'")).collect::<Vec<_>>().join(" ")
    ))
}

/// Power limits read from nvidia-smi: (now, min, max, default) in watts, and the highest clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Power {
    pub now: f64,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub max_clock: u32,
}

/// The query whose answer [`parse_power`] reads.
#[must_use]
pub fn power_query(card: &Card) -> Vec<String> {
    vec!["nvidia-smi".into(), "-i".into(), card.smi_id(), "--query-gpu=power.limit,power.min_limit,power.max_limit,power.default_limit,clocks.max.graphics".into(), "--format=csv,noheader,nounits".into()]
}

#[must_use]
pub fn parse_power(out: &str) -> Option<Power> {
    let w: Vec<&str> = out.lines().next()?.split(',').map(str::trim).collect();
    let f = |i: usize| w.get(i)?.parse::<f64>().ok();
    let p = Power { now: f(0)?, min: f(1)?, max: f(2)?, default: f(3)?, max_clock: w.get(4)?.parse().ok()? };
    (p.min > 0.0 && p.min <= p.max).then_some(p)
}

/// The commands that set the power limit and lock the clocks, inside the card's own allowed
/// range (nvidia-smi refuses outside it too). Nothing is flashed: a restart undoes it.
pub fn power_commands(card: &Card, p: &Power, watts: f64, max_clock: Option<u32>) -> Result<Vec<Vec<String>>, String> {
    if !(p.min..=p.max).contains(&watts) {
        return Err(format!("Choose between {:.0} and {:.0} watts.", p.min, p.max));
    }
    let mut v = vec![vec!["pkexec".into(), "nvidia-smi".into(), "-i".into(), card.smi_id(), "-pl".into(), format!("{watts:.0}")]];
    match max_clock {
        Some(c) if c >= 300 && c <= p.max_clock => v.push(vec!["pkexec".into(), "nvidia-smi".into(), "-i".into(), card.smi_id(), "-lgc".into(), format!("0,{c}")]),
        Some(_) => return Err(format!("Choose a top clock between 300 and {} MHz.", p.max_clock)),
        None => v.push(vec!["pkexec".into(), "nvidia-smi".into(), "-i".into(), card.smi_id(), "-rgc".into()]),
    }
    Ok(v)
}

/// An AMD card's power cap file and its allowed range (in microwatts), from its hwmon folder.
#[must_use]
pub fn amd_power(device: &Path) -> Option<(std::path::PathBuf, u64, u64, u64)> {
    let hw = std::fs::read_dir(device.join("hwmon")).ok()?.flatten().map(|e| e.path()).find(|p| p.join("power1_cap").exists())?;
    let read = |f: &str| std::fs::read_to_string(hw.join(f)).ok()?.trim().parse::<u64>().ok();
    let (now, min, max) = (read("power1_cap")?, read("power1_cap_min")?, read("power1_cap_max")?);
    (min <= max && max > 0).then_some((hw.join("power1_cap"), now, min, max))
}

/// The command that sets an AMD power cap (watts) within the card's range.
pub fn amd_power_command(cap_file: &Path, min: u64, max: u64, watts: u64) -> Result<Vec<String>, String> {
    let uw = watts * 1_000_000;
    if !(min..=max).contains(&uw) {
        return Err(format!("Choose between {} and {} watts.", min / 1_000_000, max / 1_000_000));
    }
    let f = cap_file.display().to_string();
    let ok = f.starts_with("/sys/") && f.ends_with("/power1_cap") && f.contains("/hwmon/hwmon") && !f.contains("..");
    if !ok {
        return Err("That isn't a graphics card's power setting.".into());
    }
    Ok(vec!["pkexec".into(), "bash".into(), "-c".into(), r#"echo "$1" > "$2""#.into(), "mix-flasher-gpu".into(), uw.to_string(), f])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal NVIDIA-style ROM: one legacy image with a correct checksum, then a UEFI image.
    pub(crate) fn rom(vendor: u16, device: u16, pad_to: usize) -> Vec<u8> {
        let mut d = vec![0u8; 1024];
        let mut img = |o: usize, code: u8, last: bool| {
            d[o] = 0x55;
            d[o + 1] = 0xAA;
            d[o + 0x18..o + 0x1A].copy_from_slice(&0x40u16.to_le_bytes());
            let p = o + 0x40;
            d[p..p + 4].copy_from_slice(b"PCIR");
            d[p + 4..p + 6].copy_from_slice(&vendor.to_le_bytes());
            d[p + 6..p + 8].copy_from_slice(&device.to_le_bytes());
            d[p + 0x10..p + 0x12].copy_from_slice(&1u16.to_le_bytes());
            d[p + 0x14] = code;
            d[p + 0x15] = if last { 0x80 } else { 0 };
        };
        img(0, 0, false);
        img(512, 3, true);
        let sum = d[..512].iter().fold(0u8, |s, &b| s.wrapping_add(b));
        d[0x1FF] = 0u8.wrapping_sub(sum);
        d.resize(pad_to.max(1024), 0xFF);
        d
    }

    fn card() -> Card {
        Card { slot: "0000:01:00.0".into(), vendor: NVIDIA, device: 0x1b81, sub_vendor: 0x1462, sub_device: 0x3302, boots_screen: true }
    }

    #[test]
    fn roms_are_read_and_damaged_ones_refused() {
        let r = rom(NVIDIA, 0x1b81, 4096);
        assert_eq!(rom_info(&r).unwrap(), RomInfo { start: 0, vendor: NVIDIA, device: 0x1b81, images: 2 });
        let mut header = vec![0u8; 1024];
        header.extend_from_slice(&r);
        assert_eq!(rom_info(&header).unwrap().start, 1024, "newer NVIDIA files have a header first");
        let mut bad = r.clone();
        bad[100] ^= 1;
        assert!(rom_info(&bad).unwrap_err().contains("checksum"));
        assert!(rom_info(&r[..700]).is_err(), "cut short");
        assert!(rom_info(&[0u8; 4096]).is_err());
        assert!(rom_info(&rom(0x8086, 1, 2048)).is_err(), "not a graphics card maker");
    }

    #[test]
    fn backups_need_three_identical_reads_for_this_card() {
        let r = rom(NVIDIA, 0x1b81, 4096);
        assert!(check_reads(&card(), &[r.clone(), r.clone(), r.clone()]).is_ok());
        let mut other = r.clone();
        other[3000] = 0;
        assert!(check_reads(&card(), &[r.clone(), other, r.clone()]).is_err());
        assert!(check_reads(&card(), &[r.clone(), r.clone()]).is_err());
        let wrong = rom(NVIDIA, 0x1c03, 4096);
        assert!(check_reads(&card(), &[wrong.clone(), wrong.clone(), wrong]).is_err());
    }

    #[test]
    fn new_files_must_match_the_chip_and_fit() {
        let backup = rom(NVIDIA, 0x1b81, 4096);
        let mut newer = rom(NVIDIA, 0x1b81, 4096);
        newer[2000] = 1;
        assert!(check_new(&card(), &backup, &newer).is_ok());
        assert!(check_new(&card(), &backup, &backup).is_err(), "same as now");
        assert!(check_new(&card(), &backup, &rom(NVIDIA, 0x1c82, 4096)).is_err(), "other chip");
        assert!(check_new(&card(), &backup, &rom(NVIDIA, 0x1b81, 8192)).is_err(), "too big");
    }

    #[test]
    fn tool_lists_are_matched_to_the_card() {
        let nv = "NVIDIA display adapters present in system:\n<0> NVIDIA GeForce GTX 1070 (10DE,1B81,1462,3302) H:--:NRM S:00,B:01,D:00,F:00\n<1> Quadro K5200 (10DE,103C,10DE,1028) H:--:NRM S:00,B:02,D:00,F:00\n";
        assert_eq!(nvflash_index(nv, "0000:02:00.0"), Some(1));
        assert_eq!(nvflash_index(nv, "0000:03:00.0"), None);
        let amd = "adapter seg  bn dn fn dID  asic\n======================\n  0    0000  03  00  00  73BF  Navi21\n";
        assert_eq!(amdvbflash_index(amd, "0000:03:00.0"), Some(0));
        assert_eq!(amdvbflash_index(amd, "0000:01:00.0"), None);
    }

    #[test]
    fn commands_are_built_safely() {
        let c = card();
        let b = backup_command(&c, 0, Path::new("/home/x/.local/share/mix-flasher/gpu/b"), 1000);
        assert_eq!(&b[..3], &["pkexec", "bash", "-c"]);
        assert!(b[3].contains("--save") && b[3].contains("umask 077"));
        let s = write_script(&c, 1, Path::new("/home/x/new.rom")).unwrap();
        assert!(s.contains("sudo nvflash '--index=1' '/home/x/new.rom'"));
        assert!(write_script(&c, 1, Path::new("/home/x/a'b.rom")).is_err());
        let p = parse_power("151.00, 75.00, 170.00, 151.00, 1911\n").unwrap();
        assert_eq!(p.max, 170.0);
        assert!(power_commands(&c, &p, 120.0, Some(1700)).is_ok());
        assert!(power_commands(&c, &p, 500.0, None).is_err());
        assert!(power_commands(&c, &p, 120.0, Some(5000)).is_err());
        assert!(parse_power("[N/A], [N/A]").is_none());
        let f = Path::new("/sys/class/drm/card1/device/hwmon/hwmon4/power1_cap");
        assert!(amd_power_command(f, 100_000_000, 300_000_000, 200).is_ok());
        assert!(amd_power_command(f, 100_000_000, 300_000_000, 400).is_err());
        assert!(amd_power_command(Path::new("/etc/passwd"), 0, u64::MAX, 1).is_err());
    }

    #[test]
    fn cards_are_found_in_sysfs() {
        let d = std::env::temp_dir().join(format!("fb-gpu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let dev = |slot: &str, class: &str, vendor: &str, boot: &str| {
            let p = d.join(slot);
            std::fs::create_dir_all(&p).unwrap();
            for (f, v) in [("class", class), ("vendor", vendor), ("device", "0x1b81"), ("subsystem_vendor", "0x1462"), ("subsystem_device", "0x3302"), ("boot_vga", boot)] {
                std::fs::write(p.join(f), format!("{v}\n")).unwrap();
            }
        };
        dev("0000:01:00.0", "0x030000", "0x10de", "1");
        dev("0000:00:02.0", "0x030000", "0x8086", "0"); // onboard Intel: not offered
        dev("0000:00:1f.3", "0x040300", "0x10de", "0"); // the card's sound part
        let cards = cards_in(&d);
        assert_eq!(cards.len(), 1);
        assert!(cards[0].boots_screen && cards[0].brand() == "NVIDIA");
        assert_eq!(cards[0].smi_id(), "00000000:01:00.0");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_header_at_the_very_end_of_a_file_is_refused_not_a_crash() {
        // The PCIR block's length field fits, its last bytes don't.
        let mut d = vec![0u8; 512];
        d[0] = 0x55;
        d[1] = 0xAA;
        d[0x18..0x1A].copy_from_slice(&(512u16 - 0x12).to_le_bytes());
        let p = 512 - 0x12;
        d[p..p + 4].copy_from_slice(b"PCIR");
        d[p + 4..p + 6].copy_from_slice(&NVIDIA.to_le_bytes());
        d[p + 0x10..p + 0x12].copy_from_slice(&1u16.to_le_bytes());
        assert!(rom_info(&d).is_err());
    }

    /// Runs the real backup script as root with a stand-in nvflash, after planting a link where
    /// the first read goes: the file it points at must not change hands or contents.
    #[test]
    fn a_planted_link_cant_turn_the_backup_into_root_access() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let tmp = std::env::temp_dir().join(format!("mf-gpu-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("bin")).unwrap();
        if std::fs::metadata(&tmp).unwrap().uid() != 0 {
            let _ = std::fs::remove_dir_all(&tmp);
            return; // needs root, as pkexec gives
        }
        let user = 65534;
        let fake = tmp.join("bin/nvflash");
        std::fs::write(&fake, "#!/bin/sh\necho ROM > \"$3\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let victim = tmp.join("shadow");
        std::fs::write(&victim, "secret").unwrap();
        std::fs::set_permissions(&victim, std::fs::Permissions::from_mode(0o600)).unwrap();
        let mine = tmp.join("backups");
        std::fs::create_dir(&mine).unwrap();
        std::os::unix::fs::chown(&mine, Some(user), Some(user)).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
        let base = mine.join(".reading-1");
        std::os::unix::fs::symlink(&victim, mine.join(".reading-1.1")).unwrap();

        let cmd = backup_command(&card(), 0, &base, user);
        let path = format!("{}:{}", tmp.join("bin").display(), std::env::var("PATH").unwrap());
        let _ = std::process::Command::new(&cmd[1]).args(&cmd[2..]).env("PATH", path).output().unwrap();

        let m = std::fs::metadata(&victim).unwrap();
        assert_eq!(m.uid(), 0, "root's file was handed to the user");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "secret", "root's file was overwritten");
        let second = std::fs::metadata(mine.join(".reading-1.2")).unwrap();
        assert_eq!((second.uid(), second.mode() & 0o777), (user, 0o600), "the reads are the user's, and private");
        assert_eq!(std::fs::read_to_string(mine.join(".reading-1.2")).unwrap(), "ROM\n");
        let _ = std::fs::remove_dir_all(&tmp);
    }

}
