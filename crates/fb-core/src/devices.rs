//! USB device detection: the CH341A BIOS programmer and the boards the "Program a device" tab supports.
//!
//! Devices are recognised by USB vendor and product ID, read from /sys/bus/usb/devices. The CH341A
//! programmer (1a86:5512) and the CH340 serial chip found on many ESP32 and Arduino boards (1a86:7523)
//! share a vendor ID, so matching is always on both IDs: the BIOS flasher never picks up a board.

use std::fs;
use std::path::{Path, PathBuf};

/// What a detected USB device is used for in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// A BIOS (SPI flash) programmer for the "Flash a BIOS" tab.
    BiosProgrammer,
    /// A microcontroller board, or the USB-serial chip on one.
    Board,
    /// A Raspberry Pi computer waiting in USB boot mode.
    PiUsbBoot,
    /// A debug probe or logic analyser for the "Reverse engineer" tab (ST-Link, CMSIS-DAP, J-Link...).
    DebugTool,
}

/// One entry in the table of known USB IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    pub vendor: u16,
    /// `None` matches every product of this vendor.
    pub product: Option<u16>,
    pub role: Role,
    /// If set, the device's own product name must contain this text too. Used where a USB ID is generic
    /// (the Flipper Zero uses STMicroelectronics' standard serial ID, shared by many gadgets).
    pub needs_name: Option<&'static str>,
    pub name: &'static str,
    /// Short plain-language hint shown under the name.
    pub hint: &'static str,
}

