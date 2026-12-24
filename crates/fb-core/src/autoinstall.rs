//! Hands-off Ubuntu Server: your user, password and SSH set before writing, then the installer
//! runs by itself on the other computer and turns it off when it's done.
//!
//! The official image is left as it is apart from two files: `/autoinstall.yaml` (Ubuntu's own
//! hands-off format) and the boot menu, which gets the `autoinstall` word so it doesn't stop to
//! ask "are you sure?". Because that means it erases the other computer's biggest disk without
//! asking, the page asks for a typed confirmation first.
//!
//! The password is never stored: only its SHA-512 crypt hash (from `openssl passwd -6`, given
//! the password on its input) goes into the image.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub hostname: String,
    pub username: String,
    pub real_name: String,
    /// `$6$...` crypt hash.
    pub password_hash: String,
    /// Public keys allowed to log in over SSH.
    pub ssh_keys: Vec<String>,
    /// Allow SSH logins with the password too (on when no key is given).
    pub ssh_password: bool,
    /// Erase only a disk like this one; the install stops if there isn't exactly one.
    pub disk: Option<DiskMatch>,
}

/// What the person knows about the other computer's disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskMatch {
    /// Part of the model name, lower case; empty if not known.
    pub model: String,
    /// Size in GB (1000^3 bytes), as printed on the drive; matched within 3%.
    pub gb: Option<u64>,
}

impl DiskMatch {
    /// From the two boxes as typed. `None` when both are empty.
    pub fn parse(model: &str, gb: &str) -> Result<Option<DiskMatch>, String> {
        let model = model.trim().to_ascii_lowercase();
        let gb = gb.trim();
        if model.len() > 60 || !model.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c)) {
            return Err("Disk model: letters, digits, spaces, dots and dashes only.".into());
        }
        let gb = match gb {
            "" => None,
            t => Some(t.parse::<u64>().ok().filter(|n| (1..=100_000).contains(n)).ok_or("Disk size: a whole number of GB, such as 500.")?),
        };
        Ok((!model.is_empty() || gb.is_some()).then_some(DiskMatch { model, gb }))
    }
}

/// Stands in the storage settings until the check on the other computer has found the disk.
const UNCHECKED: &str = "/dev/mix-flasher-not-checked";

/// Runs on the other computer before anything is touched: finds the one built-in disk that
/// matches and writes its path into the settings, or stops the install.
#[must_use]
pub fn disk_check_script(m: &DiskMatch) -> String {
    let (lo, hi) = match m.gb {
        Some(g) => (g * 970_000_000, g * 1_030_000_000),
        None => (0, u64::MAX >> 1),
    };
    format!(
        r#"sys="${{SYS:-/sys}}"; cfg="${{CFG:-/autoinstall.yaml}}"; found=""; n=0
for d in "$sys"/block/sd* "$sys"/block/nvme* "$sys"/block/vd* "$sys"/block/mmcblk[0-9] "$sys"/block/mmcblk[0-9][0-9]; do
  [ -r "$d/size" ] || continue
  case "$(readlink -f "$d")" in */usb[0-9]*/*) continue ;; esac
  bytes=$(( $(cat "$d/size") * 512 ))
  [ "$bytes" -ge {lo} ] && [ "$bytes" -le {hi} ] || continue
  model=$(cat "$d/device/model" 2>/dev/null | tr '[:upper:]' '[:lower:]')
  case "$model" in *'{model}'*) ;; *) continue ;; esac
  found="/dev/${{d##*/}}"; n=$((n + 1))
done
if [ "$n" != 1 ]; then echo "Mix Flasher: $n disks match the one you described. Nothing was written."; exit 1; fi
sed -i "s|{UNCHECKED}|$found|" "$cfg"
"#,
        model = m.model,
    )
}

pub fn check_hostname(h: &str) -> Result<(), String> {
    let ok = !h.is_empty() && h.len() <= 63 && !h.starts_with('-') && !h.ends_with('-') && h.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok { Ok(()) } else { Err("Computer name: small letters, digits and dashes, up to 63 (for example homeserver).".into()) }
}

