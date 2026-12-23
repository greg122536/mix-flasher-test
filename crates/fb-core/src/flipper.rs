//! Copies files onto a Flipper Zero's SD card through its USB serial command line.
//!
//! Uses the Flipper's own CLI commands (`storage mkdir`, `storage remove`,
//! `storage write_chunk`). write_chunk appends, so an old file of the same name is removed first,
//! and big files go in small chunks.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::process::Command;
use std::time::{Duration, Instant};

const PROMPT: &str = ">: ";
const CHUNK: usize = 512;

/// One thing to send: a command line, then (for write_chunk) the bytes once it says "Ready".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Send {
    pub line: String,
    pub data: Option<Vec<u8>>,
}

/// The commands that put `files` (full SD paths) on the card.
#[must_use]
pub fn commands(files: &[(String, Vec<u8>)]) -> Vec<Send> {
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
        for chunk in body.chunks(CHUNK) {
            out.push(Send { line: format!("storage write_chunk {path} {}", chunk.len()), data: Some(chunk.to_vec()) });
        }
        if body.is_empty() {
            out.push(Send { line: format!("storage write_chunk {path} 0"), data: Some(Vec::new()) });
        }
    }
    out
}

fn read_until(port: &mut std::fs::File, want: &str, max: Duration) -> Result<String, String> {
    let start = Instant::now();
    let mut got = Vec::new();
    let mut buf = [0u8; 256];
    while start.elapsed() < max {
        match port.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                got.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&got).contains(want) {
                    return Ok(String::from_utf8_lossy(&got).into_owned());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("The Flipper stopped answering: {e}")),
        }
    }
    Err("The Flipper didn't answer. Is qFlipper or another app using it? Close it and try again.".into())
}

/// Sends `files` over the Flipper's serial port.
pub fn write_files(port: &str, files: &[(String, Vec<u8>)], say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let _ = Command::new("stty").args(["-F", port, "230400", "raw", "-echo", "min", "0", "time", "1"]).status();
    let mut p = OpenOptions::new().read(true).write(true).open(port).map_err(|e| format!("Couldn't open the Flipper's port: {e}"))?;
    p.write_all(b"\r").map_err(|e| e.to_string())?;
    read_until(&mut p, PROMPT, Duration::from_secs(5))?;
    for s in commands(files) {
        p.write_all(format!("{}\r", s.line).as_bytes()).map_err(|e| e.to_string())?;
        if let Some(data) = &s.data {
            read_until(&mut p, "Ready", Duration::from_secs(5))?;
            p.write_all(data).map_err(|e| e.to_string())?;
        }
        let reply = read_until(&mut p, PROMPT, Duration::from_secs(10))?;
        let bad = reply.contains("Storage error") && !s.line.starts_with("storage mkdir") && !s.line.starts_with("storage remove");
        if bad {
            return Err(format!("The Flipper refused \"{}\". Is there an SD card in it?", s.line));
        }
        if s.line.starts_with("storage remove") {
            say(&format!("Copying {}", s.line.trim_start_matches("storage remove ")));
        }
    }
    say("Files are on the Flipper.");
    Ok(())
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
}