/// Known devices. Specific vendor+product entries come before vendor-wide ones, because the first match wins.
pub const KNOWN: &[Known] = &[
    Known { vendor: 0x0483, product: Some(0x5740), role: Role::Board, needs_name: Some("Flipper"), name: "Flipper Zero", hint: "Ready for firmware updates and apps." },
    Known { vendor: 0x0483, product: Some(0xdf11), role: Role::Board, needs_name: None, name: "STM32 in recovery (DFU) mode", hint: "Could be a Flipper Zero in recovery mode, or another STM32 device." },
    Known { vendor: 0x1a86, product: Some(0x5512), role: Role::BiosProgrammer, needs_name: None, name: "CH341A programmer", hint: "BIOS chip programmer. Check its 3.3 V before first use." },
    Known { vendor: 0x1a86, product: Some(0x7523), role: Role::Board, needs_name: None, name: "Board with CH340 USB chip", hint: "Usually an ESP32 or an Arduino clone such as the Elegoo UNO R3. Mix Flasher asks which one before flashing." },
    Known { vendor: 0x1a86, product: Some(0x55d4), role: Role::Board, needs_name: None, name: "Board with CH9102 USB chip", hint: "Usually an ESP32 board." },
    Known { vendor: 0x10c4, product: Some(0xea60), role: Role::Board, needs_name: None, name: "Board with CP210x USB chip", hint: "Usually an ESP32 dev board." },
    Known { vendor: 0x0403, product: Some(0x6001), role: Role::Board, needs_name: None, name: "Board with FTDI USB chip", hint: "A serial adapter or an older board." },
    Known { vendor: 0x1a86, product: Some(0x5523), role: Role::Board, needs_name: None, name: "Board or adapter with CH341 serial chip", hint: "Older WCH chip on clone boards and USB-serial adapters." },
    Known { vendor: 0x1a86, product: Some(0x55d3), role: Role::Board, needs_name: None, name: "Board with CH343 USB chip", hint: "Common on newer off-brand ESP32 boards (LilyGO, WeAct)." },
    Known { vendor: 0x1a86, product: Some(0x55d2), role: Role::Board, needs_name: None, name: "CH342 dual serial adapter", hint: "Two serial ports in one adapter." },
    Known { vendor: 0x1a86, product: Some(0x55e0), role: Role::Board, needs_name: None, name: "WCH CH55x / CH32 in bootloader", hint: "Cheap WCH microcontroller waiting for a program (wchisp)." },
    Known { vendor: 0x4348, product: Some(0x55e0), role: Role::Board, needs_name: None, name: "WCH CH55x in bootloader", hint: "Cheap WCH microcontroller waiting for a program (wchisp)." },
    Known { vendor: 0x10c4, product: Some(0xea70), role: Role::Board, needs_name: None, name: "CP2105 dual serial adapter", hint: "Two serial ports in one adapter." },
    Known { vendor: 0x0403, product: Some(0x6010), role: Role::Board, needs_name: None, name: "FTDI FT2232 (dual)", hint: "ESP-Prog, Tigard and many JTAG/SPI adapters. Can be a serial port or a programmer." },
    Known { vendor: 0x0403, product: Some(0x6014), role: Role::Board, needs_name: None, name: "FTDI FT232H", hint: "USB-serial, SPI or JTAG adapter." },
    Known { vendor: 0x0403, product: Some(0x6015), role: Role::Board, needs_name: None, name: "Board or adapter with FTDI FT-X chip", hint: "Serial adapter or off-brand board." },
    Known { vendor: 0x067b, product: Some(0x2303), role: Role::Board, needs_name: None, name: "Board or adapter with PL2303 chip", hint: "USB-serial adapter. Fakes of this chip are common and can be unreliable." },
    Known { vendor: 0x067b, product: Some(0x23a3), role: Role::Board, needs_name: None, name: "Board or adapter with PL2303GC chip", hint: "USB-serial adapter." },
    Known { vendor: 0x303a, product: None, role: Role::Board, needs_name: None, name: "ESP32 (built-in USB)", hint: "ESP32-S2, S3, C3 or C6." },
    Known { vendor: 0x2e8a, product: Some(0x000c), role: Role::DebugTool, needs_name: None, name: "Raspberry Pi Debug Probe (CMSIS-DAP)", hint: "SWD probe for almost any ARM chip, plus a serial port. A Pico running debugprobe shows up the same way." },
    Known { vendor: 0x2e8a, product: Some(0x0003), role: Role::Board, needs_name: None, name: "Raspberry Pi Pico (BOOTSEL)", hint: "Ready to take a .uf2 file. RP2040." },
    Known { vendor: 0x2e8a, product: Some(0x000f), role: Role::Board, needs_name: None, name: "Raspberry Pi Pico 2 (BOOTSEL)", hint: "Ready to take a .uf2 file. RP2350." },
    Known { vendor: 0x2e8a, product: Some(0x0005), role: Role::Board, needs_name: None, name: "Raspberry Pi Pico (MicroPython)", hint: "Running MicroPython." },
    Known { vendor: 0x2e8a, product: None, role: Role::Board, needs_name: None, name: "Raspberry Pi Pico", hint: "Running a program." },
    Known { vendor: 0x239a, product: None, role: Role::Board, needs_name: None, name: "CircuitPython board", hint: "Shows up as a CIRCUITPY drive." },
    Known { vendor: 0x2341, product: Some(0x0043), role: Role::Board, needs_name: None, name: "Arduino Uno R3", hint: "Uno with the 16U2 USB chip. Flashed with avrdude (board: arduino:avr:uno)." },
    Known { vendor: 0x2a03, product: Some(0x0043), role: Role::Board, needs_name: None, name: "Arduino Uno R3", hint: "Uno with the 16U2 USB chip. Flashed with avrdude (board: arduino:avr:uno)." },
    Known { vendor: 0x2341, product: Some(0x0001), role: Role::Board, needs_name: None, name: "Arduino Uno", hint: "Older Uno. Flashed with avrdude (board: arduino:avr:uno)." },
    Known { vendor: 0x2341, product: None, role: Role::Board, needs_name: None, name: "Arduino", hint: "An official Arduino board." },
    Known { vendor: 0x2a03, product: None, role: Role::Board, needs_name: None, name: "Arduino", hint: "An official Arduino board." },
    Known { vendor: 0x16d0, product: Some(0x0753), role: Role::Board, needs_name: None, name: "Digispark (ATtiny85) bootloader", hint: "Off-brand ATtiny85 board. It only listens for about 5 seconds after plugging in (micronucleus)." },
    Known { vendor: 0x16c0, product: Some(0x0478), role: Role::Board, needs_name: None, name: "Teensy in bootloader", hint: "Ready for a program (teensy_loader_cli)." },
    Known { vendor: 0x16c0, product: Some(0x0483), role: Role::Board, needs_name: None, name: "Teensy", hint: "Running a program." },
    Known { vendor: 0x1eaf, product: Some(0x0003), role: Role::Board, needs_name: None, name: "STM32 \u{201c}Blue Pill\u{201d} (Maple bootloader)", hint: "Off-brand STM32F103 board (dfu-util)." },
    Known { vendor: 0x1b4f, product: None, role: Role::Board, needs_name: None, name: "SparkFun board", hint: "Pro Micro and other SparkFun boards (and their clones)." },
    Known { vendor: 0x2886, product: None, role: Role::Board, needs_name: None, name: "Seeed Studio board", hint: "XIAO and other Seeed boards." },
    Known { vendor: 0x0483, product: Some(0x3748), role: Role::DebugTool, needs_name: None, name: "ST-Link V2", hint: "SWD probe for STM32 chips. Clones are fine for reading and writing." },
    Known { vendor: 0x0483, product: Some(0x374b), role: Role::DebugTool, needs_name: None, name: "ST-Link V2-1", hint: "The probe on a Nucleo board." },
    Known { vendor: 0x0483, product: Some(0x374e), role: Role::DebugTool, needs_name: None, name: "ST-Link V3", hint: "SWD probe for STM32 chips." },
    Known { vendor: 0x0483, product: Some(0x374f), role: Role::DebugTool, needs_name: None, name: "ST-Link V3", hint: "SWD probe for STM32 chips." },
    Known { vendor: 0x0483, product: Some(0x3752), role: Role::DebugTool, needs_name: None, name: "ST-Link V2-1", hint: "SWD probe for STM32 chips." },
    Known { vendor: 0x0483, product: Some(0x3753), role: Role::DebugTool, needs_name: None, name: "ST-Link V3", hint: "SWD probe for STM32 chips." },
    Known { vendor: 0x1d50, product: Some(0x6018), role: Role::DebugTool, needs_name: None, name: "Black Magic Probe", hint: "SWD/JTAG probe with GDB built in." },
    Known { vendor: 0x1d50, product: Some(0x608c), role: Role::DebugTool, needs_name: None, name: "Logic analyser (sigrok fx2lafw)", hint: "Watch the signals on a device's pins with PulseView." },
    Known { vendor: 0x0925, product: Some(0x3881), role: Role::DebugTool, needs_name: None, name: "Logic analyser (cheap 8-channel)", hint: "Works with PulseView: sigrok loads its own firmware into it." },
    Known { vendor: 0x1209, product: Some(0x7331), role: Role::DebugTool, needs_name: None, name: "Bus Pirate 5/6", hint: "Talks UART, SPI, I2C and more to unknown chips." },
    Known { vendor: 0x1366, product: None, role: Role::DebugTool, needs_name: None, name: "SEGGER J-Link", hint: "SWD/JTAG probe." },
    Known { vendor: 0x0a5c, product: Some(0x2711), role: Role::PiUsbBoot, needs_name: None, name: "Raspberry Pi 4 / CM4 (USB boot)", hint: "Waiting for rpiboot." },
    Known { vendor: 0x0a5c, product: Some(0x2764), role: Role::PiUsbBoot, needs_name: None, name: "Raspberry Pi (USB boot)", hint: "Waiting for rpiboot." },
];

