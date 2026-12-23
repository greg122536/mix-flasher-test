//! Searching GitHub, GitLab and Codeberg for projects, and working out how to install one.
//!
//! Found projects aren't checked by Mix Flasher the way catalogue entries are, so the person is
//! told where one comes from and asked once before it's used. Builds of found source projects
//! run inside a container (Podman), because a PlatformIO project can run its own scripts.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::connect::Board;
use crate::install::{self, Dirs, Op, Until};
use crate::connect::Highlight;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    GitHub,
    GitLab,
    Codeberg,
}

impl Site {
    pub const ALL: [Site; 3] = [Site::GitHub, Site::GitLab, Site::Codeberg];
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Site::GitHub => "GitHub",
            Site::GitLab => "GitLab",
            Site::Codeberg => "Codeberg",
        }
    }
}

/// A project found online.
#[derive(Debug, Clone, PartialEq)]
pub struct Repo {
    pub site: Site,
    /// owner/name
    pub name: String,
    pub url: String,
    pub description: String,
    pub stars: u64,
    pub topics: Vec<String>,
    pub licence: Option<String>,
    pub updated: String,
    pub branch: String,
    /// GitLab's numeric project id (its API uses it).
    pub id: Option<u64>,
    /// Boards it looks like it's for.
    pub boards: Vec<Board>,
    /// The person's own repository (from My GitHub): fetched with their sign-in.
    pub mine: bool,
}

/// Percent-encodes a query for a URL.
#[must_use]
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The word added to a search so results are for this board.
#[must_use]
pub fn board_word(board: Board) -> &'static str {
    match board {
        Board::Esp32 | Board::Esp32S3 | Board::Esp32C3 | Board::Esp32C6 | Board::Esp32C5 => "esp32",
        Board::Pico => "rp2040",
        Board::Pico2 => "rp2350",
        Board::Uno => "arduino",
        Board::FlipperZero => "flipper",
    }
}

/// The search address on a site.
#[must_use]
pub fn search_url(site: Site, query: &str, board: Option<Board>) -> String {
    let q = match board {
        Some(b) => format!("{query} {}", board_word(b)),
        None => query.to_string(),
    };
    let q = encode(q.trim());
    match site {
        Site::GitHub => format!("https://api.github.com/search/repositories?q={q}&sort=stars&per_page=30"),
        Site::GitLab => format!("https://gitlab.com/api/v4/projects?search={q}&order_by=star_count&sort=desc&per_page=30"),
        Site::Codeberg => format!("https://codeberg.org/api/v1/repos/search?q={q}&sort=stars&order=desc&limit=30"),
    }
}

/// Which boards a project looks like it's for, from its name, description and topics.
#[must_use]
pub fn guess_boards(text: &str) -> Vec<Board> {
    let t = text.to_lowercase().replace('_', "-");
    let has = |w: &str| t.contains(w);
    let mut out = Vec::new();
    let mut push = |b: Board| {
        if !out.contains(&b) {
            out.push(b);
        }
    };
    if has("esp32-s3") || has("esp32s3") {
        push(Board::Esp32S3);
    }
    if has("esp32-c3") || has("esp32c3") {
        push(Board::Esp32C3);
    }
    if has("esp32-c6") || has("esp32c6") {
        push(Board::Esp32C6);
    }
    if has("esp32-c5") || has("esp32c5") {
        push(Board::Esp32C5);
    }
    // Plain "esp32" (not only as part of the names above).
    let plain_esp = t.match_indices("esp32").any(|(i, _)| {
        let next = t[i + 5..].trim_start_matches(['-', '_', ' ']);
        !(next.starts_with("s2") || next.starts_with("s3") || next.starts_with("c3") || next.starts_with("c5") || next.starts_with("c6") || next.starts_with("h2") || next.starts_with("p4"))
    });
    if plain_esp {
        push(Board::Esp32);
    }
    let pico8 = has("pico-8") || has("pico8") || has("pico 8");
    if has("rp2040") || has("raspberry-pi-pico") || has("pi-pico") || has("raspberry pi pico") || has("pico-w") || has("picow") || (!pico8 && (has("pico-sdk") || has("pico sdk"))) {
        push(Board::Pico);
    }
    if has("rp2350") || has("pico2") || has("pico 2") || has("pico-2") {
        push(Board::Pico2);
    }
    if has("arduino uno") || has("arduino-uno") || has("atmega328") || has("uno r3") {
        push(Board::Uno);
    }
    if has("flipper") {
        push(Board::FlipperZero);
    }
    out
}

