//! Copies files onto a Flipper Zero's SD card through its USB serial command line.
//!
//! Uses the Flipper's own CLI commands (`storage mkdir`, `storage remove`,
//! `storage write_chunk`). write_chunk appends, so an old file of the same name is removed first,
//! and big files go in small chunks.
//!
//! A firmware update goes the way the Flipper's own tools do it: the package is copied to
//! `/ext/update/<folder>/`, each file is compared by MD5, then `update install <folder>/update.fuf`
//! makes the Flipper check it, restart and install it.

use crate::flipper_check::{parse_space, DateTime, Replies, Space, TEST_FILE};
use md5::{Digest, Md5};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::process::Command;
use std::time::{Duration, Instant};

const PROMPT: &str = ">: ";
const CHUNK: usize = 512;
const UPDATE_CHUNK: usize = 8192;
const UPDATE_ROOT: &str = "/ext/update";

/// One thing to send: a command line, then (for write_chunk) the bytes once it says "Ready".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Send {
    pub line: String,
    pub data: Option<Vec<u8>>,
}

/// The commands that put `files` (full SD paths) on the card.
#[must_use]
pub fn commands(files: &[(String, Vec<u8>)]) -> Vec<Send> {
    commands_in(files, CHUNK)
}

fn commands_in(files: &[(String, Vec<u8>)], size: usize) -> Vec<Send> {
    let mut out = Vec::new();
    let mut dirs: Vec<String> = Vec::new();
    for (path, _) in files {
        if let Some((dir, _)) = path.rsplit_once('/') {
            // Make every folder on the way: /ext/apps, then /ext/apps/Misc.
            let mut acc = String::new();
            for part in dir.split('/').filter(|p| !p.is_empty()).skip(1) {
                acc.push('/');
                acc.push_str(part);
                let full = format!("/ext{acc}");
                if !dirs.contains(&full) && full != "/ext" {
                    out.push(Send { line: format!("storage mkdir {full}"), data: None });
                    dirs.push(full);
                }
            }
        }
    }
    for (path, body) in files {
        out.push(Send { line: format!("storage remove {path}"), data: None });
        for chunk in body.chunks(size) {
            out.push(Send { line: format!("storage write_chunk {path} {}", chunk.len()), data: Some(chunk.to_vec()) });
        }
        if body.is_empty() {
            out.push(Send { line: format!("storage write_chunk {path} 0"), data: Some(Vec::new()) });
        }
    }
    out
}

