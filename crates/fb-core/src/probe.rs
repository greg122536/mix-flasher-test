//! A read-only report of what Mix Flasher sees: `mix-flasher --probe`.
//!
//! It only reads sysfs, /proc and $PATH. It never opens a programmer for writing, never talks to a
//! chip and never writes to a drive, so it is safe to run with real hardware plugged in.

use crate::{deps, devices, disks};
use std::fmt::Write;

pub fn report() -> String {
    render(&devices::scan(), &disks::scan(), &deps::check(), deps::family())
}

pub fn render(devs: &[devices::Device], drives: &[disks::Disk], tools: &[deps::Status], fam: deps::Family) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "Mix Flasher probe (read-only: nothing is written)\n");
    let _ = writeln!(s, "USB devices");
    if devs.is_empty() {
        let _ = writeln!(s, "  none recognised");
    }
    for d in devs {
        let _ = writeln!(
            s,
            "  {:04x}:{:04x}  {}  [{:?}]  port {}{}{}",
            d.vendor,
            d.product,
            d.known.name,
            d.known.role,
            d.port,
            if d.ttys.is_empty() { String::new() } else { format!("  {}", d.ttys.join(", ")) },
            if d.accessible { "" } else { "  (no permission: install the udev rule)" }
        );
    }
    let _ = writeln!(s, "\nDrives");
    if drives.is_empty() {
        let _ = writeln!(s, "  none");
    }
    for d in drives {
        let state = match &d.blocked {
            Some(why) => format!("BLOCKED: {why}"),
            None => "could be offered as a target".to_string(),
        };
        let _ = writeln!(s, "  {}  {}  {}  {}", d.path(), d.size_text(), d.model, state);
    }
    let _ = writeln!(s, "\nTools ({})", fam.label());
    for t in tools {
        let _ = writeln!(s, "  {:<14} {}", t.tool.name, t.found.map_or("missing".to_string(), |b| format!("found ({b})")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_devices_blocks_and_tools() {
        let dev = devices::Device {
            known: devices::identify(0x1a86, 0x5512, None).unwrap(),
            vendor: 0x1a86,
            product: 0x5512,
            serial: None,
            port: "1-2".into(),
            ttys: vec![],
            accessible: false,
        };
        let disk = disks::Disk {
            name: "nvme0n1".into(),
            model: "Internal".into(),
            bytes: 512 << 30,
            removable: false,
            usb: false,
            built_in: true,
            mounts: vec!["/".into()],
            blocked: Some("runs this computer".into()),
        };
        let tools = deps::check_with(|b| b == "flashprog");
        let r = render(&[dev], &[disk], &tools, deps::Family::Arch);
        assert!(r.contains("1a86:5512") && r.contains("no permission"));
        assert!(r.contains("/dev/nvme0n1") && r.contains("BLOCKED: runs this computer"));
        assert!(r.contains("found (flashprog)") && r.contains("missing"));
    }
}
