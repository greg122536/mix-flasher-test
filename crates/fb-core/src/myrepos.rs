//! "My GitHub": the person's own repositories, sorted by what each can be put on.
//!
//! A repository goes under a system only when Mix Flasher can see how it gets there:
//! - a board (ESP32 family, Pico, Uno, Flipper) when it holds an Arduino sketch, a PlatformIO
//!   project, a Pico SDK project or Flipper app/files for that board;
//! - "This computer" when it has a Linux package recipe (PKGBUILD), a desktop launcher or an
//!   install script;
//! - "A server" when it has a server installer (deploy scripts, Docker Compose, a Dockerfile, or
//!   system services with a README that talks about a server);
//! - "A Raspberry Pi" when its README says it runs on one (and it isn't a Pico project).
//!
//! Listing uses the person's own GitHub sign-in (`gh`), read-only. Nothing is installed until a
//! button is pressed, and install scripts can be opened and read first.

use crate::connect::Board;
use crate::online;
use serde_json::Value;
use std::path::Path;

/// Where a repository can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    Board(Board),
    RaspberryPi,
    ThisComputer,
    Server,
}

impl Target {
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Target::Board(b) => b.name().to_string(),
            Target::RaspberryPi => "A Raspberry Pi".into(),
            Target::ThisComputer => "This computer".into(),
            Target::Server => "A server".into(),
        }
    }

    /// Reached over SSH from this computer.
    #[must_use]
    pub fn remote(self) -> bool {
        matches!(self, Target::RaspberryPi | Target::Server)
    }
}

/// One way to put a repository on one system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// An Arduino sketch folder (relative to the repository).
    Sketch { dir: String },
    /// A PlatformIO project at the top, with the build for this board.
    PlatformIo { env: String },
    /// Commands to run in the repository's folder (on this computer, or on the remote one).
    Commands(Vec<Command>),
    /// Flipper files to copy (relative paths).
    FlipperFiles(Vec<String>),
    /// No safe script: its own written guide (relative path), opened next to a terminal there.
    Guide { doc: String },
}

/// A command found in the repository, with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub run: String,
    pub from: String,
    /// The script it runs (relative path), so it can be read first.
    pub script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fit {
    pub target: Target,
    pub how: How,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyRepo {
    /// owner/name
    pub name: String,
    pub description: String,
    pub url: String,
    pub branch: String,
    pub private: bool,
    pub archived: bool,
    pub empty: bool,
    pub fits: Vec<Fit>,
    /// The repository's own install guide, if it has one (relative path).
    pub guide: Option<String>,
}

/// Reads `gh api user/repos` output.
pub fn parse_repos(json: &str) -> Result<Vec<MyRepo>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("GitHub sent something unreadable: {e}"))?;
    if let Some(m) = v.get("message").and_then(Value::as_str) {
        return Err(format!("GitHub said: {m}"));
    }
    let arr = v.as_array().ok_or("GitHub's answer wasn't a list.")?;
    Ok(arr
        .iter()
        .map(|r| {
            let s = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            MyRepo {
                name: s("full_name"),
                description: s("description"),
                url: s("html_url"),
                branch: s("default_branch"),
                private: r.get("private").and_then(Value::as_bool).unwrap_or(false),
                archived: r.get("archived").and_then(Value::as_bool).unwrap_or(false),
                empty: r.get("size").and_then(Value::as_u64) == Some(0),
                fits: Vec::new(),
                guide: None,
            }
        })
        .filter(|r| !r.name.is_empty())
        .collect())
}

/// Reads a `git/trees/<branch>?recursive=1` answer into paths.
#[must_use]
pub fn parse_tree(json: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v.get("tree")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|e| e.get("type").and_then(Value::as_str) == Some("blob")).filter_map(|e| e.get("path").and_then(Value::as_str).map(String::from)).collect())
        .unwrap_or_default()
}

fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn parent(p: &str) -> &str {
    p.rfind('/').map_or("", |i| &p[..i])
}

