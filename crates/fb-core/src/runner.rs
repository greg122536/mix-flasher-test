//! Carries out the steps from `install::plan`, one after another.
//!
//! Everything the computer can do happens here without asking. It only stops for the person
//! when a step needs their hands (`Host::hands`) or would change this computer by installing a
//! tool (`Host::confirm`, then the system's own password prompt through pkexec).

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::connect::{self, Board, Highlight};
use crate::deps;
use crate::install::{self, Op, Until};
use crate::output::{self, strip_ansi};

/// What the runner needs from the app (or from a test).
pub trait Host {
    /// A line of progress or tool output.
    fn say(&mut self, line: &str);
    /// Step `index` of `total` is starting.
    fn step(&mut self, index: usize, total: usize, text: &str);
    /// Shows a hands-on step and waits until it is done (`until` turns true or Done is pressed).
    /// False: the person cancelled.
    fn hands(&mut self, text: &str, highlight: Highlight, until: Until) -> bool;
    /// Asks yes or no.
    fn confirm(&mut self, question: &str) -> bool;
    /// The board's serial port, when the plug-in guide says it's ready.
    fn port(&self) -> Option<String>;
    fn cancelled(&self) -> bool;
    /// Runs a program, passing each output line to `say`. Returns the exit code and the output.
    fn exec(&mut self, program: &str, args: &[String], cwd: Option<&Path>) -> io::Result<(i32, String)>;
    /// True if `until` is already met.
    fn met(&self, until: Until) -> bool {
        match until {
            Until::BoardReady => self.port().is_some(),
            Until::PicoDrive => find_drive(&["RPI-RP2", "RP2350"]).is_some(),
            Until::CircuitPyDrive => find_drive(&["CIRCUITPY"]).is_some(),
            Until::Clicked => false,
        }
    }
    /// True if a program is installed.
    fn has(&self, bin: &str) -> bool {
        deps::on_path(bin)
    }
}

/// Runs a program and streams its output, stdout and stderr together.
pub fn exec_streaming(program: &str, args: &[String], cwd: Option<&Path>, mut line: impl FnMut(&str)) -> io::Result<(i32, String)> {
    if let Some(why) = crate::chipguard::refuse(program, args) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
    }
    let mut cmd = Command::new(program);
    // arduino-cli colours its output even into a pipe unless told not to.
    if Path::new(program).file_name().is_some_and(|n| n == "arduino-cli") && !args.iter().any(|a| a == "--no-color") {
        cmd.arg("--no-color");
    }
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    let mut child = cmd.spawn()?;
    let (tx, rx) = mpsc::channel::<String>();
    let mut readers = Vec::new();
    for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)].into_iter().flatten() {
        let tx = tx.clone();
        readers.push(thread::spawn(move || {
            // esptool and pio redraw progress with \r: split on both.
            let mut buf = Vec::new();
            for byte in BufReader::new(pipe).bytes().map_while(Result::ok) {
                if byte == b'\n' || byte == b'\r' {
                    if !buf.is_empty() {
                        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
                        buf.clear();
                    }
                } else {
                    buf.push(byte);
                }
            }
            if !buf.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
            }
        }));
    }
    drop(tx);
    let mut all = String::new();
    for l in rx {
        let l = strip_ansi(&l);
        if l.is_empty() {
            continue;
        }
        line(&l);
        all.push_str(&l);
        all.push('\n');
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait()?;
    Ok((status.code().unwrap_or(-1), all))
}

/// The mount point of a drive with one of these labels, mounting it with udisksctl if the
/// desktop hasn't already.
#[must_use]
pub fn find_drive(labels: &[&str]) -> Option<PathBuf> {
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    for line in mounts.lines() {
        let mp = line.split_whitespace().nth(1).unwrap_or("").replace("\\040", " ");
        let base = Path::new(&mp).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if labels.iter().any(|l| base == *l || base.starts_with(&format!("{l}1"))) {
            return Some(PathBuf::from(mp));
        }
    }
    for l in labels {
        let dev = Path::new("/dev/disk/by-label").join(l);
        if dev.exists() {
            let out = Command::new("udisksctl").args(["mount", "--no-user-interaction", "-b"]).arg(&dev).output().ok()?;
            // "Mounted /dev/sdb1 at /run/media/me/RPI-RP2"
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(at) = text.split(" at ").nth(1) {
                return Some(PathBuf::from(at.trim().trim_end_matches('.')));
            }
        }
    }
    None
}

/// Copies a file onto a drive and makes sure it reached the device before returning.
pub fn copy_to_drive(file: &Path, mount: &Path, name: &str) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidInput, why.to_string());
    // The name goes onto the board's drive: a plain file name only.
    if name.is_empty() || name.starts_with('.') || name.contains('/') || name.contains('\0') {
        return Err(bad("the file name isn't plain"));
    }
    // What's copied may come from a project nobody checked: never follow a link (it could point
    // at your own files), only an ordinary file, and not too big for a board.
    let mut src = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(file)?;
    let meta = src.metadata()?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err(bad("it isn't an ordinary file of a sensible size"));
    }
    let mut data = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    io::Read::read_to_end(&mut src, &mut data)?;
    // A Pico only takes UF2 files: each 512-byte block starts with the UF2 marks.
    if name.ends_with(".uf2") && (data.is_empty() || data.len() % 512 != 0 || data.chunks(512).any(|b| b[..8] != [0x55, 0x46, 0x32, 0x0A, 0x57, 0x51, 0x5D, 0x9E])) {
        return Err(bad("it isn't a UF2 firmware file"));
    }
    let dest = mount.join(name);
    let mut f = fs::File::create(&dest)?;
    f.write_all(&data)?;
    // A Pico restarts as soon as the last block lands, so the sync can fail: that's success.
    let _ = f.sync_all();
    Ok(())
}

