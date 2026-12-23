//! Operating systems Mix Flasher can put on a USB stick (or a Pi helper's pretend USB drive).
//!
//! Nothing here is a fixed download address that goes stale: each entry says where the
//! project publishes its checksum list, and the newest matching image is picked from it when
//! the person chooses it. The download is then checked against that published SHA-256.

use crate::online::fetch;

/// Where to find an image and its checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A `SHA256SUMS`-style list ("<hash> *name" or "<hash>  name"); the newest file whose name
    /// matches the pattern (`*` = anything) is picked. The image sits next to the list.
    Sums { list: &'static str, pattern: &'static str },
    /// BSD-style list ("SHA256 (name) = hash"), as Rocky and Alma publish.
    BsdSums { list: &'static str, pattern: &'static str },
    /// One image with a `.sha256` (or similar) file holding its hash.
    Single { image: &'static str, sum: &'static str },
    /// Fedora's releases.json, newest release of this variant for x86_64.
    Fedora { variant: &'static str },
    /// Alpine's latest-releases.yaml, this flavour for x86_64.
    Alpine { flavor: &'static str },
    /// Folders named by version under `base` (`22.1/`); the newest one's list is used.
    Versioned { base: &'static str, list: &'static str, pattern: &'static str },
    /// Tried in order; the first that answers is used (for "the newest LTS").
    FirstOf(&'static [Source]),
    /// No machine-readable list: open the download page; the person then picks the file.
    Page { url: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Server,
    Desktop,
    Tools,
}

impl Kind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Server => "Servers",
            Kind::Desktop => "Desktops",
            Kind::Tools => "Tools",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Os {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub about: &'static str,
    pub source: Source,
    /// Can be set up hands-off (user, password, SSH) before writing.
    pub autoinstall: bool,
}

/// Newest Ubuntu LTS first; the next LTS is tried before it exists so the list never goes stale.
const UBUNTU_SERVER: &[Source] = &[
    Source::Sums { list: "https://releases.ubuntu.com/28.04/SHA256SUMS", pattern: "ubuntu-*-live-server-amd64.iso" },
    Source::Sums { list: "https://releases.ubuntu.com/26.04/SHA256SUMS", pattern: "ubuntu-*-live-server-amd64.iso" },
    Source::Sums { list: "https://releases.ubuntu.com/24.04/SHA256SUMS", pattern: "ubuntu-*-live-server-amd64.iso" },
];
const UBUNTU_DESKTOP: &[Source] = &[
    Source::Sums { list: "https://releases.ubuntu.com/28.04/SHA256SUMS", pattern: "ubuntu-*-desktop-amd64.iso" },
    Source::Sums { list: "https://releases.ubuntu.com/26.04/SHA256SUMS", pattern: "ubuntu-*-desktop-amd64.iso" },
    Source::Sums { list: "https://releases.ubuntu.com/24.04/SHA256SUMS", pattern: "ubuntu-*-desktop-amd64.iso" },
];
const KUBUNTU: &[Source] = &[
    Source::Sums { list: "https://cdimage.ubuntu.com/kubuntu/releases/28.04/release/SHA256SUMS", pattern: "kubuntu-*-desktop-amd64.iso" },
    Source::Sums { list: "https://cdimage.ubuntu.com/kubuntu/releases/26.04/release/SHA256SUMS", pattern: "kubuntu-*-desktop-amd64.iso" },
    Source::Sums { list: "https://cdimage.ubuntu.com/kubuntu/releases/24.04/release/SHA256SUMS", pattern: "kubuntu-*-desktop-amd64.iso" },
];
const XUBUNTU: &[Source] = &[
    Source::Sums { list: "https://cdimage.ubuntu.com/xubuntu/releases/28.04/release/SHA256SUMS", pattern: "xubuntu-*-desktop-amd64.iso" },
    Source::Sums { list: "https://cdimage.ubuntu.com/xubuntu/releases/26.04/release/SHA256SUMS", pattern: "xubuntu-*-desktop-amd64.iso" },
    Source::Sums { list: "https://cdimage.ubuntu.com/xubuntu/releases/24.04/release/SHA256SUMS", pattern: "xubuntu-*-desktop-amd64.iso" },
];
const NIXOS: &[Source] = &[
    Source::Single { image: "https://channels.nixos.org/nixos-27.05/latest-nixos-minimal-x86_64-linux.iso", sum: "https://channels.nixos.org/nixos-27.05/latest-nixos-minimal-x86_64-linux.iso.sha256" },
    Source::Single { image: "https://channels.nixos.org/nixos-26.11/latest-nixos-minimal-x86_64-linux.iso", sum: "https://channels.nixos.org/nixos-26.11/latest-nixos-minimal-x86_64-linux.iso.sha256" },
    Source::Single { image: "https://channels.nixos.org/nixos-26.05/latest-nixos-minimal-x86_64-linux.iso", sum: "https://channels.nixos.org/nixos-26.05/latest-nixos-minimal-x86_64-linux.iso.sha256" },
    Source::Single { image: "https://channels.nixos.org/nixos-25.11/latest-nixos-minimal-x86_64-linux.iso", sum: "https://channels.nixos.org/nixos-25.11/latest-nixos-minimal-x86_64-linux.iso.sha256" },
];

pub const LIST: &[Os] = &[
    Os { id: "ubuntu-server", name: "Ubuntu Server (LTS)", kind: Kind::Server, about: "The usual server system. Can be set up hands-off: your user, password and SSH, then it installs by itself.", source: Source::FirstOf(UBUNTU_SERVER), autoinstall: true },
    Os { id: "debian", name: "Debian (network installer)", kind: Kind::Server, about: "Small and steady. Downloads the rest while installing; good for servers and desktops.", source: Source::Sums { list: "https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/SHA256SUMS", pattern: "debian-*-amd64-netinst.iso" }, autoinstall: false },
    Os { id: "proxmox", name: "Proxmox VE", kind: Kind::Server, about: "Runs virtual machines and containers. Takes the whole disk.", source: Source::Sums { list: "https://enterprise.proxmox.com/iso/SHA256SUMS", pattern: "proxmox-ve_*.iso" }, autoinstall: false },
    Os { id: "rocky", name: "Rocky Linux (minimal)", kind: Kind::Server, about: "Red Hat compatible, long support.", source: Source::BsdSums { list: "https://download.rockylinux.org/pub/rocky/10/isos/x86_64/CHECKSUM", pattern: "Rocky-10.*-x86_64-minimal.iso" }, autoinstall: false },
    Os { id: "alma", name: "AlmaLinux (minimal)", kind: Kind::Server, about: "Red Hat compatible, long support.", source: Source::BsdSums { list: "https://repo.almalinux.org/almalinux/10/isos/x86_64/CHECKSUM", pattern: "AlmaLinux-10.*-x86_64-minimal.iso" }, autoinstall: false },
    Os { id: "alpine", name: "Alpine Linux", kind: Kind::Server, about: "Tiny; for small servers and old computers.", source: Source::Alpine { flavor: "alpine-standard" }, autoinstall: false },
    Os { id: "ubuntu-desktop", name: "Ubuntu Desktop (LTS)", kind: Kind::Desktop, about: "The best-known Linux desktop.", source: Source::FirstOf(UBUNTU_DESKTOP), autoinstall: false },
    Os { id: "kubuntu", name: "Kubuntu (LTS)", kind: Kind::Desktop, about: "Ubuntu with the KDE Plasma desktop.", source: Source::FirstOf(KUBUNTU), autoinstall: false },
    Os { id: "xubuntu", name: "Xubuntu (LTS)", kind: Kind::Desktop, about: "Ubuntu with the light Xfce desktop, for older computers.", source: Source::FirstOf(XUBUNTU), autoinstall: false },
    Os { id: "fedora", name: "Fedora Workstation", kind: Kind::Desktop, about: "Up-to-date GNOME desktop.", source: Source::Fedora { variant: "Workstation" }, autoinstall: false },
    Os { id: "fedora-kde", name: "Fedora KDE Plasma", kind: Kind::Desktop, about: "Up-to-date KDE desktop.", source: Source::Fedora { variant: "KDE" }, autoinstall: false },
    Os { id: "mint", name: "Linux Mint (Cinnamon)", kind: Kind::Desktop, about: "Familiar for people coming from Windows.", source: Source::Versioned { base: "https://mirrors.edge.kernel.org/linuxmint/stable/", list: "sha256sum.txt", pattern: "linuxmint-*-cinnamon-64bit.iso" }, autoinstall: false },
    Os { id: "arch", name: "Arch Linux", kind: Kind::Desktop, about: "Build it your way (text installer, or archinstall).", source: Source::Sums { list: "https://geo.mirror.pkgbuild.com/iso/latest/sha256sums.txt", pattern: "archlinux-x86_64.iso" }, autoinstall: false },
    Os { id: "cachyos", name: "CachyOS", kind: Kind::Desktop, about: "Arch-based, tuned for speed. Its site lists the newest file.", source: Source::Page { url: "https://cachyos.org/download/" }, autoinstall: false },
    Os { id: "opensuse", name: "openSUSE Tumbleweed", kind: Kind::Desktop, about: "Always up to date, with snapshots to undo updates.", source: Source::Single { image: "https://download.opensuse.org/tumbleweed/iso/openSUSE-Tumbleweed-DVD-x86_64-Current.iso", sum: "https://download.opensuse.org/tumbleweed/iso/openSUSE-Tumbleweed-DVD-x86_64-Current.iso.sha256" }, autoinstall: false },
    Os { id: "popos", name: "Pop!_OS", kind: Kind::Desktop, about: "Ubuntu-based, good with NVIDIA cards. Its site lists the newest file.", source: Source::Page { url: "https://system76.com/pop/download/" }, autoinstall: false },
    Os { id: "nixos", name: "NixOS (minimal)", kind: Kind::Desktop, about: "The whole system described in one file.", source: Source::FirstOf(NIXOS), autoinstall: false },
    Os { id: "kali", name: "Kali Linux (installer)", kind: Kind::Tools, about: "Security testing tools, for your own systems.", source: Source::Sums { list: "https://cdimage.kali.org/current/SHA256SUMS", pattern: "kali-linux-*-installer-amd64.iso" }, autoinstall: false },
    Os { id: "netboot", name: "netboot.xyz", kind: Kind::Tools, about: "A tiny menu that downloads and starts dozens of systems over the network.", source: Source::Sums { list: "https://boot.netboot.xyz/ipxe/netboot.xyz-sha256-checksums.txt", pattern: "netboot.xyz.iso" }, autoinstall: false },
];

#[must_use]
pub fn find(id: &str) -> Option<&'static Os> {
    LIST.iter().find(|o| o.id == id)
}

/// A resolved download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub name: String,
    pub url: String,
    pub sha256: String,
}

/// `*` matching, where `*` stands for a version only: digits, dots, dashes and underscores, with
/// no two letters in a row. So "debian-*-amd64" can't pick "debian-mac-13.8.0-amd64", and
/// "proxmox-ve_*.iso" can't pick an arm64 or release-candidate file.
#[must_use]
pub fn glob(pattern: &str, name: &str) -> bool {
    fn version_like(s: &str) -> bool {
        !s.is_empty()
            && s.chars().any(|c| c.is_ascii_digit())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            && !s.as_bytes().windows(2).any(|w| w[0].is_ascii_alphabetic() && w[1].is_ascii_alphabetic())
    }
    fn go(parts: &[&str], name: &str) -> bool {
        match parts {
            [] => name.is_empty(),
            [last] => name == *last,
            [p, rest @ ..] => {
                let Some(after) = name.strip_prefix(p) else { return false };
                // Try every length for this `*`, shortest first.
                (1..=after.len()).filter(|n| after.is_char_boundary(*n)).any(|n| version_like(&after[..n]) && go(rest, &after[n..]))
            }
        }
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    go(&parts, name)
}

/// Says which images a checksum list does have, when none fits, so the pattern can be fixed.
fn no_match(list: &str) -> String {
    let isos: Vec<&str> = list
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '*')
        .filter(|w| w.ends_with(".iso") && w.len() < 120 && w.chars().all(|c| c.is_ascii_graphic()))
        .take(12)
        .collect();
    format!("Its checksum list doesn't name a matching image. It lists: {}", if isos.is_empty() {
        let start: String = list.chars().take(160).map(|c| if c.is_control() { ' ' } else { c }).collect();
        format!("no images (it was {} bytes, starting: {start:?})", list.len())
    } else {
        isos.join(", ")
    })
}

/// Compares names by their numbers, so "24.04.10" is newer than "24.04.9".
fn version_key(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(0)).collect()
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Picks the newest matching file from a GNU-style checksum list.
#[must_use]
pub fn pick_sums(list: &str, pattern: &str) -> Option<(String, String)> {
    list.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let hash = w.next()?;
            let name = w.next()?.trim_start_matches('*').trim_start_matches("./");
            (is_hash(hash) && glob(pattern, name)).then(|| (name.to_string(), hash.to_lowercase()))
        })
        .max_by_key(|(n, _)| version_key(n))
}