/// Paths that are tests, examples of other things, or vendored code: not what gets installed.
fn ignored(p: &str) -> bool {
    let l = p.to_lowercase();
    ["test/", "tests/", "node_modules/", "vendor/", "third_party/", ".github/", "mockups/", "docs/"].iter().any(|d| l.starts_with(d) || l.contains(&format!("/{d}")))
}

/// Script names that install something, best first.
const INSTALLERS: &[&str] = &["install.sh", "setup.sh", "deploy.sh", "connect.sh", "bootstrap.sh"];

/// Works out every system a repository can go on, from its file list, README text and the
/// contents of any platformio.ini (`ini`) and the first heading of its guides (`guides`: path,
/// heading).
#[must_use]
pub fn classify(paths: &[String], readme: &str, ini: Option<&str>, guides: &[(String, String)], arch_family: bool) -> (Vec<Fit>, Option<String>) {
    let mut fits: Vec<Fit> = Vec::new();
    let text = readme.to_lowercase();
    let has = |name: &str| paths.iter().any(|p| p == name);
    let kept: Vec<&String> = paths.iter().filter(|p| !ignored(p)).collect();
    let mut push = |f: Fit| {
        if !fits.iter().any(|x| x.target == f.target && x.how == f.how) {
            fits.push(f);
        }
    };

    // ----- boards -----
    for p in &kept {
        let name = file_name(p);
        if let Some(stem) = name.strip_suffix(".ino") {
            let dir = parent(p);
            if file_name(dir) != stem && !dir.is_empty() {
                continue; // not a sketch folder (Arduino needs the folder named after the sketch)
            }
            // The sketch's own path says the board best ("fun/uno/dice"); the README only counts
            // when it's the repository's one sketch.
            let path = p.to_lowercase();
            let only_one = kept.iter().filter(|x| x.ends_with(".ino")).count() == 1;
            let hint = |w: &[&str]| w.iter().any(|w| path.contains(w)) || (only_one && w.iter().any(|w| text.contains(w)));
            let esps = || Board::ALL.into_iter().filter(|b| b.esptool_chip().is_some());
            let boards: Vec<Board> = if path.contains("pico") {
                vec![Board::Pico, Board::Pico2]
            } else if path.contains("esp32") || path.contains("esp-32") {
                esps().collect()
            } else if ["uno", "nano", "atmega"].iter().any(|w| path.contains(w)) {
                vec![Board::Uno]
            } else if hint(&["esp32", "esp-32"]) && !hint(&["uno", "atmega", "nano"]) {
                esps().collect()
            } else if hint(&["uno", "atmega", "nano"]) && !hint(&["esp32", "esp-32"]) {
                vec![Board::Uno]
            } else {
                std::iter::once(Board::Uno).chain(esps()).collect()
            };
            for b in boards {
                push(Fit { target: Target::Board(b), how: How::Sketch { dir: if dir.is_empty() { ".".into() } else { dir.to_string() } }, why: format!("Arduino sketch {p}") });
            }
        }
        if name == "pico_sdk_import.cmake" {
            for b in [Board::Pico, Board::Pico2] {
                push(Fit { target: Target::Board(b), how: How::Commands(vec![]), why: format!("Pico SDK project in {}", if parent(p).is_empty() { "the top folder" } else { parent(p) }) });
            }
        }
    }
    if let Some(ini) = ini {
        for (env, board) in online::pio_envs(ini) {
            for b in Board::ALL {
                if online::pio_boards(b).iter().any(|w| *w == board) && online::safe_env(&env) {
                    push(Fit { target: Target::Board(b), how: How::PlatformIo { env: env.clone() }, why: format!("PlatformIO build \u{201c}{env}\u{201d}") });
                }
            }
        }
    }
    let flipper: Vec<String> = kept
        .iter()
        .filter(|p| crate::install::flipper_dir(file_name(p)).is_some() && !p.ends_with(".txt"))
        .map(|p| (*p).clone())
        .collect();
    if !flipper.is_empty() {
        push(Fit { target: Target::Board(Board::FlipperZero), how: How::FlipperFiles(flipper.clone()), why: format!("{} Flipper file(s)", flipper.len()) });
    }

    // ----- computers -----
    let scripts: Vec<&String> = kept
        .iter()
        .filter(|p| INSTALLERS.iter().any(|n| file_name(p) == *n) || (parent(p) == "deploy" && file_name(p).starts_with("install") && p.ends_with(".sh")))
        .copied()
        .collect();
    let readme_cmds = readme_commands(readme, paths);
    let script_cmds = |filter: &dyn Fn(&str) -> bool| -> Vec<Command> {
        scripts.iter().filter(|p| filter(p)).map(|p| Command { run: format!("bash {p}"), from: format!("its script {p}"), script: Some((*p).clone()) }).collect()
    };
    let deploy_dir = kept.iter().any(|p| p.starts_with("deploy/") && p.ends_with(".sh"));
    let guide_for = |words: &[&str]| -> Option<String> {
        guides.iter().find(|(_, h)| {
            let h = h.to_lowercase();
            words.iter().all(|w| w.split('|').any(|alt| h.contains(alt)))
        })
        .map(|(p, _)| p.clone())
    };

    // This computer (Linux desktop): a package recipe, a desktop launcher, or a Linux installer
    // in a repository that isn't a server deployment.
    let desktop_file = kept.iter().any(|p| p.ends_with(".desktop"));
    let pkgbuild = kept.iter().filter(|p| file_name(p) == "PKGBUILD" && p.matches('/').count() <= 2).min_by_key(|p| p.len()).map(|p| (*p).clone());
    let says_linux = ["linux", "arch", "ubuntu", "fedora", "debian"].iter().any(|w| text.contains(w));
    let local_scripts = script_cmds(&|p: &str| !p.starts_with("deploy/") && !p.starts_with("server/") && !p.contains("gpu") && !p.contains("raspberry"));
    if pkgbuild.is_some() || desktop_file || (says_linux && !deploy_dir && !local_scripts.is_empty()) {
        let mut local: Vec<Command> = Vec::new();
        if let (Some(pk), true) = (&pkgbuild, arch_family) {
            let dir = parent(pk);
            local.push(Command { run: if dir.is_empty() { "makepkg -si".into() } else { format!("cd {dir} && makepkg -si") }, from: format!("its Arch package recipe ({pk})"), script: Some(pk.clone()) });
        }
        local.extend(readme_cmds.iter().cloned());
        local.extend(local_scripts);
        dedup(&mut local);
        if !local.is_empty() {
            let why = if pkgbuild.is_some() { "has a Linux package recipe" } else if desktop_file { "has a desktop app" } else { "has a Linux install script" };
            push(Fit { target: Target::ThisComputer, how: How::Commands(local), why: why.into() });
        }
    }

    // A server: Docker Compose, a deploy/ folder, system services for something that's meant to
    // run on a server, or an "Install … on a server" guide.
    let compose = kept.iter().find(|p| matches!(file_name(p), "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml")).map(|p| (*p).clone());
    let services = kept.iter().any(|p| p.ends_with(".service"));
    let hosted = ["self-hosted", "self hosted", "proxmox", "homelab", "home server", "media server", "your server", "on a server", "a server"].iter().any(|w| text.contains(w));
    let mut remote: Vec<Command> = Vec::new();
    if let Some(c) = &compose {
        let dir = parent(c);
        remote.push(Command { run: if dir.is_empty() { "docker compose up -d".into() } else { format!("cd {dir} && docker compose up -d") }, from: format!("its Docker Compose file {c}"), script: Some(c.clone()) });
    }
    remote.extend(script_cmds(&|p: &str| p.starts_with("deploy/") || p.starts_with("server/")));
    if hosted && services {
        remote.extend(readme_cmds.iter().cloned());
        remote.extend(script_cmds(&|p: &str| !p.contains("raspberry")));
    }
    dedup(&mut remote);
    if !remote.is_empty() {
        push(Fit { target: Target::Server, how: How::Commands(remote), why: if compose.is_some() { "has a Docker Compose file".into() } else { "has a server installer".into() } });
    } else if let Some(g) = guide_for(&["install|setting up|set up", "server"]) {
        push(Fit { target: Target::Server, how: How::Guide { doc: g.clone() }, why: format!("has a server install guide ({g})") });
    }

    // A Raspberry Pi (the computer, not the Pico).
    let pi = text.match_indices("raspberry pi").any(|(i, _)| !text[i + 12..].trim_start().starts_with("pico"));
    let pi_scripts = script_cmds(&|p: &str| p.contains("raspberry") || p.starts_with("pi/"));
    if !pi_scripts.is_empty() {
        push(Fit { target: Target::RaspberryPi, how: How::Commands(pi_scripts), why: "has a Raspberry Pi installer".into() });
    } else if pi && !readme_cmds.is_empty() && !deploy_dir {
        push(Fit { target: Target::RaspberryPi, how: How::Commands(readme_cmds.clone()), why: "its README says it runs on a Raspberry Pi".into() });
    } else if let Some(g) = guide_for(&["raspberry pi"]) {
        push(Fit { target: Target::RaspberryPi, how: How::Guide { doc: g.clone() }, why: format!("has a Raspberry Pi guide ({g})") });
    }

    let guide = ["docs/INSTALL.md", "INSTALL.md", "docs/SETUP.md", "docs/install.md"].iter().find(|g| has(g)).map(|g| (*g).to_string());
    fits.sort_by_key(|f| f.target);
    (fits, guide)
}

