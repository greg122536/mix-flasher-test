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
    /// Package in the AUR (Arch family), for tools the official repositories don't have.
    pub aur: Option<&'static str>,
}

/// The tools every main feature needs. The Arch package depends on these (packaging/arch/PKGBUILD).
pub const NEEDED: &[&str] = &["flashprog", "esptool", "arduino-cli", "git", "avrdude", "GnuPG", "pipx"];

impl Tool {
    #[must_use]
    pub fn needed(&self) -> bool {
        NEEDED.contains(&self.name)
    }
}

/// Package names still need checking on each distro before the first release (see docs/PLAN.md).
pub const TOOLS: &[Tool] = &[
    Tool { name: "flashprog", bins: &["flashprog", "flashrom"], need: Need::Bios, why: "Reads and writes the BIOS chip through the CH341A (flashrom also works).", pkg: [Some("flashrom"), Some("flashrom"), Some("flashrom"), Some("flashrom")], pipx: None, aur: None },
    Tool { name: "Podman or Docker", bins: &["podman", "docker"], need: Need::Build, why: "Builds coreboot, Libreboot and Heads in a sealed box, away from your system.", pkg: [Some("podman"), Some("podman"), Some("podman"), Some("podman")], pipx: None, aur: None },
    Tool { name: "esptool", bins: &["esptool", "esptool.py"], need: Need::Boards, why: "Flashes ESP32 boards.", pkg: [Some("esptool"), Some("esptool"), Some("esptool"), None], pipx: Some("esptool"), aur: None },
    Tool { name: "mpremote", bins: &["mpremote"], need: Need::Boards, why: "Sends MicroPython code to ESP32 and Pico boards.", pkg: [None, None, None, None], pipx: Some("mpremote"), aur: None },
    Tool { name: "picotool", bins: &["picotool"], need: Need::Boards, why: "Optional: talks to Raspberry Pi Pico boards. Mix Flasher already writes a Pico without it.", pkg: [None, Some("picotool"), Some("picotool"), None], pipx: None, aur: Some("picotool") },
    Tool { name: "PlatformIO", bins: &["pio", "platformio"], need: Need::Boards, why: "Builds Arduino and C/C++ projects for many boards.", pkg: [Some("platformio-core"), None, None, None], pipx: Some("platformio"), aur: None },
    Tool { name: "arduino-cli", bins: &["arduino-cli"], need: Need::Boards, why: "Builds Arduino sketches (.ino).", pkg: [Some("arduino-cli"), None, None, None], pipx: None, aur: None },
    Tool { name: "git", bins: &["git"], need: Need::Boards, why: "Fetches open-source projects at the exact version Mix Flasher checked.", pkg: [Some("git"), Some("git"), Some("git"), Some("git")], pipx: None, aur: None },
    Tool { name: "avrdude", bins: &["avrdude"], need: Need::Boards, why: "Writes ready-made .hex files to an Arduino Uno.", pkg: [Some("avrdude"), Some("avrdude"), Some("avrdude"), Some("avrdude")], pipx: None, aur: None },
    Tool { name: "GitHub CLI", bins: &["gh"], need: Need::Boards, why: "Lists your own GitHub projects and fetches them with your sign-in.", pkg: [Some("github-cli"), Some("gh"), Some("gh"), Some("gh")], pipx: None, aur: None },
    Tool { name: "GnuPG", bins: &["gpgv"], need: Need::Boards, why: "Checks Ubuntu's signature on what Install a system downloads.", pkg: [Some("gnupg"), Some("gpgv"), Some("gnupg2"), Some("gpg2")], pipx: None, aur: None },
    Tool { name: "xorriso", bins: &["xorriso"], need: Need::Boards, why: "Adds your settings to Ubuntu Server for a hands-off install.", pkg: [Some("libisoburn"), Some("xorriso"), Some("xorriso"), Some("xorriso")], pipx: None, aur: None },
    Tool { name: "pipx", bins: &["pipx"], need: Need::Boards, why: "Installs the Python-based board tools without touching system Python.", pkg: [Some("python-pipx"), Some("pipx"), Some("pipx"), Some("python3-pipx")], pipx: None, aur: None },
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

/// How one tool can be installed on a family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The distro's own package manager.
    System(&'static str),
    Pipx(&'static str),
    /// The AUR, through paru or yay in a terminal.
    Aur(&'static str),
    Manual,
}

#[must_use]
pub fn route(fam: Family, tool: &Tool) -> Route {
    let idx = match fam {
        Family::Arch => Some(0),
        Family::Debian => Some(1),
        Family::Fedora => Some(2),
        Family::Suse => Some(3),
        Family::Other => None,
    };
    if let Some(p) = idx.and_then(|i| tool.pkg[i]) {
        Route::System(p)
    } else if let (Family::Arch, Some(p)) = (fam, tool.aur) {
        Route::Aur(p)
    } else if let Some(p) = tool.pipx {
        Route::Pipx(p)
    } else {
        Route::Manual
    }
}

/// The AUR helper on this computer, if there is one.
#[must_use]
pub fn aur_helper() -> Option<&'static str> {
    ["paru", "yay"].into_iter().find(|h| on_path(h))
}

/// Why an AUR tool is left alone when there's no paru or yay.
#[must_use]
pub fn no_aur_helper_reason(tool: &Tool) -> String {
    if tool.name == "picotool" {
        "Not installed, and that's fine: picotool is optional. A Pico is written by copying a .uf2 file while it's in BOOTSEL mode, which Mix Flasher already does without it. To get picotool anyway, install paru, or build it from Raspberry Pi's instructions.".into()
    } else {
        format!("Not installed: {} is only in the AUR. Install paru, then try again.", tool.name)
    }
}

/// Why a tool with no package here is left alone.
#[must_use]
pub fn manual_reason(tool: &Tool) -> String {
    format!("Your system has no package for {}. Get it from the project's official release page.", tool.name)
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
    fn each_family_gets_the_right_route() {
        let tool = |n: &str| TOOLS.iter().find(|t| t.name == n).unwrap();
        assert_eq!(route(Family::Arch, tool("picotool")), Route::Aur("picotool"));
        assert_eq!(route(Family::Debian, tool("picotool")), Route::System("picotool"));
        assert_eq!(route(Family::Arch, tool("arduino-cli")), Route::System("arduino-cli"));
        assert_eq!(route(Family::Debian, tool("arduino-cli")), Route::Manual);
        assert_eq!(route(Family::Debian, tool("mpremote")), Route::Pipx("mpremote"));
        assert_eq!(route(Family::Other, tool("esptool")), Route::Pipx("esptool"));
    }

    #[test]
    fn every_needed_tool_is_listed_and_is_a_dependency_of_the_arch_package() {
        let pkgbuild = include_str!("../../../packaging/arch/PKGBUILD");
        let depends = pkgbuild.lines().skip_while(|l| !l.starts_with("depends=(")).take_while(|l| !l.starts_with("makedepends")).collect::<String>();
        assert_eq!(TOOLS.iter().filter(|t| t.needed()).count(), NEEDED.len());
        for t in TOOLS.iter().filter(|t| t.needed()) {
            let Route::System(p) = route(Family::Arch, t) else { panic!("{} isn't in the official repositories", t.name) };
            assert!(depends.contains(&format!("'{p}'")), "{p} is missing from depends");
        }
    }
}
