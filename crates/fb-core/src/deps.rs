//! Which outside tools are installed, and the command that installs the missing ones on this distro.
//!
//! The app never installs anything by itself: it shows the exact command and the person runs it (or
//! presses Install, which asks for their password through the system's own prompt in a later milestone).

use std::env;
use std::fs;
use std::path::Path;

/// Linux families the install commands are written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Arch,
    Debian,
    Fedora,
    Suse,
    Other,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Arch => "Arch / CachyOS / EndeavourOS",
            Family::Debian => "Debian / Ubuntu / Pop!_OS / Mint",
            Family::Fedora => "Fedora",
            Family::Suse => "openSUSE",
            Family::Other => "your distribution",
        }
    }
}

/// Reads the family from /etc/os-release text (ID and ID_LIKE).
pub fn family_from(os_release: &str) -> Family {
    let mut ids = String::new();
    for line in os_release.lines() {
        if let Some(v) = line.strip_prefix("ID=").or_else(|| line.strip_prefix("ID_LIKE=")) {
            ids.push(' ');
            ids.push_str(&v.trim_matches('"').to_lowercase());
        }
    }
    let has = |w: &str| ids.split_whitespace().any(|x| x == w);
    if has("arch") || has("cachyos") || has("endeavouros") || has("manjaro") {
        Family::Arch
    } else if has("debian") || has("ubuntu") {
        Family::Debian
    } else if has("fedora") || has("rhel") {
        Family::Fedora
    } else if has("suse") || has("opensuse") || ids.contains("opensuse") {
        Family::Suse
    } else {
        Family::Other
    }
}

pub fn family() -> Family {
    family_from(&fs::read_to_string("/etc/os-release").unwrap_or_default())
}

/// What a tool is needed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Needed for BIOS flashing.
    Bios,
    /// Needed to build firmware from source.
    Build,
    /// Needed for one kind of board in "Program a device".
    Boards,
}

/// One outside tool. `bins` are alternatives: any one found counts.
#[derive(Debug, Clone, Copy)]
pub struct Tool {
    pub name: &'static str,
    pub bins: &'static [&'static str],
    pub need: Need,
    pub why: &'static str,
    /// Package name per family: [Arch, Debian, Fedora, openSUSE]. `None` = not packaged there; use `pipx`.
    pub pkg: [Option<&'static str>; 4],
    /// Python tool installed with pipx where the distro has no package.
    pub pipx: Option<&'static str>,
}

/// Package names still need checking on each distro before the first release (see docs/PLAN.md).
pub const TOOLS: &[Tool] = &[
    Tool { name: "flashprog", bins: &["flashprog", "flashrom"], need: Need::Bios, why: "Reads and writes the BIOS chip through the CH341A (flashrom also works).", pkg: [Some("flashrom"), Some("flashrom"), Some("flashrom"), Some("flashrom")], pipx: None },
    Tool { name: "Podman or Docker", bins: &["podman", "docker"], need: Need::Build, why: "Builds coreboot, Libreboot and Heads in a sealed box, away from your system.", pkg: [Some("podman"), Some("podman"), Some("podman"), Some("podman")], pipx: None },
    Tool { name: "esptool", bins: &["esptool", "esptool.py"], need: Need::Boards, why: "Flashes ESP32 boards.", pkg: [Some("esptool"), Some("esptool"), Some("esptool"), None], pipx: Some("esptool") },
    Tool { name: "mpremote", bins: &["mpremote"], need: Need::Boards, why: "Sends MicroPython code to ESP32 and Pico boards.", pkg: [None, None, None, None], pipx: Some("mpremote") },
    Tool { name: "picotool", bins: &["picotool"], need: Need::Boards, why: "Talks to Raspberry Pi Pico boards.", pkg: [Some("picotool"), Some("picotool"), Some("picotool"), None], pipx: None },
    Tool { name: "PlatformIO", bins: &["pio", "platformio"], need: Need::Boards, why: "Builds Arduino and C/C++ projects for many boards.", pkg: [Some("platformio-core"), None, None, None], pipx: Some("platformio") },
    Tool { name: "arduino-cli", bins: &["arduino-cli"], need: Need::Boards, why: "Builds Arduino sketches (.ino).", pkg: [Some("arduino-cli"), None, None, None], pipx: None },
    Tool { name: "git", bins: &["git"], need: Need::Boards, why: "Fetches open-source projects at the exact version Mix Flasher checked.", pkg: [Some("git"), Some("git"), Some("git"), Some("git")], pipx: None },
    Tool { name: "avrdude", bins: &["avrdude"], need: Need::Boards, why: "Writes ready-made .hex files to an Arduino Uno.", pkg: [Some("avrdude"), Some("avrdude"), Some("avrdude"), Some("avrdude")], pipx: None },
    Tool { name: "GitHub CLI", bins: &["gh"], need: Need::Boards, why: "Lists your own GitHub projects and fetches them with your sign-in.", pkg: [Some("github-cli"), Some("gh"), Some("gh"), Some("gh")], pipx: None },
    Tool { name: "GnuPG", bins: &["gpgv"], need: Need::Boards, why: "Checks Ubuntu's signature on what Install a system downloads.", pkg: [Some("gnupg"), Some("gpgv"), Some("gnupg2"), Some("gpg2")], pipx: None },
    Tool { name: "xorriso", bins: &["xorriso"], need: Need::Boards, why: "Adds your settings to Ubuntu Server for a hands-off install.", pkg: [Some("libisoburn"), Some("xorriso"), Some("xorriso"), Some("xorriso")], pipx: None },
    Tool { name: "pipx", bins: &["pipx"], need: Need::Boards, why: "Installs the Python-based board tools without touching system Python.", pkg: [Some("python-pipx"), Some("pipx"), Some("pipx"), Some("python3-pipx")], pipx: None },
];