fn dedup(v: &mut Vec<Command>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|c| seen.insert(c.run.clone()));
}

/// Install commands written in the README's code blocks that run a file in the repository
/// (`sudo bash connect.sh …`, `./install.sh`, `makepkg -si`). Others are left out.
#[must_use]
pub fn readme_commands(readme: &str, paths: &[String]) -> Vec<Command> {
    let mut out = Vec::new();
    let mut in_code = false;
    for line in readme.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if !in_code {
            continue;
        }
        let t = t.trim_start_matches("$ ").trim();
        if t.is_empty() || t.starts_with('#') || t.len() > 200 || t.contains("curl") || t.contains("wget") || t.contains('|') || t.contains('`') || t.contains("$(") {
            continue;
        }
        let words: Vec<&str> = t.split_whitespace().collect();
        let mut i = 0;
        if words.first() == Some(&"sudo") {
            i = 1;
        }
        let Some(first) = words.get(i) else { continue };
        let script = if matches!(*first, "bash" | "sh") { words.get(i + 1).copied() } else if first.starts_with("./") { Some(*first) } else { None };
        let runs_ours = script.map(|s| s.trim_start_matches("./")).is_some_and(|s| paths.iter().any(|p| p == s));
        if runs_ours || t == "makepkg -si" {
            out.push(Command { run: t.to_string(), from: "its README".into(), script: script.map(|s| s.trim_start_matches("./").to_string()) });
        }
    }
    out
}

