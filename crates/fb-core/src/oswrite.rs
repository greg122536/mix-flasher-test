//! Writing a system image to a USB stick or SD card, then reading it back to check it.
//!
//! Only drives that [`crate::disks`] offers can be chosen (never one built into this
//! computer), the choice is checked again just before writing (same name, size and model, still
//! allowed), and the privileged part is a short fixed script that refuses anything but a whole
//! USB/SD disk name. The system asks for the password with its own window (pkexec).

use crate::disks::Disk;
use std::path::Path;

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
}