/// Picks the newest matching file from a BSD-style list: `SHA256 (name) = hash`.
#[must_use]
pub fn pick_bsd(list: &str, pattern: &str) -> Option<(String, String)> {
    list.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("SHA256 (")?;
            let (name, hash) = rest.split_once(") = ")?;
            let hash = hash.trim();
            (is_hash(hash) && glob(pattern, name)).then(|| (name.to_string(), hash.to_lowercase()))
        })
        .max_by_key(|(n, _)| version_key(n))
}

/// The hash in a single-file checksum (the first 64-hex-digit word).
#[must_use]
pub fn single_hash(text: &str) -> Option<String> {
    text.split_whitespace().find(|w| is_hash(w)).map(str::to_lowercase)
}

/// Newest Fedora release of `variant` for x86_64 from releases.json.
#[must_use]
pub fn pick_fedora(json: &str, variant: &str) -> Option<Image> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.as_array()?
        .iter()
        .filter(|e| e["arch"] == "x86_64" && e["variant"] == variant && e["link"].as_str().is_some_and(|l| l.ends_with(".iso") && l.starts_with("https://")) && e["sha256"].as_str().is_some_and(is_hash))
        .filter(|e| e["version"].as_str().is_some_and(|v| v.chars().all(|c| c.is_ascii_digit())))
        .filter(|e| e["subvariant"].as_str().is_none_or(|s| s == variant || s.is_empty()) || variant == "KDE")
        .max_by_key(|e| e["version"].as_str().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0))
        .map(|e| {
            let link = e["link"].as_str().unwrap_or_default().to_string();
            Image { name: link.rsplit('/').next().unwrap_or_default().to_string(), url: link, sha256: e["sha256"].as_str().unwrap_or_default().to_lowercase() }
        })
}