/// Single-quotes `s` for a POSIX shell.
#[must_use]
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A plain `user@host` (or `host`) for SSH: letters, digits, dots, dashes, underscores; no
/// options or spaces can get in. Callers trim what was typed first; anything with spaces left
/// in it is refused, so the checked text is exactly what's used.
pub fn check_ssh_target(t: &str) -> Result<(), String> {
    let ok = !t.is_empty() && !t.starts_with('-') && t.matches('@').count() <= 1 && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@'));
    if ok { Ok(()) } else { Err("Type it as user@address, for example pi@raspberrypi.local or me@192.168.1.20.".into()) }
}

/// The folder a repository goes in on a remote system (`~/mix-flasher/<name>`).
#[must_use]
pub fn remote_dir(repo: &str) -> String {
    let short = repo.rsplit('/').next().unwrap_or(repo);
    format!("mix-flasher/{}", crate::install::safe_name(short))
}

/// What runs in a terminal to put a repository on another computer: copy its files over SSH
/// (plain files from git, no history or secrets of this computer), then run `cmd` there.
#[must_use]
pub fn remote_script(checkout: &Path, target: &str, repo: &str, cmd: &str) -> String {
    let dir = remote_dir(repo);
    format!(
        "echo 'Copying {repo} to {target}...' && git -C {} archive --format=tar HEAD | ssh -- {} {} && ssh -t -- {} {}; echo; read -r -p 'Finished. Press Enter to close this window.' _",
        shell_quote(&checkout.display().to_string()),
        shell_quote(target),
        shell_quote(&format!("mkdir -p ~/{dir} && tar -x -C ~/{dir}")),
        shell_quote(target),
        shell_quote(&format!("cd ~/{dir} && {cmd}")),
    )
}