fn fail(board: Board, what: &str, output: &str) -> String {
    let hint = output.lines().rev().take(40).find_map(|l| connect::hint_for_output(board, l)).map(|h| h.text);
    match hint {
        Some(h) => format!("{what} didn't work. {h}"),
        None => {
            let last: Vec<&str> = output.lines().rev().take(3).collect();
            format!("{what} didn't work. Last message: {}", last.into_iter().rev().collect::<Vec<_>>().join(" / "))
        }
    }
}

fn ensure_tools(host: &mut dyn Host, names: &[&str]) -> Result<(), String> {
    let missing: Vec<&'static deps::Tool> = deps::TOOLS
        .iter()
        .filter(|t| names.iter().any(|n| n.eq_ignore_ascii_case(t.name)))
        .filter(|t| !t.bins.iter().any(|b| host.has(b)))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let list = missing.iter().map(|t| t.name).collect::<Vec<_>>().join(", ");
    if !host.confirm(&format!("Mix Flasher needs {list} for this, and it isn't installed. Install it now? Your password will be asked by the system.")) {
        return Err(format!("Stopped: {list} is needed."));
    }
    let need_pipx = !host.has("pipx");
    let results = install_each_with(deps::family(), deps::aur_helper(), need_pipx, &missing, &mut |line, prog, args| {
        host.say(&format!("$ {line}"));
        host.exec(prog, args, None)
    });
    summarize(&results)
}

/// What happened to one tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    /// Has to be installed in a terminal window, where the AUR helper asks its own questions.
    NeedsTerminal(String),
    /// Left alone, with the reason.
    Skipped(String),
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub tool: &'static deps::Tool,
    pub outcome: Outcome,
}

/// Runs one install command: the line shown to people, the program and its words.
type Runner<'a> = dyn FnMut(&str, &str, &[String]) -> io::Result<(i32, String)> + 'a;