/// Alpine's latest-releases.yaml: the `iso` and `sha256` of the flavour.
#[must_use]
pub fn pick_alpine(yaml: &str, flavor: &str) -> Option<(String, String)> {
    let mut cur_flavor = false;
    let mut iso = None;
    let mut sha = None;
    for line in yaml.lines() {
        let l = line.trim().trim_start_matches("- ").trim();
        if let Some(f) = l.strip_prefix("flavor:") {
            if cur_flavor && iso.is_some() && sha.is_some() {
                break;
            }
            cur_flavor = f.trim() == flavor;
            iso = None;
            sha = None;
        } else if cur_flavor {
            if let Some(v) = l.strip_prefix("iso:") {
                iso = Some(v.trim().to_string());
            } else if let Some(v) = l.strip_prefix("sha256:") {
                sha = Some(v.trim().to_lowercase());
            }
        }
    }
    match (cur_flavor, iso, sha) {
        (true, Some(i), Some(s)) if is_hash(&s) && i.ends_with(".iso") && !i.contains('/') => Some((i, s)),
        _ => None,
    }
}

/// Newest version folder (`22.1/`) in a web folder listing.
#[must_use]
pub fn newest_folder(html: &str) -> Option<String> {
    html.split("href=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .map(|s| s.trim_end_matches('/'))
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.') && s.contains(|c: char| c.is_ascii_digit()))
        .max_by_key(|s| version_key(s))
        .map(String::from)
}

fn dir_of(url: &str) -> &str {
    url.rfind('/').map_or(url, |i| &url[..=i])
}

/// Ubuntu's image signing key ("Ubuntu CD Image Automatic Signing Key (2012)"), built in and
/// pinned by fingerprint: nothing is fetched from a key server when checking.
const UBUNTU_KEY: &[u8] = include_bytes!("ubuntu-cd-key.gpg");
pub const UBUNTU_KEY_FINGERPRINT: &str = "843938DF228D22F7B3742BC0D94AA3F0EFE21092";

fn needs_ubuntu_signature(list: &str) -> bool {
    list.starts_with("https://releases.ubuntu.com/") || list.starts_with("https://cdimage.ubuntu.com/")
}

/// Checks Ubuntu's signature on a checksum list with `gpgv` and the built-in key. Anything but a
/// good signature from exactly that key is refused.
pub fn verify_ubuntu(text: &str, signature: &str) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = crate::install::Dirs::roots().0.join(format!("verify-{}-{nanos}", std::process::id()));
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| format!("Couldn't check the signature: {e}"))?;
    let run = || -> Result<(), String> {
        let (key, sums, sig) = (dir.join("key.gpg"), dir.join("SHA256SUMS"), dir.join("SHA256SUMS.gpg"));
        std::fs::write(&key, UBUNTU_KEY).map_err(|e| e.to_string())?;
        std::fs::write(&sums, text).map_err(|e| e.to_string())?;
        std::fs::write(&sig, signature).map_err(|e| e.to_string())?;
        let out = std::process::Command::new("gpgv")
            .arg("--status-fd")
            .arg("1")
            .arg("--keyring")
            .arg(&key)
            .arg(&sig)
            .arg(&sums)
            .env("GNUPGHOME", &dir)
            .output()
            .map_err(|_| "Can't check Ubuntu's signature: gpgv isn't installed (it comes with GnuPG).".to_string())?;
        let status = String::from_utf8_lossy(&out.stdout);
        let good = out.status.success() && status.lines().any(|l| l.starts_with("[GNUPG:] VALIDSIG ") && l.split_whitespace().any(|w| w == UBUNTU_KEY_FINGERPRINT));
        if good { Ok(()) } else { Err("Ubuntu's signature on the checksum list didn't check out, so nothing was downloaded. The mirror may be broken or tampered with.".into()) }
    };
    let r = run();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// Finds the newest image and its published SHA-256. `get` fetches a URL's text.