/// Looks up a vendor and product ID in [`KNOWN`]. `name` is the device's own product name, if it gave one.
pub fn identify(vendor: u16, product: u16, name: Option<&str>) -> Option<&'static Known> {
    KNOWN.iter().find(|k| {
        k.vendor == vendor
            && k.product.is_none_or(|p| p == product)
            && k.needs_name.is_none_or(|n| name.is_some_and(|x| x.to_lowercase().contains(&n.to_lowercase())))
    })
}

/// A known USB device that is plugged in right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub known: &'static Known,
    pub vendor: u16,
    pub product: u16,
    /// The serial number, if the device reports one. Many CH341A clones don't.
    pub serial: Option<String>,
    /// The sysfs name, such as `1-2.3`. Stable while the device stays in the same port.
    pub port: String,
    /// Serial ports the device created, such as `/dev/ttyUSB0`.
    pub ttys: Vec<String>,
    /// False when the app can't open the device and needs the udev rule (see packaging/udev).
    pub accessible: bool,
}

impl Device {
    /// A key that identifies this device across scans: serial number if it has one, else its port.
    pub fn key(&self) -> String {
        format!("{:04x}:{:04x}:{}", self.vendor, self.product, self.serial.clone().unwrap_or_else(|| self.port.clone()))
    }
}