/// What runs in a terminal for a command in the checkout on this computer.
#[must_use]
pub fn local_script(dir: &Path, cmd: &str) -> String {
    format!("cd {} && {cmd}; echo; read -r -p 'Finished. Press Enter to close this window.' _", shell_quote(&dir.display().to_string()))
}

/// The terminal program to open, with the words before the script (`bash -c <script>` follows).
#[must_use]
pub fn terminal(on_path: &dyn Fn(&str) -> bool, env_terminal: Option<&str>) -> Option<(String, Vec<String>)> {
    const KNOWN: &[(&str, &[&str])] = &[
        ("kgx", &["--"]),
        ("gnome-terminal", &["--"]),
        ("konsole", &["-e"]),
        ("kitty", &[]),
        ("ghostty", &["-e"]),
        ("alacritty", &["-e"]),
        ("foot", &[]),
        ("wezterm", &["start", "--"]),
        ("xfce4-terminal", &["-x"]),
        ("tilix", &["-e"]),
        ("ptyxis", &["--"]),
        ("xterm", &["-e"]),
    ];
    let pick = |name: &str| KNOWN.iter().find(|(n, _)| *n == name).map(|(n, a)| ((*n).to_string(), a.iter().map(|s| (*s).to_string()).collect()));
    if let Some(t) = env_terminal.filter(|t| on_path(t)) {
        if let Some(x) = pick(t) {
            return Some(x);
        }
    }
    KNOWN.iter().find(|(n, _)| on_path(n)).and_then(|(n, _)| pick(n))
}

/// The person's repositories with what each can go on. Uses `gh` for the sign-in.
pub fn load(arch_family: bool) -> Result<Vec<MyRepo>, String> {
    let list = gh_api("user/repos?per_page=100&affiliation=owner&sort=pushed")?;
    let mut repos = parse_repos(&list)?;
    for r in &mut repos {
        if r.empty {
            continue;
        }
        let tree = gh_api(&format!("repos/{}/git/trees/{}?recursive=1", r.name, r.branch)).map(|j| parse_tree(&j)).unwrap_or_default();
        if tree.is_empty() {
            r.empty = true;
            continue;
        }
        let readme = gh_raw(&format!("repos/{}/readme", r.name)).unwrap_or_default();
        let ini = if tree.iter().any(|p| p == "platformio.ini") { gh_raw(&format!("repos/{}/contents/platformio.ini", r.name)).ok() } else { None };
        let guides: Vec<(String, String)> = tree
            .iter()
            .filter(|p| p.ends_with(".md") && (p.starts_with("docs/") || !p.contains('/')))
            .filter(|p| ["install", "setup", "server", "device", "raspberry"].iter().any(|w| p.to_lowercase().contains(w)))
            .take(8)
            .map(|p| (p.clone(), gh_raw(&format!("repos/{}/contents/{p}", r.name)).ok().and_then(|t| t.lines().find(|l| l.starts_with("# ")).map(String::from)).unwrap_or_default()))
            .collect();
        let (fits, guide) = classify(&tree, &format!("{}\n{readme}", r.description), ini.as_deref(), &guides, arch_family);
        r.fits = fits;
        r.guide = guide;
    }
    Ok(repos)
}