/// True if a found project suits `board`. Plain "ESP32" projects count for every ESP32 chip,
/// and plain "Arduino" projects for the Uno.
#[must_use]
pub fn suits(r: &Repo, board: Board) -> bool {
    if r.boards.contains(&board) {
        return true;
    }
    let esp = board.esptool_chip().is_some();
    if esp && r.boards.contains(&Board::Esp32) {
        return true;
    }
    board == Board::Uno && r.boards.is_empty() && (r.description.to_lowercase().contains("arduino") || r.topics.iter().any(|t| t == "arduino"))
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn finish(mut r: Repo) -> Repo {
    let text = format!("{} {} {}", r.name, r.description, r.topics.join(" "));
    r.boards = guess_boards(&text);
    r.description = short_description(&r.description);
    r
}

/// A description fit to show: emoji codes like `:rainbow:` dropped, spaces tidied, and at most
/// about 200 characters (some projects put whole files in theirs).
#[must_use]
pub fn short_description(d: &str) -> String {
    const MAX: usize = 200;
    let words: Vec<&str> = d
        .split_whitespace()
        .filter(|w| !(w.len() > 2 && w.starts_with(':') && w.ends_with(':') && w[1..w.len() - 1].chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-')))
        .collect();
    let mut out = String::new();
    for w in words {
        // Very long unbroken runs (addresses, hashes) are cut so they can't stretch the window.
        let w: String = if w.chars().count() > 40 { w.chars().take(40).chain(['\u{2026}']).collect() } else { w.to_string() };
        if out.chars().count() + w.chars().count() + 1 > MAX {
            out.push('\u{2026}');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&w);
    }
    out
}

/// Reads a site's search answer.
pub fn parse_search(site: Site, json: &str) -> Result<Vec<Repo>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("{} sent something unreadable: {e}", site.name()))?;
    if let Some(msg) = v.get("message").and_then(Value::as_str) {
        if v.get("items").is_none() {
            return Err(format!("{} said: {msg}", site.name()));
        }
    }
    let list = match site {
        Site::GitHub => v.get("items"),
        Site::GitLab => Some(&v),
        Site::Codeberg => v.get("data"),
    }
    .and_then(Value::as_array)
    .ok_or_else(|| format!("{} sent an answer Mix Flasher doesn't understand.", site.name()))?;
    Ok(list
        .iter()
        .map(|i| {
            let topics = i
                .get("topics")
                .or_else(|| i.get("tag_list"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            let r = match site {
                Site::GitHub => Repo {
                    site,
                    name: s(i, "full_name"),
                    url: s(i, "html_url"),
                    description: s(i, "description"),
                    stars: i.get("stargazers_count").and_then(Value::as_u64).unwrap_or(0),
                    topics,
                    licence: i.get("license").and_then(|l| l.get("spdx_id")).and_then(Value::as_str).map(String::from),
                    updated: s(i, "pushed_at"),
                    branch: s(i, "default_branch"),
                    id: None,
                    boards: vec![],
                    mine: false,
                },
                Site::GitLab => Repo {
                    site,
                    name: s(i, "path_with_namespace"),
                    url: s(i, "web_url"),
                    description: s(i, "description"),
                    stars: i.get("star_count").and_then(Value::as_u64).unwrap_or(0),
                    topics,
                    licence: None,
                    updated: s(i, "last_activity_at"),
                    branch: s(i, "default_branch"),
                    id: i.get("id").and_then(Value::as_u64),
                    boards: vec![],
                    mine: false,
                },
                Site::Codeberg => Repo {
                    site,
                    name: s(i, "full_name"),
                    url: s(i, "html_url"),
                    description: s(i, "description"),
                    stars: i.get("stars_count").and_then(Value::as_u64).unwrap_or(0),
                    topics,
                    licence: None,
                    updated: s(i, "updated_at"),
                    branch: s(i, "default_branch"),
                    id: None,
                    boards: vec![],
                    mine: false,
                },
            };
            finish(r)
        })
        .collect())
}

/// A file attached to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    /// GitHub publishes a SHA-256 for each release file.
    pub sha256: Option<String>,
}

/// Where a project's latest release is described.
#[must_use]
pub fn release_url(r: &Repo) -> String {
    match r.site {
        Site::GitHub => format!("https://api.github.com/repos/{}/releases/latest", r.name),
        Site::GitLab => format!("https://gitlab.com/api/v4/projects/{}/releases?per_page=1", r.id.unwrap_or(0)),
        Site::Codeberg => format!("https://codeberg.org/api/v1/repos/{}/releases/latest", r.name),
    }
}

/// Reads a release answer into its files.
pub fn parse_release(site: Site, json: &str) -> Vec<Asset> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let rel = match site {
        Site::GitLab => v.as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null),
        _ => v,
    };
    let list = match site {
        Site::GitLab => rel.get("assets").and_then(|a| a.get("links")).and_then(Value::as_array).cloned().unwrap_or_default(),
        _ => rel.get("assets").and_then(Value::as_array).cloned().unwrap_or_default(),
    };
    list.iter()
        .filter_map(|a| {
            let url = a.get("browser_download_url").or_else(|| a.get("direct_asset_url")).or_else(|| a.get("url")).and_then(Value::as_str)?;
            Some(Asset {
                name: s(a, "name"),
                url: url.to_string(),
                size: a.get("size").and_then(Value::as_u64),
                sha256: a.get("digest").and_then(Value::as_str).and_then(|d| d.strip_prefix("sha256:")).map(String::from),
            })
        })
        .filter(|a| release_host_ok(site, &a.url))
        .collect()
}