fn read_trim(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn read_hex(p: &Path) -> Option<u16> {
    read_trim(p).and_then(|s| u16::from_str_radix(&s, 16).ok())
}

/// Finds tty devices under one USB device's interfaces (ttyUSB* sits one level deeper than ttyACM*).
fn find_ttys(dev: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(intfs) = fs::read_dir(dev) else { return out };
    for intf in intfs.flatten() {
        let ip = intf.path();
        if !ip.join("bInterfaceNumber").exists() {
            continue;
        }
        let mut stack = vec![ip];
        for _ in 0..3 {
            let mut next = Vec::new();
            for d in stack {
                let Ok(rd) = fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name == "tty" {
                        if let Ok(t) = fs::read_dir(e.path()) {
                            out.extend(t.flatten().map(|x| format!("/dev/{}", x.file_name().to_string_lossy())));
                        }
                    } else if name.starts_with("ttyUSB") || name.starts_with("ttyACM") {
                        out.push(format!("/dev/{name}"));
                    } else if e.path().is_dir() && !e.path().is_symlink() {
                        next.push(e.path());
                    }
                }
            }
            stack = next;
        }
    }
    out.sort();
    out.dedup();
    out
}

/// True if this process can open the device node for reading and writing.
fn can_open(dev: &Path) -> bool {
    let (Some(bus), Some(num)) = (read_trim(&dev.join("busnum")), read_trim(&dev.join("devnum"))) else { return false };
    let (Ok(bus), Ok(num)) = (bus.parse::<u32>(), num.parse::<u32>()) else { return false };
    let node = PathBuf::from(format!("/dev/bus/usb/{bus:03}/{num:03}"));
    fs::OpenOptions::new().read(true).write(true).open(node).is_ok()
}

/// Scans a sysfs USB tree (normally /sys/bus/usb/devices) for known devices.
pub fn scan_at(root: &Path) -> Vec<Device> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(root) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        let (Some(v), Some(pr)) = (read_hex(&p.join("idVendor")), read_hex(&p.join("idProduct"))) else { continue };
        let product_name = read_trim(&p.join("product"));
        let Some(known) = identify(v, pr, product_name.as_deref()) else { continue };
        out.push(Device {
            known,
            vendor: v,
            product: pr,
            serial: read_trim(&p.join("serial")),
            port: e.file_name().to_string_lossy().to_string(),
            ttys: find_ttys(&p),
            accessible: can_open(&p),
        });
    }
    out.sort_by(|a, b| a.port.cmp(&b.port));
    out
}

