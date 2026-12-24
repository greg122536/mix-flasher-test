//! Makes program output readable: strips terminal colour codes, keeps the full log of a failed
//! build in a private file, and says in plain words why a build failed.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::connect::Board;
use crate::install;

/// Removes terminal escape sequences (colours, cursor moves, window titles) and other control
/// characters, keeping tabs and line breaks.
#[must_use]
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            if !c.is_control() || c == '\n' || c == '\t' {
                out.push(c);
            }
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one letter or symbol from @ to ~.
            Some('[') => {
                for x in chars.by_ref() {
                    if ('@'..='~').contains(&x) {
                        break;
                    }
                }
            }
            // OSC: ends with BEL or ESC \.
            Some(']') => {
                while let Some(x) = chars.next() {
                    if x == '\u{7}' {
                        break;
                    }
                    if x == '\u{1b}' {
                        chars.next_if_eq(&'\\');
                        break;
                    }
                }
            }
            // Character set choice: one more character.
            Some('(' | ')') => {
                chars.next();
            }
            _ => {}
        }
    }
    out
}

/// How many build logs are kept.
const KEEP_LOGS: usize = 10;

/// Writes the full output of a failed build to a file only you can read, in `dir`.
pub fn save_build_log(dir: &Path, output: &str) -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let path = dir.join(format!("build-{stamp}.log"));
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
    f.write_all(output.as_bytes())?;
    // Names sort by time: drop the oldest.
    let mut logs: Vec<PathBuf> = fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("build-"))).collect();
    logs.sort();
    for old in logs.iter().take(logs.len().saturating_sub(KEEP_LOGS)) {
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

/// Where failed builds are logged.
#[must_use]
pub fn log_dir() -> PathBuf {
    install::Dirs::roots().0.join("logs")
}

const ERROR_MARKS: &[&str] = &["error:", "Error: ", "No such file or directory", "was not declared in this scope", "Error compiling for board", "Invalid FQBN", "Unknown FQBN", "Sketch too big", "will not fit in region"];

/// How many error lines are shown.
const SHOWN: usize = 4;

/// Long folder paths cut down to the file name, so a line can be read.
fn shorten(line: &str) -> String {
    line.split(' ')
        .map(|w| {
            let start = w.find('/').filter(|&i| w[..i].chars().all(|c| matches!(c, '"' | '\'' | '(')));
            match (start, w.trim_end_matches('/').rfind('/')) {
                (Some(a), Some(b)) => format!("{}{}", &w[..a], &w[b + 1..]),
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lines of a build's output that name the problem, shortened and without repeats.
#[must_use]
pub fn error_lines(output: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in output.lines() {
        let l = strip_ansi(l);
        if ERROR_MARKS.iter().any(|m| l.contains(m)) {
            let s = shorten(l.trim());
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// The header named by a "fatal error: X.h: No such file or directory" line.
fn missing_header(line: &str) -> Option<&str> {
    let before = line.split_once(": No such file or directory")?.0;
    let name = before.rsplit(' ').next()?;
    [".h", ".hpp"].iter().any(|e| name.ends_with(e)).then_some(name)
}

/// The name between quotes in "'X' was not declared".
fn undeclared(line: &str) -> Option<&str> {
    if !line.contains("was not declared") && !line.contains("has not been declared") {
        return None;
    }
    let rest = &line[line.find(['\'', '\u{2018}'])?..];
    rest.split(['\'', '\u{2018}', '\u{2019}']).nth(1)
}

const OLD_ESP32: &str = "This project hasn't been updated for ESP32 board package 4.x, which changed this part (for Bluetooth, BLEDevice.h became BLE.h). Its author needs to update it.";

/// What to tell the person about the common causes.
#[must_use]
pub fn build_hints(board: Board, errors: &[String]) -> Vec<String> {
    let esp = board.esptool_chip().is_some();
    let mut hints: Vec<String> = Vec::new();
    let other_board = |made_for: &str| format!("This looks like it was written for {made_for}, but you picked {}. Choose the right board at the top and try again.", board.name());
    for l in errors {
        let hint = if let Some(h) = missing_header(l) {
            let file = h.rsplit('/').next().unwrap_or(h);
            if file.starts_with("BLE") && esp {
                Some(OLD_ESP32.to_string())
            } else if !esp && (file == "WiFi.h" && board == Board::Uno || file.starts_with("BLE") && board == Board::Uno || file.starts_with("esp_") || h.starts_with("freertos/") || h.starts_with("driver/")) {
                Some(other_board("an ESP32"))
            } else if esp && (h.starts_with("avr/") || h == "util/delay.h") {
                Some(other_board("an Arduino Uno"))
            } else if let Some(libs) = install::libraries_for(file) {
                Some(format!("It needs the \u{201c}{}\u{201d} library, which isn't installed.", libs.join("\u{201d} and \u{201c}")))
            } else {
                Some(format!("A library is missing: it asks for {h}, which Mix Flasher doesn't know. The project's instructions should name the library to add."))
            }
        } else if let Some(name) = undeclared(l) {
            match name {
                "BLEDevice" | "ledcSetup" | "ledcAttachPin" | "ledcDetachPin" if esp => Some(OLD_ESP32.to_string()),
                "PORTB" | "PORTC" | "PORTD" | "DDRB" | "DDRC" | "DDRD" if esp => Some(other_board("an Arduino Uno")),
                "LED_BUILTIN" => Some(format!("The {} has no built-in LED under that name. The project was probably made for another board: check you picked the right one.", board.name())),
                _ => None,
            }
        } else if l.contains("Invalid FQBN") || l.contains("Unknown FQBN") || l.contains("Unknown board ID") {
            Some("The board chosen for this build isn't one the tools know. Check you picked the right board.".to_string())
        } else if l.contains("Sketch too big") || l.contains("will not fit in region") {
            Some(format!("The program is too big for the {}. It probably needs a board with more room.", board.name()))
        } else {
            None
        };
        if let Some(h) = hint {
            if !hints.contains(&h) {
                hints.push(h);
            }
        }
    }
    hints
}

/// The message for a failed build: the first error lines, then hints. `None` if the output
/// names no error (so the caller can use what else it knows).
#[must_use]
pub fn summarize_build(board: Board, output: &str) -> Option<String> {
    let errors = error_lines(output);
    if errors.is_empty() {
        return None;
    }
    let mut text = errors.iter().take(SHOWN).cloned().collect::<Vec<_>>().join("\n");
    if errors.len() > SHOWN {
        text.push_str(&format!("\n(and {} more)", errors.len() - SHOWN));
    }
    let hints = build_hints(board, &errors);
    if !hints.is_empty() {
        text.push_str("\n\n");
        text.push_str(&hints.join("\n"));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_are_removed() {
        assert_eq!(strip_ansi("\u{1b}[92mUsed platform\u{1b}[0m Version"), "Used platform Version");
        assert_eq!(strip_ansi("\u{1b}]0;title\u{7}a\u{1b}]8;;x\u{1b}\\b\u{1b}(Bc\td\r"), "abc\td");
        assert_eq!(strip_ansi("plain [1] text"), "plain [1] text");
        assert_eq!(strip_ansi("cut off\u{1b}["), "cut off");
    }

    #[test]
    fn a_missing_library_is_named_and_paths_are_shortened() {
        let out = "\u{1b}[91m/home/someone/.cache/x/blink/blink.ino:3:10: fatal error: FastLED.h: No such file or directory\u{1b}[0m\ncompilation terminated.\nError during build: exit status 1\n";
        let s = summarize_build(Board::Uno, out).unwrap();
        assert!(s.starts_with("blink.ino:3:10: fatal error: FastLED.h"), "{s}");
        assert!(!s.contains("someone"));
        assert!(s.contains("\u{201c}FastLED\u{201d} library"));
    }

    #[test]
    fn old_esp32_code_and_wrong_boards_are_recognised() {
        let ble = "a.ino:1:10: fatal error: BLEDevice.h: No such file or directory";
        assert!(summarize_build(Board::Esp32S3, ble).unwrap().contains("ESP32 board package 4.x"));
        let ledc = "a.ino:9:3: error: 'ledcSetup' was not declared in this scope";
        assert!(summarize_build(Board::Esp32, ledc).unwrap().contains("4.x"));
        let wifi = "a.ino:1:10: fatal error: WiFi.h: No such file or directory";
        assert!(summarize_build(Board::Uno, wifi).unwrap().contains("written for an ESP32"));
        let avr = "a.ino:1:10: fatal error: avr/wdt.h: No such file or directory";
        assert!(summarize_build(Board::Esp32C3, avr).unwrap().contains("Arduino Uno"));
    }

    #[test]
    fn many_errors_are_cut_to_the_first_few() {
        let out: String = (1..=7).map(|i| format!("a.ino:{i}:1: error: x\n")).collect();
        let s = summarize_build(Board::Uno, &out).unwrap();
        assert!(s.contains("(and 3 more)") && !s.contains("a.ino:5"));
        assert_eq!(summarize_build(Board::Uno, "Error during build: exit status 1"), None);
    }

    #[test]
    fn the_full_log_is_private_and_old_ones_go() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mf-logs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..KEEP_LOGS + 2 {
            fs::write(dir.join(format!("build-0{i:03}.log")), "old").unwrap();
        }
        let p = save_build_log(&dir, "everything").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "everything");
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), KEEP_LOGS);
        let _ = fs::remove_dir_all(&dir);
    }
}