/// A release file must be hosted by the site the project is on (GitLab release links can point
/// anywhere on the internet, so those are refused).
#[must_use]
pub fn release_host_ok(site: Site, url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') || host.contains(':') {
        return false;
    }
    match site {
        Site::GitHub => matches!(host, "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com"),
        Site::GitLab => host == "gitlab.com",
        Site::Codeberg => host == "codeberg.org",
    }
}

/// The release file that suits `board`, if one clearly does.
#[must_use]
pub fn pick_asset(board: Board, assets: &[Asset]) -> Option<&Asset> {
    let score = |a: &Asset| -> Option<i32> {
        let n = a.name.to_lowercase();
        let ext = n.rsplit_once('.').map_or("", |(_, e)| e);
        let mut sc = 0;
        match board {
            Board::Pico | Board::Pico2 => {
                if ext != "uf2" {
                    return None;
                }
                let two = n.contains("rp2350") || n.contains("pico2") || n.contains("pico_2") || n.contains("pico-2");
                if (board == Board::Pico2) != two {
                    if board == Board::Pico2 || n.contains("rp2350") {
                        return None;
                    }
                    sc -= 1;
                }
                if n.contains("pico_w") || n.contains("picow") || n.contains("pico-w") {
                    sc -= 1; // the Wi-Fi build; offered only if nothing else fits
                }
            }
            Board::Uno => {
                if ext != "hex" {
                    return None;
                }
                if n.contains("mega") || n.contains("nano_every") || n.contains("leonardo") {
                    return None;
                }
            }
            Board::FlipperZero => {
                if ext != "fap" {
                    return None;
                }
            }
            _ => {
                if ext != "bin" {
                    return None;
                }
                let chip = board.esptool_arg().unwrap_or_else(|| "esp32".into());
                let flat = n.replace(['-', '_'], "");
                let others = ["esp32s2", "esp32s3", "esp32c3", "esp32c5", "esp32c6", "esp32h2", "esp32p4", "esp8266"];
                if board == Board::Esp32 {
                    if others.iter().any(|o| flat.contains(o)) {
                        return None;
                    }
                } else if !flat.contains(chip.as_str()) {
                    return None;
                }
                if n.contains("factory") || n.contains("merged") || n.contains("full") || n.contains("combined") {
                    sc += 2;
                }
                if n.contains("ota") || n.contains("update") || n.contains("littlefs") || n.contains("spiffs") || n.contains("bootloader") || n.contains("partition") {
                    return None;
                }
            }
        }
        Some(sc)
    };
    assets.iter().filter_map(|a| score(a).map(|s| (s, a))).max_by_key(|(s, _)| *s).map(|(_, a)| a)
}

/// How a found project will be installed.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// A ready-made file from its latest release.
    Release { repo: Repo, asset: Asset },
    /// A PlatformIO project, built in a container.
    PlatformIo { repo: Repo, env: String },
    /// An Arduino sketch in the repository (folder relative to its root).
    Sketch { repo: Repo, dir: String },
    /// Can't be installed automatically, and why.
    No { repo: Repo, why: String },
}

impl Found {
    #[must_use]
    pub fn repo(&self) -> &Repo {
        match self {
            Found::Release { repo, .. } | Found::PlatformIo { repo, .. } | Found::Sketch { repo, .. } | Found::No { repo, .. } => repo,
        }
    }
    /// A sentence for the page.
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Found::Release { asset, .. } => format!(
                "Ready: Mix Flasher will download {}{}.",
                asset.name,
                if asset.sha256.is_some() { " and check it against the SHA-256 the site publishes" } else { " (the site publishes no checksum)" }
            ),
            Found::PlatformIo { env, .. } => format!("Builds from source (PlatformIO, build \"{env}\") in a sealed container, then writes it."),
            Found::Sketch { dir, .. } if dir.ends_with(".ino") => format!("Builds the Arduino sketch {dir} and writes it. Common libraries it uses are fetched for it; a rare one may need adding by hand."),
            Found::Sketch { dir, .. } => format!("Builds the Arduino sketch in {dir} and writes it. Common libraries it uses are fetched for it; a rare one may need adding by hand."),
            Found::No { why, .. } => format!("Can't be installed automatically: {why}"),
        }
    }
}

