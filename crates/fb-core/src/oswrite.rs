//! Writing a system image to a USB stick or SD card, then reading it back to check it.
//!
//! Only drives that [`crate::disks`] offers can be chosen (never one built into this
//! computer), the choice is checked again just before writing (same name, size and model, still
//! allowed), and the privileged part is a short fixed script that refuses anything but a whole
//! USB/SD disk name. The system asks for the password with its own window (pkexec).

use crate::disks::Disk;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

/// The smallest file accepted as a system image from the person's own computer.
pub const MIN_OWN_BYTES: u64 = 1024 * 1024;

/// What a file the person picked turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnImage {
    pub bytes: u64,
    /// The ISO 9660 disc signature ("CD001") is where it should be.
    pub iso: bool,
    /// When the file was last changed, to notice a change between choosing and writing.
    pub modified: Option<SystemTime>,
}

/// Checks a file the person picked: an ordinary file (not a link, folder or device), not empty,
/// at least 1 MiB, and either an ISO 9660 image or a `.img` file. Reads only a few bytes of it.
pub fn check_own_file(path: &Path) -> Result<OwnImage, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| "That file can't be read. Choose it again.".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("That is a link to another file. Choose the file itself.".into());
    }
    if !meta.is_file() {
        return Err("That isn't an ordinary file (it may be a folder or a device). Choose a system image file.".into());
    }
    let bytes = meta.len();
    if bytes == 0 {
        return Err("That file is empty.".into());
    }
    if bytes < MIN_OWN_BYTES {
        return Err("That file is smaller than 1 MB, so it can't be a system image.".into());
    }
    let iso = has_iso_signature(path, bytes)?;
    let img = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("img"));
    if !iso && !img {
        return Err("This doesn't look like a system image. Choose an ISO (.iso) disc image or a raw (.img) image.".into());
    }
    Ok(OwnImage { bytes, iso, modified: meta.modified().ok() })
}

/// True if the file has "CD001" at byte 0x8001, where an ISO 9660 disc image keeps it.
fn has_iso_signature(path: &Path, bytes: u64) -> Result<bool, String> {
    if bytes < 0x8006 {
        return Ok(false);
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("Couldn't open the file: {e}"))?;
    f.seek(SeekFrom::Start(0x8001)).map_err(|e| format!("Couldn't read the file: {e}"))?;
    let mut id = [0u8; 5];
    f.read_exact(&mut id).map_err(|e| format!("Couldn't read the file: {e}"))?;
    Ok(&id == b"CD001")
}

/// Refuses an image that is bigger than the drive it is to go on.
pub fn fits(image_bytes: u64, drive_bytes: u64) -> Result<(), String> {
    if drive_bytes < image_bytes {
        return Err(format!("The drive is too small: it holds {}, the file needs {}.", human_size(drive_bytes), human_size(image_bytes)));
    }
    Ok(())
}

/// Sizes for people: "29.7 GB" or "512 MB".
#[must_use]
pub fn human_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", bytes as f64 / 1e6) }
}

/// The SHA-256 of a file, as lowercase hex, reading it in 1 MiB pieces. `done` is told the bytes read so far.
pub fn sha256_with_progress(path: &Path, mut done: impl FnMut(u64)) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
        done(total);
    }
    let mut s = String::with_capacity(64);
    for b in h.finalize() {
        let _ = write!(s, "{b:02x}");
    }
    Ok(s)
}

/// The script run as root. `$1` image, `$2` disk, `$3` image size in bytes.
pub const WRITE_SCRIPT: &str = r#"set -euo pipefail
img="$1"; dev="$2"; size="$3"
case "$dev" in
  /dev/sd[a-z]|/dev/sd[a-z][a-z]|/dev/mmcblk[0-9]|/dev/mmcblk[0-9][0-9]) ;;
  *) echo "REFUSED: $dev is not a USB or SD drive name"; exit 3 ;;
esac
[ -b "$dev" ] || { echo "REFUSED: $dev is gone"; exit 3; }
# Checked again here, as root, from the kernel's own view: a USB drive or an SD card only.
name="${dev#/dev/}"
case "$name" in
  sd*) readlink -f "/sys/block/$name" | grep -q '/usb[0-9]*/' || { echo "REFUSED: $dev is not on USB"; exit 3; } ;;
  mmcblk*) [ "$(cat "/sys/block/$name/device/type" 2>/dev/null)" = SD ] || { echo "REFUSED: $dev is not an SD card"; exit 3; } ;;
esac
# Open the image once and check what was actually opened: an ordinary file owned by the person
# who asked (not a link to a system file). Everything below reads this open file, never the name.
[ -L "$img" ] && { echo "REFUSED: the image is a link"; exit 3; }
exec 3< "$img" || { echo "REFUSED: the image is gone"; exit 3; }
src="/proc/$$/fd/3"
[ -f "$src" ] || { echo "REFUSED: the image is not an ordinary file"; exit 3; }
owner=$(stat -L -c %u "$src")
[ -n "${PKEXEC_UID:-}" ] && [ "$owner" = "$PKEXEC_UID" ] || { echo "REFUSED: the image is not yours"; exit 3; }
for p in "$dev"?* "$dev"p?*; do
  [ -b "$p" ] && umount "$p" 2>/dev/null || true