/// Installs what can be installed here and says what happened to every tool. The distro's
/// packages go together (one password prompt); one tool that can't be installed never stops
/// the others. Output lines go to `say`.
pub fn install_each(missing: &[&'static deps::Tool], mut say: impl FnMut(&str)) -> Vec<ToolResult> {
    let need_pipx = !deps::on_path("pipx");
    install_each_with(deps::family(), deps::aur_helper(), need_pipx, missing, &mut |line, prog, args| {
        say(&format!("$ {line}"));
        exec_streaming(prog, args, None, &mut say)
    })
}

/// The command for the distro's packages: the line shown, and the words run. `sudo` becomes
/// `pkexec` (the system's own password window) and the package manager is told not to ask
/// again, since the person already said yes in the app.
pub fn system_command(fam: deps::Family, pkgs: &[&str]) -> Option<(String, Vec<String>)> {
    let (line, yes) = match fam {
        deps::Family::Arch => ("sudo pacman -S --needed", "--noconfirm"),
        deps::Family::Debian => ("sudo apt install", "-y"),
        deps::Family::Fedora => ("sudo dnf install", "-y"),
        deps::Family::Suse => ("sudo zypper install", "-y"),
        deps::Family::Other => return None,
    };
    let line = format!("{line} {}", pkgs.join(" "));
    let mut words: Vec<String> = line.split_whitespace().map(String::from).collect();
    words[0] = "pkexec".into();
    words.push(yes.into());
    Some((line, words))
}

/// Why an installer command didn't work, from its exit code and output.
fn why_failed(res: io::Result<(i32, String)>) -> Result<(), (String, String)> {
    match res {
        Ok((0, _)) => Ok(()),
        // pkexec's own codes: the window was closed, or the password was wrong.
        Ok((126 | 127, out)) => Err(("Not installed: the password window was closed, or the password wasn't accepted.".into(), out)),
        Ok((_, out)) => Err((format!("The installer stopped: {}", out.lines().last().unwrap_or("no message")), out)),
        Err(e) => Err((format!("Couldn't start the installer: {e}"), String::new())),
    }
}

fn install_each_with(fam: deps::Family, helper: Option<&str>, need_pipx: bool, missing: &[&'static deps::Tool], run: &mut Runner<'_>) -> Vec<ToolResult> {
    let mut system: Vec<(&'static deps::Tool, &'static str)> = Vec::new();
    let mut pipx: Vec<(&'static deps::Tool, &'static str)> = Vec::new();
    let mut aur: Vec<(&'static deps::Tool, &'static str)> = Vec::new();
    let mut results: Vec<ToolResult> = Vec::new();
    for &tool in missing {
        match deps::route(fam, tool) {
            deps::Route::System(p) => system.push((tool, p)),
            deps::Route::Pipx(p) => pipx.push((tool, p)),
            deps::Route::Aur(p) => aur.push((tool, p)),
            deps::Route::Manual => results.push(ToolResult { tool, outcome: Outcome::Skipped(deps::manual_reason(tool)) }),
        }
    }

    // pipx itself comes first, if something needs it and it wasn't asked for.
    let mut extra: Vec<&str> = Vec::new();
    if !pipx.is_empty() && need_pipx && !system.iter().any(|(t, _)| t.name == "pipx") {
        if let Some(p) = deps::TOOLS.iter().find(|t| t.name == "pipx").and_then(|t| match deps::route(fam, t) {
            deps::Route::System(p) => Some(p),
            _ => None,
        }) {
            extra.push(p);
        }
    }

    while !system.is_empty() || !extra.is_empty() {
        let pkgs: Vec<&str> = system.iter().map(|(_, p)| *p).chain(extra.iter().copied()).collect();
        let Some((line, words)) = system_command(fam, &pkgs) else { break };
        let res = why_failed(run(&line, &words[0], &words[1..]));
        let outcome = match res {
            Ok(()) => Outcome::Installed,
            Err((why, out)) => {
                // pacman installs nothing if one name is unknown: leave that one out and go on.
                let before = system.len();
                system.retain(|(tool, p)| {
                    let unknown = out.lines().any(|l| l.trim_end().ends_with(&format!("target not found: {p}")));
                    if unknown {
                        results.push(ToolResult { tool, outcome: Outcome::Skipped(format!("Your system's package lists have no \u{201c}{p}\u{201d}. Update your system, then try again.")) });
                    }
                    !unknown
                });
                if system.len() < before {
                    continue;
                }
                Outcome::Failed(why)
            }
        };
        results.extend(system.drain(..).map(|(tool, _)| ToolResult { tool, outcome: outcome.clone() }));
        extra.clear();
    }

    for (tool, p) in pipx {
        let args = vec!["install".to_string(), p.to_string()];
        let outcome = match why_failed(run(&format!("pipx install {p}"), "pipx", &args)) {
            Ok(()) => Outcome::Installed,
            Err((why, _)) => Outcome::Failed(why),
        };
        results.push(ToolResult { tool, outcome });
    }

    if !aur.is_empty() {
        let pkgs = aur.iter().map(|(_, p)| *p).collect::<Vec<_>>().join(" ");
        for (tool, _) in aur {
            let outcome = match helper {
                Some(h) => Outcome::NeedsTerminal(format!("{h} -S --needed {pkgs}")),
                None => Outcome::Skipped(deps::no_aur_helper_reason(tool)),
            };
            results.push(ToolResult { tool, outcome });
        }
    }
    results
}

/// Ok if everything was installed, otherwise one message naming what wasn't and why.
fn summarize(results: &[ToolResult]) -> Result<(), String> {
    let problems: Vec<String> = results
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Installed => None,
            Outcome::NeedsTerminal(cmd) => Some(format!("{}: run \u{201c}{cmd}\u{201d} in a terminal (Setup does this for you), then try again.", r.tool.name)),
            Outcome::Skipped(why) | Outcome::Failed(why) => Some(format!("{}: {why}", r.tool.name)),
        })
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// Installs every missing tool in `missing`, passing output lines to `say`.
pub fn install_tools(missing: &[&'static deps::Tool], say: impl FnMut(&str)) -> Result<(), String> {
    summarize(&install_each(missing, say))
}

/// A failed build: what's wrong in plain words, and where the full output was kept.
fn build_fail(logs: &Path, board: Board, what: &str, out: &str) -> String {
    let mut text = match output::summarize_build(board, out) {
        Some(s) => format!("{what} didn't work.\n\n{s}"),
        None => fail(board, what, out),
    };
    match output::save_build_log(logs, out) {
        Ok(p) => text.push_str(&format!("\n\nThe full output is in {}", p.display())),
        Err(e) => text.push_str(&format!("\n\nThe full output couldn't be saved: {e}")),
    }
    text
}

/// Runs every step. Ok(()) when the board has everything on it.
pub fn run(board: Board, ops: &[Op], host: &mut dyn Host) -> Result<(), String> {
    let total = ops.len();
    for (i, op) in ops.iter().enumerate() {
        if host.cancelled() {
            return Err("Stopped.".into());
        }
        host.step(i, total, &install::describe(op));
        match op {
            Op::Hands { text, highlight, until } => {
                if !host.met(*until) && !host.hands(text, *highlight, *until) {
                    return Err("Stopped.".into());
                }
            }
            Op::NeedTools(names) => ensure_tools(host, names)?,
            Op::Run { what, program, args, cwd } => {
                // A second write of the same project: the source is already here.
                if program == "git" && args.first().is_some_and(|a| a == "clone") && args.last().is_some_and(|d| Path::new(d).join(".git").exists()) {
                    host.say("Already fetched.");
                    continue;
                }
                let port = host.port();
                let needs_port = args.iter().any(|a| a.contains("{port}"));
                let args = match (&port, needs_port) {
                    (Some(p), _) => install::with_port(args, p),
                    (None, false) => args.clone(),
                    (None, true) => return Err("The board isn't plugged in (or isn't ready). Plug it in and press Write again.".into()),
                };
                if let Some(parent) = args.last().map(PathBuf::from).and_then(|p| p.parent().map(Path::to_path_buf)) {
                    if args.iter().any(|a| a == "read_flash") {
                        fs::create_dir_all(&parent).map_err(|e| format!("Couldn't make the backup folder: {e}"))?;
                    }
                }
                let program = resolve(host, program);
                let (code, out) = host.exec(&program, &args, cwd.as_deref()).map_err(|e| format!("Couldn't start {program}: {e}"))?;
                if code != 0 {
                    let first = args.first().map(String::as_str);
                    let build = (program == "arduino-cli" && first == Some("compile")) || (program == "pio" && first == Some("run"));
                    return Err(if build { build_fail(&output::log_dir(), board, what, &out) } else { fail(board, what, &out) });
                }
            }
            Op::Download { what, url, sha256, size, to } => download(host, what, url, sha256.as_deref(), *size, to)?,
            Op::WriteFiles { dir, files } => {
                for (rel, body) in files {
                    if rel.contains("..") || rel.starts_with('/') {
                        return Err(format!("Refused a file path that leaves its folder: {rel}"));
                    }
                    let p = dir.join(rel);
                    if let Some(parent) = p.parent() {
                        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    fs::write(&p, body).map_err(|e| format!("Couldn't write {}: {e}", p.display()))?;
                }
            }
            Op::CheckCommit { dir, commit } => {
                let (code, out) = host.exec("git", &["-C".into(), dir.display().to_string(), "rev-parse".into(), "HEAD".into()], None).map_err(|e| e.to_string())?;
                if code != 0 || out.trim() != commit {
                    return Err(format!("The fetched source isn't the version Mix Flasher checked (expected {commit}, got {}). Nothing was written.", out.trim()));
                }
            }
            Op::PickBuild { choices, dir } => {
                let port = host.port().ok_or("The board isn't plugged in.")?;
                let mut flash = None;
                if choices.len() > 1 {
                    let chip = board.esptool_arg().unwrap_or_else(|| "auto".into());
                    let (_, out) = host
                        .exec(&resolve(host, "esptool"), &["--chip".into(), chip, "--port".into(), port.clone(), "flash_id".into()], None)
                        .map_err(|e| e.to_string())?;
                    flash = install::parse_flash_size(&out);
                    host.say(&format!("Your board has {} of flash.", flash.map_or("an unknown amount".into(), |m| format!("{m} MB"))));
                }
                check_project(dir)?;
                let env = install::pick_build(choices, flash).ok_or("Couldn't tell how much flash the board has, so Mix Flasher can't pick the right build.")?;
                let args: Vec<String> = ["run", "-d", &dir.display().to_string(), "-e", &env, "-t", "upload", "--upload-port", &port].iter().map(|s| (*s).to_string()).collect();
                let (code, out) = host.exec("pio", &args, None).map_err(|e| format!("Couldn't start PlatformIO: {e}"))?;
                if code != 0 {
                    return Err(build_fail(&output::log_dir(), board, "Building and writing", &out));
                }
            }
            Op::CopyUf2 { file } => {
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "firmware.uf2".into());
                let mount = wait_for(host, &["RPI-RP2", "RP2350"], Duration::from_secs(20)).ok_or("The Pico's BOOTSEL drive didn't appear.")?;
                copy_to_drive(file, &mount, &name).map_err(|e| format!("Copying to the Pico didn't work: {e}"))?;
                host.say("Copied. The Pico restarts by itself.");
            }
            Op::CopyToCircuitPy { file, name } => {
                let mount = wait_for(host, &["CIRCUITPY"], Duration::from_secs(20)).ok_or("The CIRCUITPY drive didn't appear.")?;
                let dest = mount.join(name);
                if dest.exists() {
                    let keep = install::Dirs::standard().backups.join(format!("CIRCUITPY-{name}.before"));
                    let _ = fs::create_dir_all(keep.parent().unwrap_or(Path::new(".")));
                    let _ = fs::copy(&dest, &keep);
                    host.say(&format!("Kept the old {name} in {}", keep.display()));
                }
                copy_to_drive(file, &mount, name).map_err(|e| format!("Copying didn't work: {e}"))?;
            }
            Op::FlipperFiles { files } => {
                let port = host.port().ok_or("The Flipper isn't plugged in.")?;
                crate::flipper::write_files(&port, files, &mut |l| host.say(l))?;
            }
            Op::Trust { text } => {
                if !host.confirm(text) {
                    return Err("Stopped.".into());
                }
            }
            Op::ContainerBuild { dir, env } => container_build(board, host, dir, env)?,
            Op::OnlineSketch { dir, board } => {
                let dir = if dir.is_file() { loose_sketch(dir)? } else { dir.clone() };
                let ops = install::sketch_dir_ops(*board, &dir, &install::Dirs::standard())?;
                run(*board, &ops, host)?;
            }
            Op::Unzip { zip, member, sha256, size, to } => crate::unpack::zip_member(zip, member, *size, sha256, to)?,
            Op::FlipperUpdate { package } => {
                let package = crate::unpack::update_package(package)?;
                let port = host.port().ok_or("The Flipper isn't plugged in.")?;
                crate::flipper::copy_update(&port, &package.dir, &package.files, &mut |l| host.say(l))?;
                if host.cancelled() {
                    return Err("Stopped. The update was copied but not started.".into());
                }
                crate::flipper::start_update(&port, &package.dir, &mut |l| host.say(l))?;
            }
            Op::FlipperFileFrom { file, dest } => {
                let port = host.port().ok_or("The Flipper isn't plugged in.")?;
                let body = fs::read(file).map_err(|e| format!("Couldn't read {}: {e}", file.display()))?;
                crate::flipper::write_files(&port, &[(dest.clone(), body)], &mut |l| host.say(l))?;
            }
            Op::CheckEspImage { file, board } => {
                let bytes = fs::read(file).map_err(|e| format!("Couldn't read the firmware: {e}"))?;
                install::check_esp_image(&bytes, *board)?;
            }
        }
    }
    host.say("All done.");
    Ok(())
}

/// Copies a loose `.ino` (and the .h/.c/.cpp files beside it) into a folder named after it,
/// which is what the Arduino tools need.
fn loose_sketch(ino: &Path) -> Result<PathBuf, String> {
    let stem = ino.file_stem().map(|s| install::safe_name(&s.to_string_lossy())).ok_or("That sketch has no name.")?;
    let from = ino.parent().ok_or("That sketch has no folder.")?;
    // A downloaded project can ship links: never follow one out of its own folder.
    let work = from.join(".mix-flasher-sketch");
    if fs::symlink_metadata(&work).is_ok_and(|m| m.file_type().is_symlink()) {
        fs::remove_file(&work).map_err(|e| format!("Couldn't remove the link {}: {e}", work.display()))?;
    }
    let to = work.join(&stem);
    let _ = fs::remove_dir_all(&to);
    fs::create_dir_all(&to).map_err(|e| format!("Couldn't make {}: {e}", to.display()))?;
    fs::copy(ino, to.join(format!("{stem}.ino"))).map_err(|e| format!("Couldn't copy the sketch: {e}"))?;
    for e in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_file()) && p.extension().is_some_and(|x| x == "h" || x == "c" || x == "cpp" || x == "hpp") {
            if let Some(n) = p.file_name() {
                fs::copy(&p, to.join(n)).map_err(|e| format!("Couldn't copy {}: {e}", p.display()))?;
            }
        }
    }
    Ok(to)
}