/// Scans the real system.
pub fn scan() -> Vec<Device> {
    // For testing the window without hardware: a folder laid out like /sys/bus/usb/devices.
    if let Some(dir) = std::env::var_os("MIX_FLASHER_TEST_USB") {
        return scan_at(Path::new(&dir));
    }
    scan_at(Path::new("/sys/bus/usb/devices"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programmer_and_serial_chip_are_told_apart() {
        assert_eq!(identify(0x1a86, 0x5512, None).unwrap().role, Role::BiosProgrammer);
        assert_eq!(identify(0x1a86, 0x7523, None).unwrap().role, Role::Board);
        // An unknown product from the same vendor must not be treated as the programmer.
        assert!(identify(0x1a86, 0x1234, None).is_none());
    }

    #[test]
    fn vendor_wide_entries_match_any_product() {
        assert_eq!(identify(0x303a, 0x1001, None).unwrap().name, "ESP32 (built-in USB)");
        assert_eq!(identify(0x2e8a, 0x0003, None).unwrap().name, "Raspberry Pi Pico (BOOTSEL)");
        assert_eq!(identify(0x2e8a, 0x000a, None).unwrap().name, "Raspberry Pi Pico");
    }

    #[test]
    fn off_brand_boards_and_debug_tools_are_recognised() {
        assert_eq!(identify(0x1a86, 0x55d3, None).unwrap().role, Role::Board);
        assert_eq!(identify(0x067b, 0x2303, None).unwrap().role, Role::Board);
        assert_eq!(identify(0x16d0, 0x0753, None).unwrap().name, "Digispark (ATtiny85) bootloader");
        assert_eq!(identify(0x1b4f, 0x9206, None).unwrap().name, "SparkFun board");
        // The Debug Probe shares the Pico's vendor ID: its own entry must win over the Pico wildcard.
        assert_eq!(identify(0x2e8a, 0x000c, None).unwrap().role, Role::DebugTool);
        assert_eq!(identify(0x0483, 0x3748, None).unwrap().role, Role::DebugTool);
        assert_eq!(identify(0x1366, 0x0105, None).unwrap().role, Role::DebugTool);
    }

    #[test]
    fn only_the_ch341a_is_ever_a_bios_programmer_and_ids_are_unique() {
        let progs: Vec<_> = KNOWN.iter().filter(|k| k.role == Role::BiosProgrammer).collect();
        assert_eq!(progs.len(), 1);
        assert_eq!((progs[0].vendor, progs[0].product), (0x1a86, Some(0x5512)));
        let mut seen = std::collections::HashSet::new();
        for k in KNOWN {
            assert!(seen.insert((k.vendor, k.product, k.needs_name)), "{:04x}:{:?} listed twice", k.vendor, k.product);
        }
    }

    #[test]
    fn udev_rules_cover_every_known_device_and_nothing_wider() {
        let rules = include_str!("../../../packaging/udev/60-mix-flasher.rules");
        for k in KNOWN {
            let prod = k.product.map(|p| format!(", ATTRS{{idProduct}}==\"{p:04x}\"")).unwrap_or_default();
            for sub in ["usb", "tty"] {
                let line = format!("SUBSYSTEM==\"{sub}\", ATTRS{{idVendor}}==\"{:04x}\"{prod}, TAG+=\"uaccess\"", k.vendor);
                assert!(rules.lines().any(|l| l == line), "missing from the udev rules: {line}");
            }
        }
        // WCH's vendor ID must never be granted as a whole.
        assert!(!rules.lines().any(|l| l.contains("\"1a86\"") && !l.contains("idProduct")));
        assert!(!rules.contains("MODE=\"0666\""));
    }

    #[test]
    fn flipper_needs_its_name_because_its_usb_id_is_generic() {
        assert_eq!(identify(0x0483, 0x5740, Some("Flipper Zero Rx41")).unwrap().name, "Flipper Zero");
        assert!(identify(0x0483, 0x5740, Some("Virtual COM Port")).is_none());
        assert!(identify(0x0483, 0x5740, None).is_none());
    }

    #[test]
    fn every_entry_with_a_vendor_wide_match_comes_after_its_specific_ones() {
        for (i, k) in KNOWN.iter().enumerate() {
            if k.product.is_none() {
                assert!(KNOWN[i + 1..].iter().all(|later| later.vendor != k.vendor), "{} hides later entries", k.name);
            }
        }
    }

    #[test]
    fn scans_a_fake_sysfs_tree() {
        let root = std::env::temp_dir().join(format!("fb-usb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mk = |name: &str, v: &str, p: &str, serial: Option<&str>| {
            let d = root.join(name);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("idVendor"), format!("{v}\n")).unwrap();
            fs::write(d.join("idProduct"), format!("{p}\n")).unwrap();
            if let Some(s) = serial {
                fs::write(d.join("serial"), s).unwrap();
            }
            d
        };
        mk("1-1", "1a86", "5512", None);
        let esp = mk("1-2", "10c4", "ea60", Some("0001"));
        let tty = esp.join("1-2:1.0").join("ttyUSB0").join("tty").join("ttyUSB0");
        fs::create_dir_all(&tty).unwrap();
        fs::write(esp.join("1-2:1.0").join("bInterfaceNumber"), "00").unwrap();
        mk("1-3", "046d", "c52b", None); // a mouse receiver: not listed

        let found = scan_at(&root);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].known.role, Role::BiosProgrammer);
        assert_eq!(found[1].serial.as_deref(), Some("0001"));
        assert_eq!(found[1].ttys, vec!["/dev/ttyUSB0".to_string()]);
        fs::remove_dir_all(&root).unwrap();
    }
}