done
if grep -qE "^$dev" /proc/mounts; then echo "REFUSED: $dev is still in use"; exit 3; fi
dd if="$src" of="$dev" bs=4M conv=fsync oflag=direct status=progress 2>&1 | tr '\r' '\n'
sync
echo "Checking what was written..."
echo "CHECK $(head -c "$size" "$dev" | sha256sum | cut -d' ' -f1)"
"#;

/// The command that writes `image` to `disk`.
#[must_use]
pub fn write_argv(image: &Path, disk: &Disk, size: u64) -> Vec<String> {
    vec!["pkexec".into(), "bash".into(), "-c".into(), WRITE_SCRIPT.into(), "mix-flasher-write".into(), image.display().to_string(), disk.path(), size.to_string()]
}

/// Checks the chosen drive again against a fresh scan, just before writing.
pub fn recheck(chosen: &Disk, now: &[Disk], image_bytes: u64) -> Result<(), String> {
    let d = now.iter().find(|d| d.name == chosen.name).ok_or("The drive was unplugged. Nothing was written.")?;
    if d.bytes != chosen.bytes || d.model != chosen.model {
        return Err("A different drive is plugged in where the chosen one was. Choose it again. Nothing was written.".into());
    }
    if let Some(why) = &d.blocked {
        return Err(format!("Mix Flasher won't write to that drive: {why}"));
    }
    if d.bytes < image_bytes {
        return Err(format!("The drive is too small: it holds {}, the system needs {}.", d.size_text(), crate::bios::size_text(image_bytes)));
    }
    Ok(())
}

/// Bytes written so far, from a `dd status=progress` line.
#[must_use]
pub fn progress(line: &str) -> Option<u64> {
    let (n, rest) = line.trim().split_once(' ')?;
    rest.starts_with("bytes").then(|| n.parse().ok()).flatten()
}

/// The SHA-256 of what was read back.
#[must_use]
pub fn read_back(out: &str) -> Option<String> {
    out.lines().rev().find_map(|l| l.trim().strip_prefix("CHECK ").map(str::trim).filter(|h| h.len() == 64).map(str::to_lowercase))
}