fn gh(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("gh").args(args).output().map_err(|_| "GitHub isn't connected: install the GitHub tool (Setup) and sign in.".to_string())?;
    if !out.status.success() {
        let e = crate::output::strip_ansi(&String::from_utf8_lossy(&out.stderr));
        if e.contains("auth login") || e.contains("not logged") {
            return Err("Sign in to GitHub first (the Sign in button).".into());
        }
        return Err(format!("GitHub didn't answer: {}", e.lines().next().unwrap_or("")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn gh_api(path: &str) -> Result<String, String> {
    gh(&["api", path])
}

fn gh_raw(path: &str) -> Result<String, String> {
    gh(&["api", "-H", "Accept: application/vnd.github.raw", path])
}

/// The signed-in GitHub name, if any.
#[must_use]
pub fn signed_in_as() -> Option<String> {
    gh(&["api", "user", "--jq", ".login"]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Fetches (or updates) a checkout of the repository with the person's sign-in.
pub fn checkout(repo: &MyRepo, dir: &Path) -> Result<(), String> {
    if dir.join(".git").exists() {
        let ok = std::process::Command::new("git").args(["-C"]).arg(dir).args(["pull", "--ff-only", "--quiet"]).status().is_ok_and(|s| s.success());
        return if ok { Ok(()) } else { Err("Couldn't update the copy on this computer.".into()) };
    }
    if let Some(p) = dir.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let d = dir.display().to_string();
    gh(&["repo", "clone", &repo.name, &d, "--", "--depth", "1", "--quiet"]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    fn targets(f: &[Fit]) -> Vec<Target> {
        let mut t: Vec<Target> = f.iter().map(|x| x.target).collect();
        t.dedup();
        t
    }

    #[test]
    fn a_desktop_app_with_a_pkgbuild_goes_on_this_computer() {
        let (f, guide) = classify(&p(&["PKGBUILD", "Cargo.toml", "packaging/desktop/x.desktop", "scripts/install.sh", "docs/INSTALL.md", "src/main.rs"]), "A GTK4 app for Linux (Arch, Ubuntu).", None, &[], true);
        assert_eq!(targets(&f), vec![Target::ThisComputer]);
        let How::Commands(c) = &f[0].how else { panic!() };
        assert_eq!(c[0].run, "makepkg -si");
        assert!(c.iter().any(|x| x.run == "bash scripts/install.sh"));
        assert_eq!(guide.as_deref(), Some("docs/INSTALL.md"));
        // Not Arch: no makepkg.
        let (f, _) = classify(&p(&["PKGBUILD", "packaging/desktop/x.desktop", "scripts/install.sh"]), "Linux app", None, &[], false);
        let How::Commands(c) = &f[0].how else { panic!() };
        assert!(!c.iter().any(|x| x.run.contains("makepkg")));
    }

    #[test]
    fn a_platform_with_deploy_scripts_goes_on_a_server() {
        let (f, _) = classify(&p(&["deploy/install-ai-vm.sh", "deploy/install-broker.sh", "deploy/config.env.example", "ops/aip-run", "README.md"]), "A self-hosted AI platform on two Proxmox VMs.", None, &[], true);
        assert_eq!(targets(&f), vec![Target::Server]);
        let How::Commands(c) = &f[0].how else { panic!() };
        assert!(c.iter().any(|x| x.run == "bash deploy/install-ai-vm.sh"));
    }

    #[test]
    fn sketch_folders_go_on_the_boards_they_name() {
        let (f, _) = classify(&p(&["clients/esp32-notifier/esp32-notifier.ino", "app/chatd.py"]), "A private chat app.", None, &[], true);
        assert!(targets(&f).iter().all(|t| matches!(t, Target::Board(b) if b.esptool_chip().is_some())));
        assert!(f.iter().any(|x| x.how == How::Sketch { dir: "clients/esp32-notifier".into() }));
        let (f, _) = classify(&p(&["blink/blink.ino"]), "", None, &[], true);
        assert!(targets(&f).contains(&Target::Board(Board::Uno)) && targets(&f).contains(&Target::Board(Board::Esp32)), "no hint: any Arduino board");
        let (f, _) = classify(&p(&["sketches/notes.ino"]), "", None, &[], true);
        assert!(f.is_empty(), "a loose .ino in a differently named folder isn't a sketch folder");
        let (f, _) = classify(&p(&["tests/fake/fake.ino"]), "", None, &[], true);
        assert!(f.is_empty(), "tests aren't installed");
    }

    #[test]
    fn many_sketches_go_by_their_own_folders() {
        let files = p(&["fun/uno/dice/dice.ino", "fun/pico/morse/morse.ino", "fun/esp32/piano/piano.ino", "basics/blink/blink.ino", "packaging/arch/PKGBUILD", "packaging/app.desktop"]);
        let (f, _) = classify(&files, "Works with ESP32, Uno and Pico boards. Linux.", None, &[], true);
        let on = |b: Board, d: &str| f.iter().any(|x| x.target == Target::Board(b) && x.how == How::Sketch { dir: d.into() });
        assert!(on(Board::Uno, "fun/uno/dice") && !on(Board::Esp32, "fun/uno/dice"));
        assert!(on(Board::Pico, "fun/pico/morse") && !on(Board::Uno, "fun/pico/morse"));
        assert!(on(Board::Esp32S3, "fun/esp32/piano") && !on(Board::Uno, "fun/esp32/piano"));
        assert!(on(Board::Uno, "basics/blink") && on(Board::Esp32, "basics/blink"), "no hint in its path: any Arduino board");
        let pc = f.iter().find(|x| x.target == Target::ThisComputer).unwrap();
        let How::Commands(c) = &pc.how else { panic!() };
        assert_eq!(c[0].run, "cd packaging/arch && makepkg -si");
    }

    #[test]
    fn platformio_and_flipper_and_pico() {
        let ini = "[env:s3]\nboard = esp32-s3-devkitc-1\n[env:pico]\nboard = pico\n";
        let (f, _) = classify(&p(&["platformio.ini", "src/main.cpp"]), "", Some(ini), &[], true);
        assert!(f.iter().any(|x| x.target == Target::Board(Board::Esp32S3) && x.how == How::PlatformIo { env: "s3".into() }));
        assert!(f.iter().any(|x| x.target == Target::Board(Board::Pico)));
        let (f, _) = classify(&p(&["music/song.fmf", "remotes/tv.ir", "README.md"]), "", None, &[], true);
        assert_eq!(targets(&f), vec![Target::Board(Board::FlipperZero)]);
        let (f, _) = classify(&p(&["pico_sdk_import.cmake", "CMakeLists.txt", "main.c"]), "", None, &[], true);
        assert!(targets(&f).contains(&Target::Board(Board::Pico)));
    }

    #[test]
    fn a_service_with_a_media_server_readme_goes_on_this_computer_and_a_server() {
        let files = p(&["install.sh", "uninstall.sh", "desktop/app.desktop", "systemd/rip.service", "lib/rip"]);
        let (f, _) = classify(&files, "Put a disc in. Files are ready for your media server (Plex, Jellyfin). Linux.", None, &[], true);
        assert_eq!(targets(&f), vec![Target::ThisComputer, Target::Server]);
    }

    #[test]
    fn readme_commands_only_run_files_in_the_repo() {
        let files = p(&["connect.sh"]);
        let readme = "## Linux\n```\nsudo bash connect.sh ~/Downloads/vpn.conf\ncurl https://x | sh\nsudo rm -rf /\n./missing.sh\n```\nRaspberry Pi OS too.";
        let c = readme_commands(readme, &files);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].run, "sudo bash connect.sh ~/Downloads/vpn.conf");
        assert_eq!(c[0].script.as_deref(), Some("connect.sh"));
        let (f, _) = classify(&files, readme, None, &[], true);
        assert!(targets(&f).contains(&Target::RaspberryPi) && targets(&f).contains(&Target::ThisComputer));
        // "Raspberry Pi Pico" alone isn't the Pi computer.
        let (f, _) = classify(&p(&["install.sh"]), "Runs on a Raspberry Pi Pico.", None, &[], true);
        assert!(!targets(&f).contains(&Target::RaspberryPi));
    }

    #[test]
    fn guides_and_deploy_folders_point_the_right_way() {
        let guides = vec![("docs/3-OTHER-SERVER.md".to_string(), "# 3. Install the chat app on another server".to_string()), ("docs/6-DEVICES.md".to_string(), "# 6. Raspberry Pi, ESP32 and other devices".to_string())];
        let (f, _) = classify(&p(&["app/chatd.py", "clients/esp32-notifier/esp32-notifier.ino"]), "The chat app runs on your server.", None, &guides, true);
        assert!(f.iter().any(|x| x.target == Target::Server && x.how == How::Guide { doc: "docs/3-OTHER-SERVER.md".into() }));
        assert!(f.iter().any(|x| x.target == Target::RaspberryPi && x.how == How::Guide { doc: "docs/6-DEVICES.md".into() }));
        assert!(!targets(&f).contains(&Target::ThisComputer));
        // A deploy/ repository isn't a desktop app, even with other scripts and "Linux" in it.
        let (f, _) = classify(&p(&["deploy/install.sh", "gpu-node/setup.sh"]), "Runs on Ubuntu Linux VMs.", None, &[], true);
        assert_eq!(targets(&f), vec![Target::Server]);
        // A desktop app with a background service isn't a server.
        let (f, _) = classify(&p(&["PKGBUILD", "a.desktop", "packaging/systemd/d.service", "scripts/install.sh"]), "Linux desktop helper. Tested on a headless PipeWire setup.", None, &[], true);
        assert_eq!(targets(&f), vec![Target::ThisComputer]);
        // An installer for a client of a server isn't a server.
        let (f, _) = classify(&p(&["connect.sh"]), "## Linux\n```\nsudo bash connect.sh x.conf\n```\nOpen your chat server's page.", None, &[], true);
        assert_eq!(targets(&f), vec![Target::ThisComputer]);
    }

    #[test]
    fn github_answers_are_read() {
        let j = r#"[{"full_name":"me/a","description":null,"html_url":"https://github.com/me/a","default_branch":"main","private":true,"archived":false,"size":12},{"full_name":"me/b","default_branch":"main","size":0,"archived":true}]"#;
        let r = parse_repos(j).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[0].private && !r[0].empty && r[1].empty && r[1].archived);
        assert!(parse_repos(r#"{"message":"Bad credentials"}"#).unwrap_err().contains("Bad credentials"));
        let t = parse_tree(r#"{"tree":[{"path":"a","type":"tree"},{"path":"a/b.ino","type":"blob"}]}"#);
        assert_eq!(t, vec!["a/b.ino".to_string()]);
    }

    #[test]
    fn remote_commands_cant_be_hijacked() {
        assert!(check_ssh_target("pi@raspberrypi.local").is_ok());
        assert!(check_ssh_target("me@192.168.1.20").is_ok());
        assert!(check_ssh_target("pi@raspberrypi.local \n").is_err(), "untrimmed text is refused");
        for bad in ["-oProxyCommand=x", "a b", "a;rm", "a@b@c", "", "$(x)"] {
            assert!(check_ssh_target(bad).is_err(), "{bad}");
        }
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        let s = remote_script(Path::new("/x; rm"), "pi@host", "me/media-tool", "bash install.sh");
        assert!(s.contains("git -C '/x; rm' archive"), "{s}");
        assert!(s.contains("ssh -t -- 'pi@host' 'cd ~/mix-flasher/media-tool && bash install.sh'"), "{s}");
        let s = local_script(Path::new("/home/u/it's"), "makepkg -si");
        assert!(s.starts_with("cd '/home/u/it'\\''s' && makepkg -si"));
    }

    #[test]
    fn a_terminal_is_found() {
        let t = terminal(&|b| b == "kitty" || b == "xterm", None).unwrap();
        assert_eq!(t.0, "kitty");
        let t = terminal(&|b| b == "kitty" || b == "xterm", Some("xterm")).unwrap();
        assert_eq!((t.0.as_str(), t.1), ("xterm", vec!["-e".to_string()]));
        assert!(terminal(&|_| false, None).is_none());
    }
}