/// PlatformIO board names for each board.
pub fn pio_boards(board: Board) -> &'static [&'static str] {
    match board {
        Board::Esp32 => &["esp32dev", "esp32doit-devkit-v1", "nodemcu-32s", "esp-wrover-kit"],
        Board::Esp32S3 => &["esp32-s3-devkitc-1", "esp32-s3-devkitm-1", "esp32s3"],
        Board::Esp32C3 => &["esp32-c3-devkitm-1", "esp32-c3-devkitc-02", "esp32c3"],
        Board::Esp32C6 => &["esp32-c6-devkitc-1", "esp32-c6-devkitm-1", "esp32c6"],
        Board::Esp32C5 => &["esp32-c5-devkitc-1", "esp32c5"],
        Board::Pico => &["pico", "rpipico", "rpipicow"],
        Board::Pico2 => &["rpipico2", "pico2"],
        Board::Uno => &["uno", "arduino_uno"],
        Board::FlipperZero => &[],
    }
}

/// Reads `[env:NAME]` sections and their `board =` lines from a platformio.ini.
#[must_use]
pub fn pio_envs(ini: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for line in ini.lines() {
        let l = line.trim();
        if let Some(name) = l.strip_prefix("[env:").and_then(|x| x.strip_suffix(']')) {
            cur = Some(name.trim().to_string());
            out.push((name.trim().to_string(), String::new()));
        } else if l.starts_with('[') {
            cur = None;
        } else if let (Some(c), Some(v)) = (&cur, l.strip_prefix("board").map(str::trim_start).and_then(|x| x.strip_prefix('='))) {
            if let Some(e) = out.iter_mut().find(|(n, _)| n == c) {
                e.1 = v.trim().to_string();
            }
        }
    }
    out
}

/// A PlatformIO build name is passed into the container: keep it to plain characters.
pub fn safe_env(env: &str) -> bool {
    !env.is_empty() && env.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Looks inside a fetched project for a way to build it for `board`.
#[must_use]
pub fn inspect(repo: Repo, root: &Path, board: Board) -> Found {
    if let Ok(ini) = fs::read_to_string(root.join("platformio.ini")) {
        let envs = pio_envs(&ini);
        let want = pio_boards(board);
        if let Some((env, _)) = envs.iter().find(|(n, b)| safe_env(n) && want.iter().any(|w| b == w)) {
            return Found::PlatformIo { repo, env: env.clone() };
        }
        let list = envs.iter().map(|(n, b)| format!("{n} ({b})")).collect::<Vec<_>>().join(", ");
        return Found::No { repo, why: format!("its PlatformIO builds are for other boards: {list}.") };
    }
    // An Arduino sketch: a folder holding <folder>.ino, at the top or one level down.
    let mut dirs = vec![root.to_path_buf()];
    if let Ok(rd) = fs::read_dir(root) {
        dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    if board == Board::FlipperZero {
        return Found::No { repo, why: "there's no Flipper release file in it.".into() };
    }
    for d in &dirs {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if d.join(format!("{name}.ino")).is_file() {
            let rel = d.strip_prefix(root).map(|p| p.display().to_string()).unwrap_or_default();
            return Found::Sketch { repo, dir: if rel.is_empty() { ".".into() } else { rel } };
        }
    }
    // A loose .ino whose folder has another name: it's built from a copy in a folder of its own.
    // With several, the shortest name is usually the main one.
    let mut loose: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "ino"))
        .collect();
    loose.sort_by_key(|p| (p.components().count(), p.file_name().map(|n| n.len()).unwrap_or(0), p.clone()));
    if let Some(f) = loose.first() {
        let rel = f.strip_prefix(root).map(|p| p.display().to_string()).unwrap_or_default();
        return Found::Sketch { repo, dir: rel };
    }
    Found::No { repo, why: "there's no release file for this board and no PlatformIO project or Arduino sketch to build.".into() }
}

/// The clone address of a found project.
#[must_use]
pub fn clone_url(r: &Repo) -> String {
    match r.site {
        Site::GitHub | Site::GitLab | Site::Codeberg => format!("{}.git", r.url.trim_end_matches('/')),
    }
}

impl Site {
    /// The only web address a project from this site may be fetched from.
    #[must_use]
    pub fn host(self) -> &'static str {
        match self {
            Site::GitHub => "github.com",
            Site::GitLab => "gitlab.com",
            Site::Codeberg => "codeberg.org",
        }
    }
}