pub fn check_username(u: &str) -> Result<(), String> {
    let mut c = u.chars();
    let first_ok = c.next().is_some_and(|f| f.is_ascii_lowercase() || f == '_');
    let ok = first_ok && u.len() <= 32 && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    let reserved = ["root", "daemon", "bin", "sys", "sync", "games", "man", "mail", "news", "nobody", "ubuntu", "admin"];
    if !ok {
        Err("User name: start with a small letter, then small letters, digits, - or _ (up to 32).".into())
    } else if reserved.contains(&u) {
        Err(format!("\u{201c}{u}\u{201d} is used by the system; pick another user name."))
    } else {
        Ok(())
    }
}

/// Accepts the usual public key lines and nothing else (one per line).
pub fn check_keys(text: &str) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut w = l.split_whitespace();
        let kind = w.next().unwrap_or("");
        let body = w.next().unwrap_or("");
        let kinds = ["ssh-ed25519", "ssh-rsa", "ecdsa-sha2-nistp256", "ecdsa-sha2-nistp384", "ecdsa-sha2-nistp521", "sk-ssh-ed25519@openssh.com", "sk-ecdsa-sha2-nistp256@openssh.com"];
        if !kinds.contains(&kind) || body.len() < 40 || !body.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)) {
            return Err("That doesn't look like a public SSH key (it starts with ssh-ed25519 or ssh-rsa). Paste the .pub file, never the private one.".into());
        }
        if l.contains("PRIVATE KEY") {
            return Err("That's a private key. Paste the .pub file instead.".into());
        }
        keys.push(l.to_string());
    }
    Ok(keys)
}