pub fn resolve_with(source: &Source, get: &dyn Fn(&str) -> Result<String, String>) -> Result<Image, String> {
    match source {
        Source::Sums { list, pattern } => {
            let text = get(list)?;
            if needs_ubuntu_signature(list) {
                // Ubuntu signs its checksum lists: a hacked mirror can't swap image and list.
                verify_ubuntu(&text, &get(&format!("{list}.gpg"))?)?;
            }
            let (name, sha256) = pick_sums(&text, pattern).ok_or_else(|| no_match(&text))?;
            Ok(Image { url: format!("{}{name}", dir_of(list)), name, sha256 })
        }
        Source::BsdSums { list, pattern } => {
            let text = get(list)?;
            let (name, sha256) = pick_bsd(&text, pattern).ok_or_else(|| no_match(&text))?;
            Ok(Image { url: format!("{}{name}", dir_of(list)), name, sha256 })
        }
        Source::Single { image, sum } => {
            let sha256 = single_hash(&get(sum)?).ok_or("Its checksum file has no SHA-256 in it.")?;
            Ok(Image { name: image.rsplit('/').next().unwrap_or(image).to_string(), url: (*image).to_string(), sha256 })
        }
        Source::Fedora { variant } => pick_fedora(&get("https://fedoraproject.org/releases.json")?, variant).ok_or_else(|| "Fedora's list has no matching image.".to_string()),
        Source::Alpine { flavor } => {
            let base = "https://dl-cdn.alpinelinux.org/alpine/latest-stable/releases/x86_64/";
            let (name, sha256) = pick_alpine(&get(&format!("{base}latest-releases.yaml"))?, flavor).ok_or("Alpine's list has no matching image.")?;
            Ok(Image { url: format!("{base}{name}"), name, sha256 })
        }
        Source::Versioned { base, list, pattern } => {
            let ver = newest_folder(&get(base)?).ok_or("Couldn't find the newest version on the download site.")?;
            resolve_with(&Source::Sums { list: Box::leak(format!("{base}{ver}/{list}").into_boxed_str()), pattern }, get)
        }
        Source::FirstOf(list) => {
            let mut last = String::from("No source answered.");
            for s in *list {
                match resolve_with(s, get) {
                    Ok(i) => return Ok(i),
                    Err(e) => last = e,
                }
            }
            Err(last)
        }
        Source::Page { url } => Err(format!("This one has no list Mix Flasher can read. Its download page: {url}")),
    }
}