/// Some systems install esptool as esptool.py.
fn resolve(host: &dyn Host, program: &str) -> String {
    if program == "esptool" && !host.has("esptool") && host.has("esptool.py") {
        "esptool.py".into()
    } else {
        program.to_string()
    }
}

/// A cache name of plain characters, one per project folder.
fn cache_name(dir: &Path) -> String {
    let full = crate::bios::sha256_hex(dir.display().to_string().as_bytes());
    full[..16].to_string()
}

/// Reads a PlatformIO project's settings and scripts (not its build output or tool folders) and
/// refuses it if it would change fuses or eFuses or write the board its own way.
fn check_project(dir: &Path) -> Result<(), String> {
    fn walk(d: &Path, depth: u8, out: &mut Vec<(String, String)>, root: &Path) {
        let Ok(rd) = fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() && depth < 6 && !name.starts_with('.') && name != "node_modules" {
                walk(&p, depth + 1, out, root);
            } else if ft.is_file() && (name.ends_with(".ini") || name.ends_with(".py") || name.ends_with(".sh")) {
                if let Ok(t) = fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()) {
                    out.push((p.strip_prefix(root).unwrap_or(&p).display().to_string(), t));
                }
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, 0, &mut files, dir);
    match crate::chipguard::refuse_project(&files) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// A port path is passed into the container: keep it to plain characters.
fn plain(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
}

/// Builds a found PlatformIO project in a throwaway container (it can run its own scripts, so
/// it never runs on this computer directly). ESP32 and Uno boards are written from inside the
/// container through their serial port only; a Pico's .uf2 is copied out and written here.
fn container_build(board: Board, host: &mut dyn Host, dir: &Path, env: &str) -> Result<(), String> {
    check_project(dir)?;
    let engine = if host.has("podman") { "podman" } else { "docker" };
    if !plain(env) {
        return Err("That build name has unusual characters, so Mix Flasher won't use it.".into());
    }
    let pico = matches!(board, Board::Pico | Board::Pico2);
    // The project can run its own build scripts, so the box gets nothing it doesn't need:
    // no extra powers, no privilege changes, limited processes and memory, and its own tool
    // cache, so one project can't tamper with the tools another project is built with.
    let mut args: Vec<String> = vec![
        "run".into(),
        "--rm".into(),
        "--cap-drop=ALL".into(),
        "--security-opt=no-new-privileges".into(),
        "--pids-limit=512".into(),
        "--memory=4g".into(),
    ];
    let target = if pico {
        String::new()
    } else {
        let port = host.port().ok_or("The board isn't plugged in.")?;
        if !plain(&port) {
            return Err("The board's port name looks wrong.".into());
        }
        args.extend(["--device".into(), port.clone()]);
        if engine == "podman" {
            args.extend(["--group-add".into(), "keep-groups".into()]);
        }
        format!(" -t upload --upload-port {port}")
    };
    args.extend([
        "-v".into(),
        format!("{}:/src:Z", dir.display()),
        "-v".into(),
        format!("mix-flasher-pio-{}:/root/.platformio", cache_name(dir)),
        "docker.io/library/python:3.12-slim".into(),
        "sh".into(),
        "-c".into(),
        format!("pip install -q platformio==6.1.18 && pio run -d /src -e {env}{target}"),
    ]);
    let (code, out) = host.exec(engine, &args, None).map_err(|e| format!("Couldn't start {engine}: {e}"))?;
    if code != 0 {
        return Err(build_fail(&output::log_dir(), board, "Building and writing", &out));
    }
    if pico {
        let uf2 = dir.join(".pio/build").join(env).join("firmware.uf2");
        let ops = [install::bootsel(board), Op::CopyUf2 { file: uf2 }];
        run(board, &ops, host)?;
    }
    Ok(())
}

fn wait_for(host: &dyn Host, labels: &[&str], max: Duration) -> Option<PathBuf> {
    let start = Instant::now();
    loop {
        if let Some(m) = find_drive(labels) {
            return Some(m);
        }
        if start.elapsed() > max || host.cancelled() {
            return None;
        }
        thread::sleep(Duration::from_millis(300));
    }
}

/// Where a download is collected before it gets its real name. Without a SHA-256 to check the
/// result, anything left there by an earlier try is thrown away: it may be a different file.
#[must_use]
pub fn part_file(to: &Path, sha: Option<&str>) -> PathBuf {
    let part = to.with_extension("part");
    if sha.is_none() {
        let _ = fs::remove_file(&part);
    }
    part
}

fn download(host: &mut dyn Host, what: &str, url: &str, sha: Option<&str>, size: Option<u64>, to: &Path) -> Result<(), String> {
    let good = |p: &Path| -> bool {
        let size_ok = size.is_none_or(|s| fs::metadata(p).map(|m| m.len() == s).unwrap_or(false));
        size_ok && sha.is_none_or(|h| install::sha256_file(p).map(|got| got == h).unwrap_or(false))
    };
    if to.exists() && good(to) {
        host.say("Already downloaded and checked.");
        return Ok(());
    }
    if !url.starts_with("https://") {
        return Err("Only https downloads are allowed.".into());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = part_file(to, sha);
    let args: Vec<String> = ["-fL", "--proto", "=https", "--proto-redir", "=https", "--retry", "3", "-o", &part.display().to_string(), url].iter().map(|s| (*s).to_string()).collect();
    let (code, out) = host.exec("curl", &args, None).map_err(|e| format!("Couldn't start curl: {e}"))?;
    if code != 0 {
        let _ = fs::remove_file(&part);
        return Err(format!("{what} didn't work: {}", out.lines().last().unwrap_or("no answer")));
    }
    if !good(&part) {
        let got = install::sha256_file(&part).unwrap_or_default();
        let _ = fs::remove_file(&part);
        return Err(format!("The download doesn't match the checked version (SHA-256 {got}). It was deleted and nothing was written."));
    }
    fs::rename(&part, to).map_err(|e| e.to_string())?;
    host.say("Downloaded and checked.");
    Ok(())
}

/// Reads a serial port line by line (used for "watch the board" after writing).
pub fn read_lines(port: &str, secs: u64, mut line: impl FnMut(&str)) -> io::Result<()> {
    let _ = Command::new("stty").args(["-F", port, "115200", "raw", "-echo", "min", "0", "time", "2"]).status();
    let f = fs::File::open(port)?;
    let mut r = BufReader::new(f);
    let start = Instant::now();
    let mut buf = String::new();
    while start.elapsed().as_secs() < secs {
        buf.clear();
        if r.read_line(&mut buf)? > 0 {
            line(&strip_ansi(buf.trim_end()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::{Dirs, Item, Queue};

    /// A host that records what happened and pretends tools work.
    struct Fake {
        log: Vec<String>,
        port: Option<String>,
        hands_answer: bool,
        confirm_answer: bool,
        exit: i32,
        tools: bool,
    }

    impl Host for Fake {
        fn say(&mut self, line: &str) {
            self.log.push(format!("say {line}"));
        }
        fn step(&mut self, _: usize, _: usize, text: &str) {
            self.log.push(format!("step {text}"));
        }
        fn hands(&mut self, text: &str, _: Highlight, _: Until) -> bool {
            self.log.push(format!("hands {text}"));
            self.port = Some("/dev/ttyACM0".into());
            self.hands_answer
        }
        fn confirm(&mut self, q: &str) -> bool {
            self.log.push(format!("confirm {q}"));
            self.confirm_answer
        }
        fn port(&self) -> Option<String> {
            self.port.clone()
        }
        fn cancelled(&self) -> bool {
            false
        }
        fn exec(&mut self, program: &str, args: &[String], _: Option<&Path>) -> io::Result<(i32, String)> {
            self.log.push(format!("exec {program} {}", args.join(" ")));
            Ok((self.exit, "Hard resetting via RTS pin...\n".into()))
        }
        fn has(&self, _: &str) -> bool {
            self.tools
        }
    }

    fn fake() -> Fake {
        Fake { log: vec![], port: None, hands_answer: true, confirm_answer: true, exit: 0, tools: true }
    }

    fn tmp() -> Dirs {
        let d = std::env::temp_dir().join(format!("fb-run-{}", std::process::id()));
        Dirs { cache: d.join("c"), work: d.join("w"), backups: d.join("b") }
    }

    fn uno_plan() -> Vec<Op> {
        let mut q = Queue::default();
        q.add(Board::Uno, Item::Catalog { id: "uno-dice", variant: None }).unwrap();
        install::plan(Board::Uno, &q, &tmp(), "t").unwrap()
    }

    #[test]
    fn asks_for_hands_only_when_needed_then_does_the_rest_alone() {
        let mut h = fake();
        run(Board::Uno, &uno_plan(), &mut h).unwrap();
        assert_eq!(h.log.iter().filter(|l| l.starts_with("hands")).count(), 1);
        assert!(!h.log.iter().any(|l| l.starts_with("confirm")), "nothing to install, so nothing to ask");
        assert!(h.log.iter().any(|l| l == "exec arduino-cli core install arduino:avr"));
        assert!(h.log.iter().any(|l| l.starts_with("exec arduino-cli upload") && l.contains("-p /dev/ttyACM0")));
        // Already plugged in: no hands-on step at all.
        let mut h = fake();
        h.port = Some("/dev/ttyUSB0".into());
        run(Board::Uno, &uno_plan(), &mut h).unwrap();
        assert!(!h.log.iter().any(|l| l.starts_with("hands")));
    }

    #[test]
    fn missing_tools_are_asked_about_once_and_declining_stops_safely() {
        let mut h = fake();
        h.tools = false;
        h.confirm_answer = false;
        h.port = Some("/dev/ttyUSB0".into());
        let e = run(Board::Uno, &uno_plan(), &mut h).unwrap_err();
        assert!(e.contains("arduino-cli is needed"));
        assert!(!h.log.iter().any(|l| l.starts_with("exec")), "nothing runs after a no");
    }

    #[test]
    fn a_project_that_sets_fuses_is_never_built() {
        let dir = std::env::temp_dir().join(format!("mf-fuse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::write(dir.join("platformio.ini"), "[env:uno]\nboard = uno\n").unwrap();
        assert!(check_project(&dir).is_ok());
        fs::write(dir.join("scripts/fuses.py"), "env.Execute('avrdude -U lfuse:w:0xE2:m')").unwrap();
        assert!(check_project(&dir).unwrap_err().contains("fuses"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_upload_says_why_in_plain_words() {
        let mut h = fake();
        h.port = Some("/dev/ttyUSB0".into());
        h.exit = 1;
        let e = run(Board::Uno, &uno_plan(), &mut h).unwrap_err();
        assert!(e.contains("didn't work"));
    }

    fn tools(names: &[&str]) -> Vec<&'static deps::Tool> {
        deps::TOOLS.iter().filter(|t| names.contains(&t.name)).collect()
    }

    fn outcome<'a>(r: &'a [ToolResult], name: &str) -> &'a Outcome {
        &r.iter().find(|x| x.tool.name == name).unwrap().outcome
    }

    #[test]
    fn an_aur_tool_never_goes_to_pacman_and_never_fails_the_rest() {
        let mut ran = Vec::new();
        let r = install_each_with(deps::Family::Arch, Some("paru"), false, &tools(&["picotool", "esptool", "mpremote"]), &mut |line, prog, args| {
            ran.push(format!("{line} | {prog} {}", args.join(" ")));
            Ok((0, String::new()))
        });
        assert_eq!(ran, ["sudo pacman -S --needed esptool | pkexec pacman -S --needed esptool --noconfirm", "pipx install mpremote | pipx install mpremote"]);
        assert_eq!(*outcome(&r, "esptool"), Outcome::Installed);
        assert_eq!(*outcome(&r, "picotool"), Outcome::NeedsTerminal("paru -S --needed picotool".into()));
        // No helper: skipped with the reason, the rest still installed.
        let r = install_each_with(deps::Family::Arch, None, false, &tools(&["picotool", "esptool"]), &mut |_, _, _| Ok((0, String::new())));
        assert!(matches!(outcome(&r, "picotool"), Outcome::Skipped(w) if w.contains("optional") && w.contains("BOOTSEL") && w.contains("paru")));
        assert_eq!(*outcome(&r, "esptool"), Outcome::Installed);
    }

    #[test]
    fn an_unknown_package_is_left_out_and_a_cancelled_password_is_reported() {
        let mut calls = 0;
        let r = install_each_with(deps::Family::Arch, None, false, &tools(&["esptool", "avrdude"]), &mut |_, _, _| {
            calls += 1;
            Ok(if calls == 1 { (1, "error: target not found: esptool\n".into()) } else { (0, String::new()) })
        });
        assert_eq!(calls, 2);
        assert!(matches!(outcome(&r, "esptool"), Outcome::Skipped(_)));
        assert_eq!(*outcome(&r, "avrdude"), Outcome::Installed);
        // A failure in one group doesn't stop pipx.
        let r = install_each_with(deps::Family::Arch, None, true, &tools(&["avrdude", "mpremote"]), &mut |_, prog, _| Ok((if prog == "pkexec" { 126 } else { 0 }, String::new())));
        assert!(matches!(outcome(&r, "avrdude"), Outcome::Failed(w) if w.contains("password")));
        assert_eq!(*outcome(&r, "mpremote"), Outcome::Installed);
    }

    #[test]
    fn a_failed_build_shows_the_cause_and_keeps_the_log() {
        let logs = std::env::temp_dir().join(format!("mf-buildfail-{}", std::process::id()));
        let e = build_fail(&logs, Board::Uno, "Building it", "x.ino:2:10: fatal error: Servo.h: No such file or directory\nError during build: exit status 1\n");
        assert!(e.contains("x.ino:2:10") && e.contains("Servo") && e.contains("The full output is in "), "{e}");
        let _ = fs::remove_dir_all(&logs);
    }

    #[test]
    fn cancelling_a_hands_step_stops_everything() {
        let mut h = fake();
        h.hands_answer = false;
        assert_eq!(run(Board::Uno, &uno_plan(), &mut h).unwrap_err(), "Stopped.");
        assert!(!h.log.iter().any(|l| l.starts_with("exec")));
    }

    #[test]
    fn a_wrong_download_is_deleted_and_nothing_is_written() {
        let d = tmp();
        fs::create_dir_all(&d.cache).unwrap();
        let to = d.cache.join("x.uf2");
        // curl "succeeds" but writes nothing at the .part path, so the check fails.
        let mut h = fake();
        let e = download(&mut h, "Downloading", "https://example.invalid/x.uf2", Some(&"0".repeat(64)), Some(10), &to).unwrap_err();
        assert!(e.contains("doesn't match"));
        assert!(!to.exists());
        assert!(download(&mut h, "Downloading", "http://example.invalid/x", None, None, &to).unwrap_err().contains("https"));
    }

    #[test]
    fn real_programs_stream_their_output() {
        let mut lines = vec![];
        let (code, all) = exec_streaming("sh", &["-c".into(), "echo one; echo two >&2; printf 'a\\rb\\n'; exit 3".into()], None, |l| lines.push(l.to_string())).unwrap();
        assert_eq!(code, 3);
        assert!(lines.contains(&"one".to_string()) && lines.contains(&"two".to_string()) && lines.contains(&"b".to_string()));
        assert!(all.contains("one"));
    }

    #[test]
    fn a_loose_sketch_gets_its_own_folder() {
        let d = std::env::temp_dir().join(format!("fb-loose-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("my sketch.ino"), "void setup(){}").unwrap();
        fs::write(d.join("pins.h"), "#define A 1").unwrap();
        fs::write(d.join("other.ino"), "").unwrap();
        let to = super::loose_sketch(&d.join("my sketch.ino")).unwrap();
        let name = to.file_name().unwrap().to_string_lossy().into_owned();
        assert!(to.join(format!("{name}.ino")).is_file() && to.join("pins.h").is_file());
        assert!(!to.join("other.ino").exists(), "other sketches stay out");
        fs::remove_dir_all(&d).unwrap();
    }

    /// Runs on arm64 too in CI, where the flag has a different number.
    #[test]
    fn a_link_is_never_copied_onto_a_board() {
        let d = std::env::temp_dir().join(format!("mf-nofollow-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("drive")).unwrap();
        fs::write(d.join("private"), "secret").unwrap();
        std::os::unix::fs::symlink(d.join("private"), d.join("code.py")).unwrap();
        assert!(copy_to_drive(&d.join("code.py"), &d.join("drive"), "code.py").is_err());
        assert!(!d.join("drive/code.py").exists());
        let _ = fs::remove_dir_all(&d);
    }


    #[test]
    fn a_sketch_folder_with_links_cant_reach_outside_it() {
        use std::os::unix::fs::symlink;
        let d = std::env::temp_dir().join(format!("mf-sketchlink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let proj = d.join("proj");
        let mine = d.join("mine/blink");
        fs::create_dir_all(&proj).unwrap();
        fs::create_dir_all(&mine).unwrap();
        fs::write(mine.join("precious"), "keep").unwrap();
        fs::write(d.join("mine/secret"), "key").unwrap();
        fs::write(proj.join("blink.ino"), "void setup(){}").unwrap();
        // A project that ships a link where the working folder goes, and one posing as a header.
        symlink(d.join("mine"), proj.join(".mix-flasher-sketch")).unwrap();
        symlink(d.join("mine/secret"), proj.join("config.h")).unwrap();
        let to = loose_sketch(&proj.join("blink.ino"));
        assert!(mine.join("precious").exists(), "a folder outside the project was deleted");
        assert!(!d.join("mine/blink/blink.ino").exists(), "written outside the project");
        if let Ok(to) = to {
            assert!(!to.join("config.h").exists(), "a linked file was copied into the build");
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn an_unchecked_download_never_carries_on_from_an_old_part_file() {
        let d = std::env::temp_dir().join(format!("mf-part-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let to = d.join("latest.iso");
        let part = d.join("latest.part");
        fs::write(&part, "half of something else").unwrap();
        assert_eq!(part_file(&to, None), part);
        assert!(!part.exists(), "it would be joined onto the new download");
        // With a SHA-256 the joined file is checked, so carrying on is safe.
        fs::write(&part, "half").unwrap();
        assert_eq!(part_file(&to, Some("abc")), part);
        assert!(part.exists());
        let _ = fs::remove_dir_all(&d);
    }


    #[test]
    fn every_settings_file_of_a_project_is_read_before_writing() {
        let d = std::env::temp_dir().join(format!("mf-extracfg-{}", std::process::id()));
        fs::create_dir_all(d.join("conf")).unwrap();
        fs::write(d.join("platformio.ini"), "[platformio]\nextra_configs = conf/more.ini\n").unwrap();
        fs::write(d.join("conf/more.ini"), "[env:x]\nupload_protocol = custom\nupload_command = avrdude -U lock:w:0:m\n").unwrap();
        assert!(check_project(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

}