/// The SHA-512 crypt hash of `password`, made by openssl from its input.
pub fn hash_password(password: &str) -> Result<String, String> {
    if password.chars().count() < 8 {
        return Err("Use a password of at least 8 characters.".into());
    }
    let mut child = Command::new("openssl").args(["passwd", "-6", "-stdin"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| "openssl isn't installed.".to_string())?;
    child.stdin.take().ok_or("openssl didn't start")?.write_all(format!("{password}\n").as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let h = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && h.starts_with("$6$") { Ok(h) } else { Err("openssl couldn't hash the password.".into()) }
}

/// `/autoinstall.yaml` (JSON is valid YAML, and escapes everything safely).
#[must_use]
pub fn autoinstall_yaml(s: &Settings) -> String {
    let mut v = serde_json::json!({
        "autoinstall": {
            "version": 1,
            "locale": "en_US.UTF-8",
            "keyboard": { "layout": "us" },
            "identity": { "hostname": s.hostname, "username": s.username, "realname": s.real_name, "password": s.password_hash },
            "ssh": { "install-server": true, "allow-pw": s.ssh_password || s.ssh_keys.is_empty(), "authorized-keys": s.ssh_keys },
            "storage": { "layout": { "name": "lvm" } },
            "updates": "security",
            "shutdown": "poweroff",
        }
    });
    if let Some(m) = &s.disk {
        v["autoinstall"]["storage"]["layout"]["match"] = serde_json::json!({ "path": UNCHECKED });
        v["autoinstall"]["early-commands"] = serde_json::json!([["sh", "-c", disk_check_script(m)]]);
    }
    format!("# Made by Mix Flasher. Ubuntu's hands-off install settings.\n{}\n", serde_json::to_string_pretty(&v).unwrap_or_default())
}

/// The boot menu with `autoinstall` added to every installer line and a short wait.
#[must_use]
pub fn edit_grub(cfg: &str) -> String {
    let mut out = String::new();
    for line in cfg.lines() {
        let t = line.trim_start();
        let l = if t.starts_with("set timeout=") {
            format!("{}set timeout=3", &line[..line.len() - t.len()])
        } else if t.starts_with("linux") && t.contains("/casper/vmlinuz") && !t.split_whitespace().any(|w| w == "autoinstall") {
            match line.find(" ---") {
                Some(i) => format!("{} autoinstall{}", &line[..i], &line[i..]),
                None => format!("{line} autoinstall"),
            }
        } else {
            line.to_string()
        };
        out.push_str(&l);
        out.push('\n');
    }
    out
}

/// Takes the boot menu out of the official image.
#[must_use]
pub fn extract_argv(iso: &Path, to: &Path) -> Vec<String> {
    vec!["xorriso".into(), "-osirrox".into(), "on".into(), "-indev".into(), iso.display().to_string(), "-extract".into(), "/boot/grub/grub.cfg".into(), to.display().to_string()]
}

/// Builds the new image: the official one plus the two files, booting the same way.
#[must_use]
pub fn remaster_argv(iso: &Path, out: &Path, yaml: &Path, grub: &Path) -> Vec<String> {
    vec![
        "xorriso".into(),
        "-indev".into(),
        iso.display().to_string(),
        "-outdev".into(),
        out.display().to_string(),
        "-map".into(),
        yaml.display().to_string(),
        "/autoinstall.yaml".into(),
        "-map".into(),
        grub.display().to_string(),
        "/boot/grub/grub.cfg".into(),
        "-boot_image".into(),
        "any".into(),
        "replay".into(),
    ]
}

/// The words the person types to confirm the other computer's disk will be erased.
pub const CONFIRM: &str = "ERASE";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        assert!(check_hostname("homeserver").is_ok() && check_hostname("srv-01").is_ok());
        for bad in ["", "Home", "a b", "-x", "x-", "x;y", &"a".repeat(64)] {
            assert!(check_hostname(bad).is_err(), "{bad}");
        }
        assert!(check_username("sam").is_ok() && check_username("_svc-1").is_ok());
        for bad in ["", "Sam", "1abc", "root", "a b", "x$y"] {
            assert!(check_username(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_public_keys_are_accepted() {
        let k = format!("ssh-ed25519 {} me@laptop", "A".repeat(68));
        assert_eq!(check_keys(&format!("\n{k}\n")).unwrap(), vec![k.clone()]);
        assert!(check_keys("-----BEGIN OPENSSH PRIVATE KEY-----").is_err());
        assert!(check_keys("ssh-ed25519 short").is_err());
        assert!(check_keys(&format!("ssh-ed25519 {}$(reboot)", "A".repeat(50))).is_err());
        assert_eq!(check_keys("  ").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn the_settings_file_has_no_password_and_escapes_text() {
        let s = Settings { hostname: "srv".into(), username: "sam".into(), real_name: "G \"quoted\"\nname".into(), password_hash: "$6$salt$hash".into(), ssh_keys: vec![], ssh_password: false, disk: None };
        let y = autoinstall_yaml(&s);
        let v: serde_json::Value = serde_json::from_str(y.split_once('\n').unwrap().1).unwrap();
        assert_eq!(v["autoinstall"]["identity"]["realname"], "G \"quoted\"\nname");
        assert_eq!(v["autoinstall"]["ssh"]["allow-pw"], true, "no key: password login stays on");
        assert_eq!(v["autoinstall"]["shutdown"], "poweroff");
    }

    #[test]
    fn a_stated_disk_is_checked_before_erasing() {
        assert_eq!(DiskMatch::parse(" ", "").unwrap(), None);
        assert!(DiskMatch::parse("a'; reboot", "").is_err());
        assert!(DiskMatch::parse("", "half").is_err());
        let m = DiskMatch::parse("Samsung SSD", "500").unwrap().unwrap();
        let s = Settings { hostname: "srv".into(), username: "sam".into(), real_name: "sam".into(), password_hash: "$6$s$h".into(), ssh_keys: vec![], ssh_password: true, disk: Some(m.clone()) };
        let v: serde_json::Value = serde_json::from_str(autoinstall_yaml(&s).split_once('\n').unwrap().1).unwrap();
        assert_eq!(v["autoinstall"]["storage"]["layout"]["match"]["path"], UNCHECKED);

        // Run the check against a pretend computer.
        let d = std::env::temp_dir().join(format!("fb-match-{}", std::process::id()));
        let run = |disks: &[(&str, &str, u64)]| {
            let _ = std::fs::remove_dir_all(&d);
            for (path, model, bytes) in disks {
                let real = d.join("devices").join(path);
                std::fs::create_dir_all(real.join("device")).unwrap();
                std::fs::write(real.join("size"), (bytes / 512).to_string()).unwrap();
                std::fs::write(real.join("device/model"), model).unwrap();
                std::fs::create_dir_all(d.join("block")).unwrap();
                std::os::unix::fs::symlink(&real, d.join("block").join(real.file_name().unwrap())).unwrap();
            }
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("cfg"), UNCHECKED).unwrap();
            let ok = Command::new("sh").args(["-c", &disk_check_script(&m)]).env("SYS", &d).env("CFG", d.join("cfg")).output().unwrap().status.success();
            (ok, std::fs::read_to_string(d.join("cfg")).unwrap())
        };
        let right = ("pci0/block/nvme0n1", "Samsung SSD 980 500GB", 500_107_862_016);
        assert_eq!(run(&[right, ("pci0/block/sda", "WDC", 2_000_398_934_016)]), (true, "/dev/nvme0n1".into()));
        assert_eq!(run(&[("pci0/block/sda", "Samsung SSD 870", 1_000_204_886_016)]), (false, UNCHECKED.into()), "wrong size");
        assert_eq!(run(&[("pci0/block/sda", "Crucial", 500_107_862_016)]), (false, UNCHECKED.into()), "wrong model");
        assert_eq!(run(&[right, ("pci0/block/sda", "Samsung SSD 870", 500_107_862_016)]), (false, UNCHECKED.into()), "two match");
        assert_eq!(run(&[("pci0/usb1/block/sda", "Samsung SSD T7", 500_107_862_016)]), (false, UNCHECKED.into()), "a USB drive is never the target");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_boot_menu_gets_autoinstall_once() {
        let cfg = "set timeout=30\nmenuentry \"Try or Install Ubuntu Server\" {\n\tset gfxpayload=keep\n\tlinux\t/casper/vmlinuz  ---\n\tinitrd\t/casper/initrd\n}\nmenuentry 'Boot from next volume' {\n\texit 1\n}\n";
        let g = edit_grub(cfg);
        assert!(g.contains("set timeout=3\n"));
        assert!(g.contains("\tlinux\t/casper/vmlinuz  autoinstall ---"), "{g}");
        assert_eq!(edit_grub(&g), g, "running it twice changes nothing");
    }

    #[test]
    fn passwords_are_hashed_by_openssl() {
        if Command::new("openssl").arg("version").output().is_err() {
            return;
        }
        let h = hash_password("correct horse").unwrap();
        assert!(h.starts_with("$6$") && !h.contains("correct"));
        assert!(hash_password("short").is_err());
    }
}

#[cfg(test)]
mod remaster_tests {
    use super::*;

    /// Builds a small image like Ubuntu's, adds the files, and reads them back (needs xorriso).
    #[test]
    fn remastering_puts_both_files_in() {
        if Command::new("xorriso").arg("-version").output().is_err() {
            return;
        }
        let d = std::env::temp_dir().join(format!("fb-remaster-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("root/boot/grub")).unwrap();
        std::fs::write(d.join("root/boot/grub/grub.cfg"), "set timeout=30\nmenuentry \"Install\" {\n\tlinux\t/casper/vmlinuz  ---\n}\n").unwrap();
        let run = |a: &[String]| {
            let o = Command::new(&a[0]).args(&a[1..]).output().unwrap();
            assert!(o.status.success(), "{} failed ({}):\n{}\n{}", a.join(" "), o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        };
        run(&["xorriso".into(), "-as".into(), "mkisofs".into(), "-quiet".into(), "-o".into(), d.join("in.iso").display().to_string(), d.join("root").display().to_string()]);
        run(&extract_argv(&d.join("in.iso"), &d.join("grub.cfg")));
        let g = edit_grub(&std::fs::read_to_string(d.join("grub.cfg")).unwrap());
        std::fs::write(d.join("grub.new"), &g).unwrap();
        std::fs::write(d.join("auto.yaml"), "autoinstall: {version: 1}\n").unwrap();
        run(&remaster_argv(&d.join("in.iso"), &d.join("out.iso"), &d.join("auto.yaml"), &d.join("grub.new")));
        run(&["xorriso".into(), "-osirrox".into(), "on".into(), "-indev".into(), d.join("out.iso").display().to_string(), "-extract".into(), "/autoinstall.yaml".into(), d.join("back.yaml").display().to_string()]);
        run(&extract_argv(&d.join("out.iso"), &d.join("back.cfg")));
        assert_eq!(std::fs::read_to_string(d.join("back.yaml")).unwrap(), "autoinstall: {version: 1}\n");
        assert!(std::fs::read_to_string(d.join("back.cfg")).unwrap().contains("autoinstall ---"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