/// True if `bin` is an executable file on PATH.
pub fn on_path(bin: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| env::split_paths(&paths).any(|d| is_exec(&d.join(bin))))
}

fn is_exec(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// A tool and whether it was found.
#[derive(Debug, Clone)]
pub struct Status {
    pub tool: &'static Tool,
    /// The first binary found, if any.
    pub found: Option<&'static str>,
}

pub fn check_with(found: impl Fn(&str) -> bool) -> Vec<Status> {
    TOOLS.iter().map(|t| Status { tool: t, found: t.bins.iter().copied().find(|b| found(b)) }).collect()
}

pub fn check() -> Vec<Status> {
    check_with(on_path)
}

/// The commands that install every missing tool, one per line, for this family.
pub fn install_commands(fam: Family, missing: &[&Tool]) -> Vec<String> {
    let idx = match fam {
        Family::Arch => 0,
        Family::Debian => 1,
        Family::Fedora => 2,
        Family::Suse => 3,
        Family::Other => usize::MAX,
    };
    let mut pkgs = Vec::new();
    let mut pipx = Vec::new();
    let mut manual = Vec::new();
    for t in missing {
        match t.pkg.get(idx).copied().flatten() {
            Some(p) => pkgs.push(p),
            None => match t.pipx {
                Some(p) => pipx.push(p),
                None => manual.push(t.name),
            },
        }
    }
    let mut out = Vec::new();
    if !pkgs.is_empty() {
        let list = pkgs.join(" ");
        out.push(match fam {
            Family::Arch => format!("sudo pacman -S --needed {list}"),
            Family::Debian => format!("sudo apt install {list}"),
            Family::Fedora => format!("sudo dnf install {list}"),
            Family::Suse => format!("sudo zypper install {list}"),
            Family::Other => format!("Install with your package manager: {list}"),
        });
    }
    for p in pipx {
        out.push(format!("pipx install {p}"));
    }
    for m in manual {
        out.push(format!("# {m}: get it from the project's official release page (the app will check its hash)"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_read_from_os_release() {
        assert_eq!(family_from("ID=cachyos\nID_LIKE=arch\n"), Family::Arch);
        assert_eq!(family_from("ID=pop\nID_LIKE=\"ubuntu debian\"\n"), Family::Debian);
        assert_eq!(family_from("ID=fedora\n"), Family::Fedora);
        assert_eq!(family_from("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"), Family::Suse);
        assert_eq!(family_from("ID=void\n"), Family::Other);
    }

    #[test]
    fn either_flashprog_or_flashrom_counts() {
        let st = check_with(|b| b == "flashrom");
        assert_eq!(st[0].found, Some("flashrom"));
    }

    #[test]
    fn install_commands_use_the_right_manager_and_pipx() {
        let missing: Vec<&Tool> = TOOLS.iter().filter(|t| ["esptool", "mpremote", "arduino-cli"].contains(&t.name)).collect();
        let deb = install_commands(Family::Debian, &missing);
        assert_eq!(deb[0], "sudo apt install esptool");
        assert!(deb.contains(&"pipx install mpremote".to_string()));
        assert!(deb.iter().any(|l| l.starts_with("# arduino-cli")));
        let arch = install_commands(Family::Arch, &missing);
        assert_eq!(arch[0], "sudo pacman -S --needed esptool arduino-cli");
    }
}
