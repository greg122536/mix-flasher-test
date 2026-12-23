//! The permission rule that lets the person at the computer use the programmer and boards
//! without root (`uaccess`: only the logged-in, active user).

use std::path::{Path, PathBuf};

pub const RULES: &str = include_str!("../../../packaging/udev/60-mix-flasher.rules");
const NAME: &str = "60-mix-flasher.rules";

/// Where the rule may already be: the package's place, or the admin's.
#[must_use]
pub fn installed_at(root: &Path) -> Option<PathBuf> {
    ["usr/lib/udev/rules.d", "etc/udev/rules.d", "lib/udev/rules.d"].iter().map(|d| root.join(d).join(NAME)).find(|p| p.is_file())
}

#[must_use]
pub fn installed() -> bool {
    installed_at(Path::new("/")).is_some()
}

/// The one command (asked through the system's password window) that installs the rule and
/// makes it take effect. The rule's text (built into the app) goes in as an argument: there is
/// no temporary file anyone else on the computer could swap before it's installed as root.
#[must_use]
pub fn install_argv() -> Vec<String> {
    vec![
        "pkexec".into(),
        "sh".into(),
        "-c".into(),
        format!("set -e; d=/etc/udev/rules.d; mkdir -p \"$d\"; umask 022; printf '%s' \"$1\" > \"$d/.{NAME}.new\"; mv -f \"$d/.{NAME}.new\" \"$d/{NAME}\"; rm -f \"$d/60-flash-buddy.rules\"; udevadm control --reload; udevadm trigger"),
        "sh".into(),
        RULES.into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_is_found_and_installed_safely() {
        let d = std::env::temp_dir().join(format!("fb-udev-{}", std::process::id()));
        assert!(installed_at(&d).is_none());
        std::fs::create_dir_all(d.join("etc/udev/rules.d")).unwrap();
        std::fs::write(d.join("etc/udev/rules.d").join(NAME), RULES).unwrap();
        assert!(installed_at(&d).is_some());
        std::fs::remove_dir_all(&d).unwrap();
        let a = install_argv();
        assert_eq!(a[0], "pkexec");
        assert!(!a[3].contains("/tmp") && !a[3].contains("SUBSYSTEM"), "no temp file, and the rule is an argument, not part of the script");
        assert_eq!(a.last().unwrap(), RULES);
        // The script really writes exactly the rule (run against a stand-in folder).
        let root = d.with_extension("run");
        std::fs::create_dir_all(&root).unwrap();
        let script = a[3].replace("/etc/udev/rules.d", &root.display().to_string()).replace("udevadm control --reload; udevadm trigger", "true");
        let ok = std::process::Command::new("sh").args(["-c", &script, "sh", RULES]).status().unwrap();
        assert!(ok.success());
        assert_eq!(std::fs::read_to_string(root.join(NAME)).unwrap(), RULES);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(RULES.contains("uaccess") && !RULES.contains("0666"));
    }
}
