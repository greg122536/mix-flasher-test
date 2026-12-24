//! Sensors plugged in with a USB cable: each /dev/ttyACM* or /dev/ttyUSB* is read for the framed
//! packets of fb-core's `wire` (the board's own log text on the same line is ignored).

use crate::Msg;
use fb_core::wire::{Deframer, Item};
use std::collections::HashSet;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, PoisonError};

/// Don't become this program's controlling terminal, so unplugging can't end the program.
/// The value is the same on x86, ARM and ARM64 Linux.
const O_NOCTTY: i32 = 0o400;

pub fn is_port_name(name: &str) -> bool {
    ["ttyACM", "ttyUSB"].iter().any(|p| name.strip_prefix(p).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
}

#[derive(Default)]
pub struct Ports {
    open: Arc<Mutex<HashSet<String>>>,
}

impl Ports {
    /// Starts a reader for each serial port that doesn't have one yet.
    pub fn scan(&self, to: &SyncSender<Msg>) {
        let Ok(dir) = std::fs::read_dir("/dev") else { return };
        for name in dir.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_port_name(n)) {
            if !self.open.lock().unwrap_or_else(PoisonError::into_inner).insert(name.clone()) {
                continue;
            }
            let (open, to) = (self.open.clone(), to.clone());
            std::thread::spawn(move || {
                read_port(&format!("/dev/{name}"), &to);
                // Forgotten, so the next scan tries again (it may have been unplugged).
                open.lock().unwrap_or_else(PoisonError::into_inner).remove(&name);
            });
        }
    }
}

fn read_port(port: &str, to: &SyncSender<Msg>) {
    // Raw bytes at RuView's usual speed; -hupcl avoids resetting the board on every close.
    let set = Command::new("stty").args(["-F", port, "115200", "raw", "-echo", "clocal", "-hupcl", "min", "1", "time", "0"]).stderr(Stdio::null()).status();
    if !set.is_ok_and(|s| s.success()) {
        return;
    }
    let Ok(mut f) = std::fs::OpenOptions::new().read(true).custom_flags(O_NOCTTY).open(port) else { return };
    let mut deframer = Deframer::default();
    let mut buf = [0u8; 1024];
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        for item in deframer.push(&buf[..n]) {
            if let Item::Packet(p) = item {
                if to.send(Msg::Usb(p)).is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_usb_serial_ports_are_opened() {
        for n in ["ttyACM0", "ttyUSB12"] {
            assert!(is_port_name(n));
        }
        for n in ["ttyACM", "ttyS0", "ttyAMA0", "tty1", "ttyUSB0x"] {
            assert!(!is_port_name(n), "{n}");
        }
    }
}