/// Reads until one of `wants` shows up. Err holds whatever did arrive.
fn read_any(port: &mut impl Read, wants: &[&str], max: Duration) -> Result<String, String> {
    let start = Instant::now();
    let mut got = Vec::new();
    let mut buf = [0u8; 256];
    while start.elapsed() < max {
        match port.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if wants.iter().any(|w| text.contains(w)) {
                    return Ok(text.into_owned());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    Err(String::from_utf8_lossy(&got).into_owned())
}

fn read_until(port: &mut impl Read, want: &str, max: Duration) -> Result<String, String> {
    read_any(port, &[want], max).map_err(|_| "The Flipper didn't answer. Is qFlipper or another app using it? Close it and try again.".into())
}

/// Opens the serial port and waits for the Flipper's prompt.
fn open(port: &str) -> Result<std::fs::File, String> {
    let _ = Command::new("stty").args(["-F", port, "230400", "raw", "-echo", "min", "0", "time", "1"]).status();
    let mut p = OpenOptions::new().read(true).write(true).open(port).map_err(|e| format!("Couldn't open the Flipper's port: {e}"))?;
    p.write_all(b"\r").map_err(|e| e.to_string())?;
    read_until(&mut p, PROMPT, Duration::from_secs(5))?;
    // A welcome message can bring a second prompt: read until it goes quiet, so each later reply
    // belongs to its own command.
    let start = Instant::now();
    let mut rest = [0u8; 256];
    while start.elapsed() < Duration::from_secs(2) && p.read(&mut rest).is_ok_and(|n| n > 0) {}
    Ok(p)
}

/// Sends one command line and returns the reply, up to the next prompt.
fn ask(p: &mut (impl Read + Write), line: &str, max: Duration) -> Result<String, String> {
    p.write_all(format!("{line}\r").as_bytes()).map_err(|e| e.to_string())?;
    read_until(p, PROMPT, max)
}

fn send_all(p: &mut (impl Read + Write), cmds: &[Send], say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let total: usize = cmds.iter().filter_map(|s| s.data.as_ref()).map(Vec::len).sum();
    let (mut sent, mut told) = (0, 0);
    for s in cmds {
        p.write_all(format!("{}\r", s.line).as_bytes()).map_err(|e| e.to_string())?;
        if let Some(data) = &s.data {
            read_until(p, "Ready", Duration::from_secs(5))?;
            p.write_all(data).map_err(|e| e.to_string())?;
            sent += data.len();
        }
        let reply = read_until(p, PROMPT, Duration::from_secs(10))?;
        let bad = reply.contains("Storage error") && !s.line.starts_with("storage mkdir") && !s.line.starts_with("storage remove");
        if bad {
            return Err(format!("The Flipper refused \"{}\". Is there an SD card in it, with room on it?", s.line));
        }
        if s.line.starts_with("storage remove") {
            say(&format!("Copying {}", s.line.trim_start_matches("storage remove ")));
        }
        // Big copies take minutes: say how far along they are now and then.
        if total > 1024 * 1024 && sent * 10 / total > told {
            told = sent * 10 / total;
            say(&format!("{}0% copied", told));
        }
    }
    Ok(())
}

/// Sends `files` over the Flipper's serial port.
pub fn write_files(port: &str, files: &[(String, Vec<u8>)], say: &mut dyn FnMut(&str)) -> Result<(), String> {
    send_all(&mut open(port)?, &commands(files), say)?;
    say("Files are on the Flipper.");
    Ok(())
}

/// The command that makes the Flipper install the update in `/ext/update/<dir>/`.
#[must_use]
pub fn install_command(dir: &str) -> String {
    format!("update install {UPDATE_ROOT}/{dir}/update.fuf")
}

/// Copies an update package's files to `/ext/update/<dir>/` and compares every one.
/// `dir` and the file names must be plain (see [`crate::unpack::update_package`]).
pub fn copy_update(port: &str, dir: &str, files: &[(String, Vec<u8>)], say: &mut dyn FnMut(&str)) -> Result<(), String> {
    copy_update_to(&mut open(port)?, dir, files, say)
}

fn copy_update_to(p: &mut (impl Read + Write), dir: &str, files: &[(String, Vec<u8>)], say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let full: Vec<(String, Vec<u8>)> = files.iter().map(|(n, b)| (format!("{UPDATE_ROOT}/{dir}/{n}"), b.clone())).collect();
    send_all(p, &commands_in(&full, UPDATE_CHUNK), say)?;
    say("Checking the copy.");
    for (path, body) in &full {
        let want: String = Md5::digest(body).iter().map(|b| format!("{b:02x}")).collect();
        if !ask(p, &format!("storage md5 {path}"), Duration::from_secs(90))?.contains(&want) {
            return Err(format!("{path} didn't arrive intact, so the update wasn't started. Press Write to try again."));
        }
    }
    say("The update is on the Flipper and matches.");
    Ok(())
}

/// Tells the Flipper to check the package and install it. It restarts if it accepts.
pub fn start_update(port: &str, dir: &str, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    start_update_on(&mut open(port)?, dir, say)
}

fn start_update_on(p: &mut (impl Read + Write), dir: &str, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    p.write_all(format!("{}\r", install_command(dir)).as_bytes()).map_err(|e| e.to_string())?;
    // The port can vanish as it restarts, so what arrived before that counts too.
    let reply = read_any(p, &["Restarting", "Stopping update"], Duration::from_secs(30)).unwrap_or_else(|got| got);
    if let Some(why) = reply.split("Error: ").nth(1) {
        let why = why.split(". Stopping").next().unwrap_or(why).trim();
        return Err(format!("The Flipper refused the update: {why}. Its firmware wasn't changed."));
    }
    if !reply.contains("\nOK.") {
        return Err("The Flipper didn't say it started the update. If its screen shows an update, leave it plugged in; if not, press Write to try again.".into());
    }
    say("The Flipper accepted the update and is restarting to install it.");
    Ok(())
}

/// Asks the Flipper about itself for "Check my Flipper". The only thing written is a small test
/// file on the SD card, which is removed again.
pub fn check(port: &str, say: &mut dyn FnMut(&str)) -> Result<Replies, String> {
    check_on(&mut open(port)?, say)
}

fn check_on(p: &mut (impl Read + Write), say: &mut dyn FnMut(&str)) -> Result<Replies, String> {
    let wait = Duration::from_secs(10);
    say("Reading the firmware and radio");
    let device = ask(p, "info device", wait)?;
    say("Reading the battery");
    let power = ask(p, "info power", wait)?;
    say("Reading the SD card");
    // Counting the free space on a big card takes a while.
    let sd = ask(p, "storage info /ext", Duration::from_secs(60))?;
    let int = ask(p, "storage info /int", Duration::from_secs(60))?;
    let date = ask(p, "date", wait)?;
    let uptime = ask(p, "uptime", wait)?;
    let sd_write = if matches!(parse_space(&sd), Space::Found { .. }) {
        say("Testing that the card takes writes");
        Some(test_write(p))
    } else {
        None
    };
    Ok(Replies { device, power, sd, int, date, uptime, sd_write })
}

/// Writes a small file, compares it and removes it.
fn test_write(p: &mut (impl Read + Write)) -> Result<(), String> {
    const BODY: &[u8] = b"Mix Flasher SD card check\n";
    let wait = Duration::from_secs(10);
    let remove = format!("storage remove {TEST_FILE}");
    // An old one would be added to, not replaced.
    ask(p, &remove, wait)?;
    let result = (|| {
        p.write_all(format!("storage write_chunk {TEST_FILE} {}\r", BODY.len()).as_bytes()).map_err(|e| e.to_string())?;
        let got = read_any(p, &["Ready", PROMPT], wait).map_err(|_| "The Flipper didn't answer.".to_string())?;
        if !got.contains("Ready") {
            return Err("The Flipper couldn't create the file.".to_string());
        }
        p.write_all(BODY).map_err(|e| e.to_string())?;
        if read_until(p, PROMPT, wait)?.contains("Storage error") {
            return Err("Writing to it failed.".to_string());
        }
        let want: String = Md5::digest(BODY).iter().map(|b| format!("{b:02x}")).collect();
        if !ask(p, &format!("storage md5 {TEST_FILE}"), wait)?.contains(&want) {
            return Err("What was read back isn't what was written.".to_string());
        }
        Ok(())
    })();
    let removed = ask(p, &remove, wait);
    result?;
    if removed?.contains("Storage error") {
        return Err(format!("The test file {TEST_FILE} couldn't be removed."));
    }
    Ok(())
}

/// Sets the Flipper's clock.
pub fn set_clock(port: &str, now: DateTime) -> Result<(), String> {
    set_clock_on(&mut open(port)?, now)
}

fn set_clock_on(p: &mut (impl Read + Write), now: DateTime) -> Result<(), String> {
    if ask(p, &now.set_command(), Duration::from_secs(10))?.contains("New datetime is") {
        Ok(())
    } else {
        Err("The Flipper didn't accept the time.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_first_old_file_removed_then_chunks() {
        let big = vec![7u8; 1200];
        let c = commands(&[("/ext/apps/Misc/game.fap".into(), big), ("/ext/music_player/a.fmf".into(), b"x".to_vec())]);
        let lines: Vec<&str> = c.iter().map(|s| s.line.as_str()).collect();
        assert_eq!(lines[0], "storage mkdir /ext/apps");
        assert_eq!(lines[1], "storage mkdir /ext/apps/Misc");
        assert_eq!(lines[2], "storage mkdir /ext/music_player");
        assert_eq!(lines[3], "storage remove /ext/apps/Misc/game.fap");
        assert_eq!(lines[4], "storage write_chunk /ext/apps/Misc/game.fap 512");
        assert_eq!(lines[6], "storage write_chunk /ext/apps/Misc/game.fap 176");
        let sent: usize = c.iter().filter_map(|s| s.data.as_ref()).map(Vec::len).sum();
        assert_eq!(sent, 1201);
    }

    /// Answers like the Flipper's command line, keeping what's written.
    #[derive(Default)]
    struct FakeFlipper {
        out: std::collections::VecDeque<u8>,
        files: std::collections::HashMap<String, Vec<u8>>,
        lines: Vec<String>,
        waiting: Option<(String, usize)>,
        damage: bool,
        refuse: bool,
    }

    impl Read for FakeFlipper {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.out.is_empty() {
                return Err(std::io::Error::other("gone"));
            }
            self.out.read(buf)
        }
    }

    impl Write for FakeFlipper {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            if let Some((path, n)) = self.waiting.take() {
                assert_eq!(data.len(), n);
                self.files.entry(path).or_default().extend_from_slice(data);
                self.out.extend(b"\r\n>: ");
                return Ok(n);
            }
            let line = String::from_utf8_lossy(data).trim_end().to_string();
            self.lines.push(line.clone());
            let words: Vec<&str> = line.split(' ').collect();
            let reply = match words.as_slice() {
                ["storage", "write_chunk", path, n] => {
                    self.waiting = Some(((*path).to_string(), n.parse().unwrap()));
                    "Ready\r\n".to_string()
                }
                ["storage", "md5", path] => {
                    let mut body = self.files[*path].clone();
                    if self.damage {
                        body.push(0);
                    }
                    let hex: String = Md5::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
                    format!("{hex}\r\n>: ")
                }
                ["storage", "info", "/ext"] => "1000KiB total\r\n900KiB free\r\n>: ".to_string(),
                ["storage", "remove", path] => {
                    self.files.remove(*path);
                    ">: ".to_string()
                }
                ["date", _, _, _] => "New datetime is: x\r\n>: ".to_string(),
                ["update", "install", _] if self.refuse => "Verifying update package\r\nError: Hardware target mismatch. Stopping update.\r\n>: ".to_string(),
                ["update", "install", _] => "Verifying update package\r\nOK.\r\nRestarting to apply update. BRB\r\n".to_string(),
                _ => ">: ".to_string(),
            };
            self.out.extend(reply.bytes());
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn an_update_is_copied_compared_then_installed() {
        assert_eq!(install_command("f7-update-x"), "update install /ext/update/f7-update-x/update.fuf");
        let files = vec![("update.fuf".to_string(), b"list".to_vec()), ("firmware.dfu".to_string(), vec![3; 20_000])];
        let mut f = FakeFlipper::default();
        copy_update_to(&mut f, "f7-update-x", &files, &mut |_| {}).unwrap();
        start_update_on(&mut f, "f7-update-x", &mut |_| {}).unwrap();
        assert_eq!(f.lines[0], "storage mkdir /ext/update");
        assert_eq!(f.lines[1], "storage mkdir /ext/update/f7-update-x");
        assert_eq!(f.files["/ext/update/f7-update-x/firmware.dfu"], vec![3; 20_000]);
        assert_eq!(f.lines.last().unwrap(), "update install /ext/update/f7-update-x/update.fuf");
    }

    #[test]
    fn a_damaged_copy_or_a_refusal_is_reported() {
        let files = vec![("update.fuf".to_string(), b"list".to_vec())];
        let mut f = FakeFlipper { damage: true, ..Default::default() };
        assert!(copy_update_to(&mut f, "d", &files, &mut |_| {}).unwrap_err().contains("wasn't started"));
        let mut f = FakeFlipper { refuse: true, ..Default::default() };
        assert!(start_update_on(&mut f, "d", &mut |_| {}).unwrap_err().contains("Hardware target mismatch"));
    }

    #[test]
    fn a_check_leaves_no_file_behind_and_notices_a_bad_card() {
        let mut f = FakeFlipper::default();
        let r = check_on(&mut f, &mut |_| {}).unwrap();
        assert_eq!(r.sd_write, Some(Ok(())));
        assert!(f.files.is_empty());
        assert_eq!(f.lines[0], "info device");
        // Only the test file is ever written or removed.
        assert!(f.lines.iter().filter(|l| l.contains("write") || l.contains("remove")).all(|l| l.contains(TEST_FILE)), "{:?}", f.lines);
        let mut f = FakeFlipper { damage: true, ..Default::default() };
        assert!(check_on(&mut f, &mut |_| {}).unwrap().sd_write.unwrap().is_err());
        assert!(f.files.is_empty());
    }

    #[test]
    fn the_clock_is_set_with_the_weekday() {
        let mut f = FakeFlipper::default();
        set_clock_on(&mut f, DateTime { year: 2026, month: 1, day: 5, hour: 9, minute: 8, second: 7 }).unwrap();
        assert_eq!(f.lines, ["date 2026-01-05 09:08:07 1"]);
    }
}