/// The `git` words that fetch a project nobody has checked. The address must be plain https on
/// the site it was found on (no `-` options, no other git transports that can run commands), and
/// links inside the project are fetched as plain files, so a project can't point Mix Flasher at
/// your own files (like `~/.ssh`). Submodules (other projects) are never fetched.
pub fn safe_clone_args(r: &Repo, dir: &Path) -> Result<Vec<String>, String> {
    let url = clone_url(r);
    let rest = url.strip_prefix("https://").and_then(|u| u.strip_prefix(r.site.host())).unwrap_or("");
    let path_ok = rest.starts_with('/')
        && rest.len() > 1
        && !rest.contains("..")
        && rest[1..].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'));
    if !path_ok {
        return Err(format!("{} has an unusual address, so Mix Flasher won't fetch it.", r.name));
    }
    Ok([
        "-c", "protocol.allow=never", "-c", "protocol.https.allow=always", "-c", "core.symlinks=false", "-c", "core.hooksPath=/dev/null",
        "clone", "--depth", "1", "--quiet", "--no-recurse-submodules", "--",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .chain([url, dir.display().to_string()])
    .collect())
}

/// Fetches the project: the person's own with `gh` (their sign-in, so private ones work),
/// anything else with plain git.
fn fetch_op(r: &Repo, dir: &Path) -> Op {
    let d = dir.display().to_string();
    if r.mine {
        Op::Run { what: format!("Fetching {}", r.name), program: "gh".into(), args: vec!["repo".into(), "clone".into(), r.name.clone(), d, "--".into(), "--depth".into(), "1".into()], cwd: None }
    } else {
        match safe_clone_args(r, dir) {
            Ok(args) => Op::Run { what: format!("Fetching {}", r.name), program: "git".into(), args, cwd: None },
            Err(e) => Op::Run { what: e, program: "false".into(), args: Vec::new(), cwd: None },
        }
    }
}

/// The work folder for a found project.
#[must_use]
pub fn checkout_dir(dirs: &Dirs, r: &Repo) -> PathBuf {
    dirs.work.join("online").join(format!("{}-{}", r.site.name().to_lowercase(), install::safe_name(&r.name.replace('/', "__"))))
}

/// The steps to install a found project.
pub fn plan(board: Board, found: &Found, dirs: &Dirs) -> Result<Vec<Op>, String> {
    let r = found.repo();
    let trust = Op::Trust {
        text: if r.mine { format!("Put your own project {} on your {}?", r.name, board.name()) } else { format!(
            "{} comes from {} on {} ({} stars, licence {}). Mix Flasher hasn't checked it. Put it on your {}?",
            r.name,
            r.url,
            r.site.name(),
            r.stars,
            r.licence.as_deref().unwrap_or("not stated"),
            board.name()
        ) },
    };
    let mut ops = vec![trust];
    match found {
        Found::No { why, .. } => return Err(format!("{} can't be installed automatically: {why}", r.name)),
        Found::Release { asset, .. } => {
            let to = dirs.cache.join(format!("{}-{}", install::safe_name(&r.name.replace('/', "_")), install::safe_name(&asset.name)));
            ops.push(Op::Download { what: format!("Downloading {}", asset.name), url: asset.url.clone(), sha256: asset.sha256.clone(), size: asset.size, to: to.clone() });
            let ext = asset.name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "fap" => {
                    ops.insert(0, Op::Hands { text: "Turn the Flipper on and plug it in. Close qFlipper if it's open.".into(), highlight: Highlight::Port, until: Until::BoardReady });
                    ops.push(Op::FlipperFileFrom { file: to, dest: format!("/ext/apps/Misc/{}", install::safe_name(&asset.name)) });
                }
                _ => {
                    let item = install::Item::File(to);
                    let mut q = install::Queue::default();
                    q.add(board, item).map_err(|e| e.clone())?;
                    let rest = install::plan(board, &q, dirs, "online")?;
                    ops.extend(rest);
                }
            }
        }
        Found::PlatformIo { env, .. } => {
            let dir = checkout_dir(dirs, r);
            ops.push(Op::NeedTools(if r.mine { vec!["git", "GitHub CLI", "Podman or Docker"] } else { vec!["git", "Podman or Docker"] }));
            ops.push(fetch_op(r, &dir));
            if board != Board::Pico && board != Board::Pico2 {
                ops.insert(1, Op::Hands { text: format!("Plug the {} into this computer.", board.name()), highlight: Highlight::Port, until: Until::BoardReady });
            }
            ops.push(Op::ContainerBuild { dir, env: env.clone() });
        }
        Found::Sketch { dir, .. } => {
            let co = checkout_dir(dirs, r);
            ops.push(Op::NeedTools(if r.mine { vec!["git", "GitHub CLI"] } else { vec!["git"] }));
            ops.push(fetch_op(r, &co));
            ops.push(Op::OnlineSketch { dir: co.join(dir), board });
        }
    }
    Ok(ops)
}