/// [`resolve_with`] over the internet (https only).
pub fn resolve(os: &Os) -> Result<Image, String> {
    resolve_with(&os.source, &|u| {
        let t = fetch(u)?;
        if t.trim_start().starts_with('<') && !matches!(os.source, Source::Versioned { .. }) && !u.ends_with('/') {
            return Err("The site sent a web page instead of its checksum list.".into());
        }
        Ok(t)
    })
}

/// The image's address must be https and on the same site as its checksum list's site (or
/// the project's own download site), so a list can't send the download somewhere else.
#[must_use]
pub fn same_site(a: &str, b: &str) -> bool {
    fn site(u: &str) -> Option<Vec<String>> {
        u.strip_prefix("https://").and_then(|r| r.split('/').next()).map(|h| h.rsplit('.').take(2).map(String::from).collect())
    }
    a.starts_with("https://") && site(a).is_some() && site(a) == site(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const H2: &str = "2222222222222222222222222222222222222222222222222222222222222222";

    #[test]
    fn globbing() {
        assert!(glob("ubuntu-*-live-server-amd64.iso", "ubuntu-26.04.1-live-server-amd64.iso"));
        assert!(!glob("ubuntu-*-live-server-amd64.iso", "ubuntu-26.04.1-desktop-amd64.iso"));
        assert!(glob("archlinux-x86_64.iso", "archlinux-x86_64.iso"));
        assert!(!glob("archlinux-x86_64.iso", "archlinux-2026.12.01-x86_64.iso"));
        assert!(glob("Rocky-10.*-x86_64-minimal.iso", "Rocky-10.1-x86_64-minimal.iso"));
        assert!(glob("Rocky-10.*-x86_64-minimal.iso", "Rocky-10.3-20261113.0-x86_64-minimal.iso"));
        assert!(glob("kali-linux-*-installer-amd64.iso", "kali-linux-2026.4a-installer-amd64.iso"));
        // Found by the live check: these picked the wrong image before.
        assert!(!glob("debian-*-amd64-netinst.iso", "debian-mac-13.8.0-amd64-netinst.iso"));
        assert!(glob("debian-*-amd64-netinst.iso", "debian-13.8.0-amd64-netinst.iso"));
        assert!(!glob("proxmox-ve_*.iso", "proxmox-ve_9.3-1-arm64.iso"));
        assert!(glob("proxmox-ve_*.iso", "proxmox-ve_9.3-1.iso"));
        assert!(!glob("ubuntu-*-live-server-amd64.iso", "ubuntu-28.04-rc1-live-server-amd64.iso"));
    }

    #[test]
    fn checksum_lists_pick_the_newest_match() {
        let l = format!("{H1} *ubuntu-24.04.9-live-server-amd64.iso\n{H2} *ubuntu-24.04.10-live-server-amd64.iso\n{H1} *ubuntu-24.04.10-desktop-amd64.iso\n");
        assert_eq!(pick_sums(&l, "ubuntu-*-live-server-amd64.iso"), Some(("ubuntu-24.04.10-live-server-amd64.iso".into(), H2.into())));
        let bsd = format!("# comment\nSHA256 (Rocky-10.1-x86_64-minimal.iso) = {H1}\nSHA256 (Rocky-10.1-x86_64-dvd.iso) = {H2}\n");
        assert_eq!(pick_bsd(&bsd, "Rocky-10.*-x86_64-minimal.iso"), Some(("Rocky-10.1-x86_64-minimal.iso".into(), H1.into())));
        assert_eq!(single_hash(&format!("{H2}  openSUSE-Tumbleweed-DVD-x86_64-Snapshot.iso")), Some(H2.into()));
        assert_eq!(pick_sums("not a list", "x*"), None);
    }

    #[test]
    fn fedora_alpine_and_folders() {
        let j = format!(
            r#"[{{"version":"44","arch":"x86_64","link":"https://download.fedoraproject.org/a/Fedora-Workstation-Live-44.iso","variant":"Workstation","subvariant":"Workstation","sha256":"{H1}"}},
               {{"version":"45","arch":"x86_64","link":"https://download.fedoraproject.org/a/Fedora-Workstation-Live-45.iso","variant":"Workstation","subvariant":"Workstation","sha256":"{H2}"}},
               {{"version":"45 Beta","arch":"x86_64","link":"https://x/beta.iso","variant":"Workstation","sha256":"{H1}"}},
               {{"version":"45","arch":"aarch64","link":"https://x/arm.iso","variant":"Workstation","sha256":"{H1}"}}]"#
        );
        let i = pick_fedora(&j, "Workstation").unwrap();
        assert_eq!((i.name.as_str(), i.sha256.as_str()), ("Fedora-Workstation-Live-45.iso", H2));
        let y = format!("---\n-\n  title: \"Extended\"\n  flavor: alpine-extended\n  iso: alpine-extended-3.23.0-x86_64.iso\n  sha256: {H1}\n-\n  flavor: alpine-standard\n  iso: alpine-standard-3.23.0-x86_64.iso\n  sha256: {H2}\n");
        assert_eq!(pick_alpine(&y, "alpine-standard"), Some(("alpine-standard-3.23.0-x86_64.iso".into(), H2.into())));
        let html = r#"<a href="../">..</a><a href="21.3/">21.3/</a><a href="22.2/">22.2/</a><a href="22.10/">22.10/</a><a href="beta/">beta/</a>"#;
        assert_eq!(newest_folder(html).as_deref(), Some("22.10"));
    }

    #[test]
    fn resolving_tries_the_newest_lts_first_and_builds_addresses() {
        // Newer releases missing: it falls back to 24.04, whose real list carries Ubuntu's signature.
        let get = |u: &str| -> Result<String, String> {
            if u.contains("/28.04/") || u.contains("/26.04/") {
                Err("404".into())
            } else if u.ends_with("/24.04/SHA256SUMS") {
                Ok(include_str!("../tests/data/ubuntu-24.04-SHA256SUMS").into())
            } else if u.ends_with("/24.04/SHA256SUMS.gpg") {
                Ok(include_str!("../tests/data/ubuntu-24.04-SHA256SUMS.gpg").into())
            } else {
                Err("no".into())
            }
        };
        if std::process::Command::new("gpgv").arg("--version").output().is_ok() {
            let i = resolve_with(&find("ubuntu-server").unwrap().source, &get).unwrap();
            assert!(i.url.starts_with("https://releases.ubuntu.com/24.04/ubuntu-24.04") && i.url.ends_with("-live-server-amd64.iso"), "{}", i.url);
        }
        assert!(resolve_with(&find("cachyos").unwrap().source, &get).unwrap_err().contains("cachyos.org"));
        let get = |u: &str| -> Result<String, String> { if u.ends_with("stable/") { Ok(r#"<a href="22.2/">"#.into()) } else { assert_eq!(u, "https://mirrors.edge.kernel.org/linuxmint/stable/22.2/sha256sum.txt"); Ok(format!("{H1} *linuxmint-22.2-cinnamon-64bit.iso")) } };
        assert_eq!(resolve_with(&find("mint").unwrap().source, &get).unwrap().url, "https://mirrors.edge.kernel.org/linuxmint/stable/22.2/linuxmint-22.2-cinnamon-64bit.iso");
    }

    #[test]
    fn every_entry_is_https_and_unique() {
        let mut ids = std::collections::HashSet::new();
        for o in LIST {
            assert!(ids.insert(o.id), "{}", o.id);
            fn urls(s: &Source, out: &mut Vec<&'static str>) {
                match s {
                    Source::Sums { list, .. } | Source::BsdSums { list, .. } => out.push(list),
                    Source::Single { image, sum } => out.extend([*image, *sum]),
                    Source::Versioned { base, .. } => out.push(base),
                    Source::Page { url } => out.push(url),
                    Source::FirstOf(v) => v.iter().for_each(|x| urls(x, out)),
                    Source::Fedora { .. } | Source::Alpine { .. } => {}
                }
            }
            let mut u = Vec::new();
            urls(&o.source, &mut u);
            assert!(u.iter().all(|x| x.starts_with("https://")), "{}", o.id);
        }
        assert!(find("ubuntu-server").unwrap().autoinstall);
        assert!(same_site("https://download.fedoraproject.org/x.iso", "https://fedoraproject.org/releases.json"));
        assert!(!same_site("https://evil.example/x.iso", "https://fedoraproject.org/releases.json"));
    }

    #[test]
    fn ubuntu_lists_must_carry_ubuntus_signature() {
        let home = std::env::temp_dir().join(format!("fb-sig-{}", std::process::id()));
        std::env::set_var("XDG_CACHE_HOME", &home);
        let sums = include_str!("../tests/data/ubuntu-24.04-SHA256SUMS");
        let sig = include_str!("../tests/data/ubuntu-24.04-SHA256SUMS.gpg");
        if std::process::Command::new("gpgv").arg("--version").output().is_err() {
            return;
        }
        assert!(verify_ubuntu(sums, sig).is_ok(), "the real, signed list checks out");
        let tampered = sums.replacen('a', "b", 1);
        assert!(verify_ubuntu(&tampered, sig).is_err(), "a changed list is refused");
        assert!(verify_ubuntu(sums, "-----BEGIN PGP SIGNATURE-----\nnonsense\n-----END PGP SIGNATURE-----\n").is_err());
        // Resolving an Ubuntu source fetches and checks the signature too.
        let get = |u: &str| -> Result<String, String> {
            if u.ends_with(".gpg") { Ok(sig.to_string()) } else { Ok(tampered.clone()) }
        };
        assert!(resolve_with(&Source::Sums { list: "https://releases.ubuntu.com/24.04/SHA256SUMS", pattern: "ubuntu-*-live-server-amd64.iso" }, &get).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Asks the real sites (run by hand or in the overnight test: `cargo test -- --ignored`).
    #[test]
    #[ignore = "uses the internet"]
    fn live_catalogue_resolves() {
        let mut bad = Vec::new();
        for o in LIST.iter().filter(|o| !matches!(o.source, Source::Page { .. })) {
            match resolve(o) {
                Ok(i) => println!("{:<16} {} {}", o.id, i.url, &i.sha256[..12]),
                Err(e) => bad.push(format!("{}: {e}", o.id)),
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