/// The one-time boot menu by computer maker: what to tell the person, and the key the Pi
/// helper can press for them (none where it's a button or a key held on a Mac keyboard).
pub const BOOT_KEYS: &[(&str, &str, Option<&str>)] = &[
    ("Not sure", "Try F12, then Esc, F11, F10, F9, F8", Some("F12")),
    ("Dell", "F12", Some("F12")),
    ("HP", "F9 (or Esc, then F9)", Some("F9")),
    ("Lenovo ThinkPad", "F12 (some: Enter, then F12)", Some("F12")),
    ("Lenovo IdeaPad / Legion", "F12, or the small Novo button", Some("F12")),
    ("Acer", "F12 (turn it on in BIOS first if it doesn't work)", Some("F12")),
    ("ASUS laptop", "Esc", Some("ESC")),
    ("ASUS desktop board", "F8", Some("F8")),
    ("MSI", "F11", Some("F11")),
    ("Gigabyte", "F12", Some("F12")),
    ("ASRock", "F11", Some("F11")),
    ("Intel NUC", "F10", Some("F10")),
    ("Microsoft Surface", "Hold Volume Down while turning it on", None),
    ("Apple Mac (Intel)", "Hold Option (\u{2325}) while turning it on", None),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(name: &str, bytes: u64, blocked: Option<&str>) -> Disk {
        Disk { name: name.into(), model: "SanDisk".into(), bytes, removable: true, usb: true, built_in: false, mounts: vec![], blocked: blocked.map(String::from) }
    }

    #[test]
    fn the_drive_is_checked_again_before_writing() {
        let d = disk("sdb", 32_000_000_000, None);
        assert!(recheck(&d, std::slice::from_ref(&d), 3_000_000_000).is_ok());
        assert!(recheck(&d, &[], 1).unwrap_err().contains("unplugged"));
        assert!(recheck(&d, &[disk("sdb", 16_000_000_000, None)], 1).unwrap_err().contains("different drive"));
        assert!(recheck(&d, &[disk("sdb", 32_000_000_000, Some("It's built in"))], 1).unwrap_err().contains("built in"));
        assert!(recheck(&d, std::slice::from_ref(&d), 64_000_000_000).unwrap_err().contains("too small"));
    }

    #[test]
    fn dd_output_is_read() {
        assert_eq!(progress("1073741824 bytes (1.1 GB, 1.0 GiB) copied, 12 s, 89.5 MB/s"), Some(1_073_741_824));
        assert_eq!(progress("3+0 records in"), None);
        let h = "a".repeat(64);
        assert_eq!(read_back(&format!("x\nCHECK {h}\n")), Some(h));
        assert_eq!(read_back("CHECK short"), None);
    }

    #[test]
    fn the_root_script_only_reads_an_ordinary_image_of_yours() {
        let part = WRITE_SCRIPT.split("# Open the image once").nth(1).unwrap().split("for p in").next().unwrap();
        let d = std::env::temp_dir().join(format!("fb-img-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let img = d.join("u.iso");
        std::fs::write(&img, b"image").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", d.join("link.iso")).unwrap();
        let me = String::from_utf8(std::process::Command::new("id").arg("-u").output().unwrap().stdout).unwrap().trim().to_string();
        let run = |path: &Path, uid: &str| {
            let out = std::process::Command::new("bash").args(["-c", &format!("img=\"$1\"\n{part}\necho PASSED"), "x", &path.display().to_string()]).env("PKEXEC_UID", uid).output().unwrap();
            String::from_utf8_lossy(&out.stdout).contains("PASSED")
        };
        assert!(run(&img, &me), "your own image is fine");
        assert!(!run(&d.join("link.iso"), &me), "a link (here to a system file) is refused");
        assert!(!run(&img, "54321"), "someone else's file is refused");
        assert!(!run(Path::new("/etc/passwd"), "1000"), "a system file is refused for an ordinary user");
        assert!(!run(&d.join("gone.iso"), &me));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_root_script_refuses_anything_but_usb_and_sd_names() {
        // Runs the script's name check (not the writing part) with a stand-in for each name.
        let check = WRITE_SCRIPT.split("[ -b").next().unwrap().replace("set -euo pipefail\n", "");
        for (dev, ok) in [("/dev/sdb", true), ("/dev/mmcblk0", true), ("/dev/sdab", true), ("/dev/nvme0n1", false), ("/dev/sda1", false), ("/dev/sdb; rm -rf /", false), ("/etc/passwd", false), ("/dev/loop0", false)] {
            let out = std::process::Command::new("bash").args(["-c", &format!("{check}\necho PASSED"), "x", "img", dev, "1"]).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).contains("PASSED"), ok, "{dev}");
        }
        let a = write_argv(Path::new("/tmp/a b.iso"), &disk("sdc", 1, None), 5);
        assert_eq!(&a[5..], ["/tmp/a b.iso", "/dev/sdc", "5"]);
    }

    fn own_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("fb-own-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A file of `len` bytes, with "CD001" at 0x8001 when `iso` is set.
    fn image(dir: &Path, name: &str, len: usize, iso: bool) -> std::path::PathBuf {
        let p = dir.join(name);
        let mut data = vec![0u8; len];
        if iso && len >= 0x8006 {
            data[0x8001..0x8006].copy_from_slice(b"CD001");
        }
        std::fs::write(&p, data).unwrap();
        p
    }

    #[test]
    fn own_files_must_be_ordinary_non_empty_and_big_enough() {
        let d = own_dir("plain");
        let empty = image(&d, "empty.iso", 0, false);
        let small = image(&d, "small.iso", 1000, true);
        let folder = d.join("folder.iso");
        std::fs::create_dir_all(&folder).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", d.join("link.iso")).unwrap();
        assert!(check_own_file(&empty).unwrap_err().contains("empty"));
        assert!(check_own_file(&small).unwrap_err().contains("smaller than 1 MB"));
        assert!(check_own_file(&folder).unwrap_err().contains("ordinary file"));
        assert!(check_own_file(&d.join("link.iso")).unwrap_err().contains("link"));
        assert!(check_own_file(Path::new("/dev/null")).unwrap_err().contains("ordinary file"));
        assert!(check_own_file(&d.join("gone.iso")).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn iso_signature_is_recognised_and_other_iso_files_are_refused() {
        let d = own_dir("iso");
        let real = image(&d, "real.iso", 2 * 1024 * 1024, true);
        let fake = image(&d, "fake.iso", 2 * 1024 * 1024, false);
        let raw = image(&d, "raw.img", 2 * 1024 * 1024, false);
        assert!(check_own_file(&real).unwrap().iso);
        assert!(check_own_file(&fake).unwrap_err().contains("doesn't look like a system image"));
        assert!(!check_own_file(&raw).unwrap().iso, ".img files are allowed without the signature");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn image_must_fit_on_the_drive() {
        assert!(fits(3_000_000_000, 32_000_000_000).is_ok());
        assert!(fits(32_000_000_000, 32_000_000_000).is_ok());
        assert!(fits(33_000_000_000, 32_000_000_000).unwrap_err().contains("too small"));
    }

    #[test]
    fn own_file_sizes_read_plainly() {
        assert_eq!(human_size(29_700_000_000), "29.7 GB");
        assert_eq!(human_size(512_000_000), "512 MB");
    }

    #[test]
    fn hash_is_computed_with_progress() {
        let d = own_dir("hash");
        let p = d.join("abc.img");
        std::fs::write(&p, b"abc").unwrap();
        let mut last = 0;
        let h = sha256_with_progress(&p, |n| last = n).unwrap();
        assert_eq!(h, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(last, 3);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