/// Fetches an https address with curl. For GitHub, uses the token of a signed-in `gh` (higher
/// search limits), handed to curl on its input so it never shows in the process list.
/// True for addresses that answer in JSON: the project sites' APIs and .json files.
#[must_use]
pub fn wants_json(url: &str) -> bool {
    url.starts_with("https://api.github.com/") || url.contains("/api/v4/") || url.contains("/api/v1/") || url.split(['?', '#']).next().is_some_and(|u| u.ends_with(".json"))
}

pub fn fetch(url: &str) -> Result<String, String> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    if !url.starts_with("https://") {
        return Err("Only https addresses are used.".into());
    }
    let token = if url.starts_with("https://api.github.com/") {
        Command::new("gh").args(["auth", "token"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|t| !t.is_empty() && !t.contains(char::is_whitespace))
    } else {
        None
    };
    let mut cmd = Command::new("curl");
    // Only the project sites' search APIs get asked for JSON: some download servers (Kali's)
    // answer a JSON request with mirror details instead of the file.
    let accept = if wants_json(url) { "Accept: application/json" } else { "Accept: */*" };
    cmd.args(["-sSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "8", "--max-time", "20", "-H", accept, "-A", "mix-flasher"]);
    if token.is_some() {
        cmd.args(["-H", "@-"]);
    }
    cmd.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start curl: {e}"))?;
    if let (Some(t), Some(mut stdin)) = (token, child.stdin.take()) {
        let _ = writeln!(stdin, "Authorization: Bearer {t}");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("Couldn't reach it: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Searches every site. Returns what was found (projects for `board` only, when given) and a
/// note for each site that didn't answer.
#[must_use]
pub fn search_all(query: &str, board: Option<Board>) -> (Vec<Repo>, Vec<String>) {
    let mut found = Vec::new();
    let mut notes = Vec::new();
    // All sites are asked at the same time, so one slow site doesn't hold up the others.
    let answers: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = Site::ALL
            .into_iter()
            .map(|site| (site, s.spawn(move || fetch(&search_url(site, query, board)).and_then(|j| parse_search(site, &j)))))
            .collect();
        jobs.into_iter().map(|(site, h)| (site, h.join().unwrap_or_else(|_| Err("search stopped".into())))).collect()
    });
    for (site, answer) in answers {
        match answer {
            Ok(list) => found.extend(list.into_iter().filter(|r| match board {
                Some(b) => suits(r, b),
                // Every board: only projects that say which board they're for.
                None => Board::ALL.into_iter().any(|b| suits(r, b)),
            })),
            Err(e) if e.starts_with("Couldn't reach") => notes.push(format!("{} couldn't be reached", site.name())),
            Err(e) => notes.push(format!("{}: {e}", site.name())),
        }
    }
    found.sort_by_key(|r| std::cmp::Reverse(r.stars));
    (found, notes)
}

/// Works out how a found project can be put on `board`: a release file first, otherwise its
/// source (fetched into the work folder and looked at).
#[must_use]
pub fn resolve(repo: Repo, board: Board, dirs: &Dirs) -> Found {
    if let Ok(json) = fetch(&release_url(&repo)) {
        let assets = parse_release(repo.site, &json);
        if let Some(a) = pick_asset(board, &assets) {
            return Found::Release { asset: a.clone(), repo };
        }
    }
    let dir = checkout_dir(dirs, &repo);
    if !dir.join(".git").exists() {
        let _ = fs::create_dir_all(dir.parent().unwrap_or(Path::new(".")));
        let args = match safe_clone_args(&repo, &dir) {
            Ok(a) => a,
            Err(why) => return Found::No { repo, why },
        };
        let ok = std::process::Command::new("git")
            .args(&args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Found::No { repo, why: "Mix Flasher couldn't fetch it.".into() };
        }
    }
    inspect(repo, &dir, board)
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_descriptions_are_shortened() {
        assert_eq!(super::short_description(":musical_note: :rainbow: Real-time  LED strip"), "Real-time LED strip");
        let big = "# CONFIG_X=y ".repeat(5000);
        let s = super::short_description(&big);
        assert!(s.chars().count() <= 201 && s.ends_with('\u{2026}'));
        let s = super::short_description(&"a".repeat(500));
        assert_eq!(s.chars().count(), 41);
    }

    use super::*;

    #[test]
    fn only_apis_are_asked_for_json() {
        assert!(wants_json("https://api.github.com/search/repositories?q=x"));
        assert!(wants_json("https://gitlab.com/api/v4/projects?search=x"));
        assert!(wants_json("https://codeberg.org/api/v1/repos/search?q=x"));
        assert!(wants_json("https://fedoraproject.org/releases.json"));
        assert!(!wants_json("https://cdimage.kali.org/current/SHA256SUMS"));
    }

    #[test]
    fn release_files_come_only_from_the_projects_own_site() {
        assert!(release_host_ok(Site::GitHub, "https://github.com/a/b/releases/download/v1/x.uf2"));
        assert!(release_host_ok(Site::GitLab, "https://gitlab.com/a/b/-/releases/v1/downloads/x.bin"));
        for (site, bad) in [(Site::GitLab, "https://evil.example/x.bin"), (Site::GitHub, "http://github.com/x"), (Site::GitHub, "https://github.com@evil.com/x"), (Site::GitHub, "https://github.com.evil.com/x"), (Site::Codeberg, "https://codeberg.org:444/x")] {
            assert!(!release_host_ok(site, bad), "{bad}");
        }
    }

    #[test]
    fn untrusted_projects_are_fetched_safely() {
        let mut r = Repo { site: Site::GitHub, name: "a/b".into(), url: "https://github.com/a/b".into(), description: String::new(), stars: 0, topics: Vec::new(), licence: None, updated: String::new(), branch: "main".into(), id: None, boards: Vec::new(), mine: false };
        let a = safe_clone_args(&r, Path::new("/w/x")).unwrap();
        assert!(a.contains(&"core.symlinks=false".to_string()) && a.contains(&"protocol.allow=never".to_string()));
        let dash = a.iter().position(|w| w == "--").unwrap();
        assert_eq!(&a[dash + 1..], ["https://github.com/a/b.git", "/w/x"]);
        for bad in ["-uhttps://github.com/a/b", "ext::sh -c touch% /tmp/pwned", "https://evil.com/a/b", "https://github.com.evil.com/a/b", "http://github.com/a/b", "https://github.com/../../x", "https://github.com/a/b;rm", "file:///home"] {
            r.url = bad.into();
            assert!(safe_clone_args(&r, Path::new("/w/x")).is_err(), "{bad}");
        }
    }

    fn repo(desc: &str) -> Repo {
        finish(Repo {
            site: Site::GitHub,
            name: "a/b".into(),
            url: "https://github.com/a/b".into(),
            description: desc.into(),
            stars: 1,
            topics: vec![],
            licence: None,
            updated: String::new(),
            branch: "main".into(),
            id: None,
            boards: vec![],
            mine: false,
        })
    }

    fn asset(n: &str) -> Asset {
        Asset { name: n.into(), url: format!("https://x/{n}"), size: Some(1), sha256: None }
    }

    #[test]
    fn real_github_and_gitlab_answers_are_read() {
        let gh = parse_search(Site::GitHub, include_str!("../tests/data/github_search.json")).unwrap();
        assert_eq!(gh.len(), 5);
        assert!(gh.iter().all(|r| r.url.starts_with("https://github.com/") && !r.name.is_empty()));
        // pico-8 is a fantasy games console, not a Raspberry Pi Pico.
        let pico8 = gh.iter().find(|r| r.name == "dansanderson/picotool").unwrap();
        assert!(!pico8.boards.contains(&Board::Pico));
        let gl = parse_search(Site::GitLab, include_str!("../tests/data/gitlab_search.json")).unwrap();
        assert!(gl.iter().all(|r| r.id.is_some()));
        let pad = gl.iter().find(|r| r.name.contains("bluepad32")).unwrap();
        assert!(pad.boards.contains(&Board::Esp32S3) && pad.boards.contains(&Board::Esp32C3) && pad.boards.contains(&Board::Pico));
        assert!(parse_search(Site::GitHub, r#"{"message":"API rate limit exceeded"}"#).unwrap_err().contains("rate limit"));
    }

    #[test]
    fn board_guesses() {
        assert_eq!(guess_boards("WLED for ESP32-S3 boards"), vec![Board::Esp32S3]);
        assert_eq!(guess_boards("runs on esp32 and esp32-c3"), vec![Board::Esp32C3, Board::Esp32]);
        assert_eq!(guess_boards("RP2040 synth"), vec![Board::Pico]);
        assert_eq!(guess_boards("pico2 rp2350 demo"), vec![Board::Pico2]);
        assert!(guess_boards("PICO-8 cartridge").is_empty());
        assert_eq!(guess_boards("Flipper Zero app"), vec![Board::FlipperZero]);
        assert!(suits(&repo("an esp32 clock"), Board::Esp32C6), "plain ESP32 projects are offered for every ESP32");
        assert!(!suits(&repo("an esp32-s3 only thing"), Board::Esp32C3));
    }

    #[test]
    fn the_right_release_file_is_picked() {
        let a = [asset("fw_esp32s3.bin"), asset("fw_esp32.bin"), asset("fw_esp32_factory.bin"), asset("fw_esp32c3.bin"), asset("ota_update_esp32.bin"), asset("game_pico.uf2"), asset("game_pico_w.uf2"), asset("game_pico2.uf2"), asset("sketch.hex")];
        assert_eq!(pick_asset(Board::Esp32, &a).unwrap().name, "fw_esp32_factory.bin");
        assert_eq!(pick_asset(Board::Esp32S3, &a).unwrap().name, "fw_esp32s3.bin");
        assert_eq!(pick_asset(Board::Esp32C3, &a).unwrap().name, "fw_esp32c3.bin");
        assert!(pick_asset(Board::Esp32C6, &a).is_none());
        assert_eq!(pick_asset(Board::Pico, &a).unwrap().name, "game_pico.uf2");
        assert_eq!(pick_asset(Board::Pico2, &a).unwrap().name, "game_pico2.uf2");
        assert_eq!(pick_asset(Board::Uno, &a).unwrap().name, "sketch.hex");
        assert!(pick_asset(Board::FlipperZero, &a).is_none());
    }

    #[test]
    fn release_answers_from_each_site() {
        let gh = r#"{"tag_name":"v1","assets":[{"name":"a.uf2","browser_download_url":"https://github.com/o/r/releases/download/v1/a.uf2","size":10,"digest":"sha256:abc"}]}"#;
        let a = parse_release(Site::GitHub, gh);
        assert_eq!(a[0].sha256.as_deref(), Some("abc"));
        let gl = r#"[{"tag_name":"v1","assets":{"links":[{"name":"a.bin","url":"https://gitlab.com/x/a.bin","direct_asset_url":"https://gitlab.com/x/-/releases/v1/downloads/a.bin"}]}}]"#;
        assert_eq!(parse_release(Site::GitLab, gl)[0].url, "https://gitlab.com/x/-/releases/v1/downloads/a.bin");
        let cb = r#"{"assets":[{"name":"a.hex","browser_download_url":"http://insecure/a.hex","size":3}]}"#;
        assert!(parse_release(Site::Codeberg, cb).is_empty(), "plain http downloads are dropped");
        assert!(parse_release(Site::GitHub, "not json").is_empty());
    }

    #[test]
    fn platformio_builds_are_found_by_board() {
        let ini = "[platformio]\ndefault_envs = a\n[env:a]\nplatform = espressif32\nboard = esp32-s3-devkitc-1\n[env:b]\nboard = esp32dev\n[env:evil;rm]\nboard = esp32-c3-devkitm-1\n";
        assert_eq!(pio_envs(ini), vec![("a".into(), "esp32-s3-devkitc-1".into()), ("b".into(), "esp32dev".into()), ("evil;rm".into(), "esp32-c3-devkitm-1".into())]);
        let d = std::env::temp_dir().join(format!("fb-online-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("platformio.ini"), ini).unwrap();
        assert_eq!(inspect(repo("x"), &d, Board::Esp32), Found::PlatformIo { repo: repo("x"), env: "b".into() });
        assert!(matches!(inspect(repo("x"), &d, Board::Esp32C3), Found::No { .. }), "a build name with odd characters is never used");
        fs::remove_file(d.join("platformio.ini")).unwrap();
        fs::create_dir_all(d.join("blinky")).unwrap();
        fs::write(d.join("blinky/blinky.ino"), "void setup(){}void loop(){}").unwrap();
        assert_eq!(inspect(repo("x"), &d, Board::Uno), Found::Sketch { repo: repo("x"), dir: "blinky".into() });
        fs::remove_dir_all(d.join("blinky")).unwrap();
        fs::write(d.join("music_visualizer_shield.ino"), "").unwrap();
        fs::write(d.join("music_visualizer.ino"), "").unwrap();
        assert_eq!(inspect(repo("x"), &d, Board::Uno), Found::Sketch { repo: repo("x"), dir: "music_visualizer.ino".into() }, "a loose sketch is found, the shortest name first");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn found_projects_ask_once_and_build_in_a_container() {
        let dirs = Dirs { cache: "/c".into(), work: "/w".into(), backups: "/b".into() };
        let ops = plan(Board::Esp32, &Found::PlatformIo { repo: repo("esp32 x"), env: "b".into() }, &dirs).unwrap();
        assert!(matches!(ops[0], Op::Trust { .. }));
        assert!(ops.iter().any(|o| matches!(o, Op::ContainerBuild { env, .. } if env == "b")));
        let ops = plan(Board::Pico, &Found::Release { repo: repo("rp2040"), asset: asset("g_pico.uf2") }, &dirs).unwrap();
        assert!(matches!(ops[0], Op::Trust { .. }) && ops.iter().any(|o| matches!(o, Op::CopyUf2 { .. })));
        assert!(plan(Board::Pico, &Found::No { repo: repo("x"), why: "no".into() }, &dirs).is_err());
        assert_eq!(search_url(Site::GitHub, "led clock", Some(Board::Pico)), "https://api.github.com/search/repositories?q=led+clock+rp2040&sort=stars&per_page=30");
        assert!(search_url(Site::GitLab, "a&b", None).contains("a%26b"));
    }
}
