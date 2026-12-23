//! Guided plugging-in: which board you chose, what's actually plugged in, and what to do next.
//!
//! - If the board you chose is already plugged in (and in the right mode), the plug-in steps are
//!   skipped.
//! - If something else is plugged in, or the right board is in the wrong mode, or the app can't
//!   open it, you're told plainly and shown how to fix it.
//! - While flashing, the flashing tool's messages are read and common problems turned into steps
//!   (hold BOOT, press RESET, the wrong chip...).
//!
//! No GUI code here, so the Raspberry Pi hub can use it too.

use crate::devices::{Device, Role};

/// A board you can choose to set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Board {
    /// The original ESP32 (ESP32-WROOM / DevKit V1 and clones).
    Esp32,
    Esp32S3,
    Esp32C3,
    Esp32C6,
    Esp32C5,
    Pico,
    Pico2,
    /// Arduino Uno R3, Elegoo UNO R3 and clones.
    Uno,
    FlipperZero,
}

/// What to pick out in yellow on the board picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    None,
    /// The USB port to use, and the cable.
    Port,
    /// The BOOT (IO0) button on an ESP32.
    Boot,
    /// RESET / EN / RST.
    Reset,
    /// BOOT then RESET: hold one, tap the other.
    BootAndReset,
    /// The BOOTSEL button on a Pico.
    Bootsel,
}

/// One step of a guide, with what to pick out on the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub text: &'static str,
    pub highlight: Highlight,
}

impl Board {
    pub const ALL: [Board; 9] = [Board::Esp32S3, Board::Esp32, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5, Board::Pico, Board::Pico2, Board::Uno, Board::FlipperZero];

    pub fn name(self) -> &'static str {
        match self {
            Board::Esp32 => "ESP32 (original, DevKit / WROOM)",
            Board::Esp32S3 => "ESP32-S3",
            Board::Esp32C3 => "ESP32-C3",
            Board::Esp32C6 => "ESP32-C6",
            Board::Esp32C5 => "ESP32-C5",
            Board::Pico => "Raspberry Pi Pico / Pico W",
            Board::Pico2 => "Raspberry Pi Pico 2 / 2 W",
            Board::Uno => "Arduino Uno R3 (Elegoo and clones too)",
            Board::FlipperZero => "Flipper Zero",
        }
    }

    /// The chip name esptool reports, for the ESP32 family.
    pub fn esptool_chip(self) -> Option<&'static str> {
        match self {
            Board::Esp32 => Some("ESP32"),
            Board::Esp32S3 => Some("ESP32-S3"),
            Board::Esp32C3 => Some("ESP32-C3"),
            Board::Esp32C6 => Some("ESP32-C6"),
            Board::Esp32C5 => Some("ESP32-C5"),
            _ => None,
        }
    }

    /// The name esptool's --chip option takes ("esp32s3").
    #[must_use]
    pub fn esptool_arg(self) -> Option<String> {
        self.esptool_chip().map(|c| c.to_lowercase().replace('-', ""))
    }

    fn is_esp(self) -> bool {
        self.esptool_chip().is_some()
    }

    /// The cable you need.
    pub fn cable(self) -> &'static str {
        match self {
            Board::Esp32 => "Micro-USB on Espressif's own DevKitC (some copies have USB-C). It must be a data cable: many cables that come with chargers only carry power.",
            Board::Esp32S3 | Board::Esp32C3 => "Micro-USB on Espressif's own boards; many other makers' boards use USB-C. It must be a data cable: many cables that come with chargers only carry power.",
            Board::Esp32C6 | Board::Esp32C5 => "USB-C data cable. Many cables that come with chargers only carry power.",
            Board::Pico | Board::Pico2 => "Micro-USB data cable.",
            Board::Uno => "USB-B cable (the square-ended printer type; one comes in the Elegoo kit).",
            Board::FlipperZero => "USB-C data cable (the one that came with it).",
        }
    }

    /// Steps to plug it in. Skipped if it's found already plugged in.
    pub fn plug_steps(self) -> &'static [Step] {
        match self {
            Board::Esp32 => &[
                Step { text: "Plug the cable into the USB port at the short end of the board, between the EN and BOOT buttons.", highlight: Highlight::Port },
                Step { text: "Plug the other end into this computer, directly rather than through a hub if you can.", highlight: Highlight::Port },
                Step { text: "A red power light on the board should come on.", highlight: Highlight::None },
            ],
            Board::Esp32S3 => &[
                Step { text: "The ESP32-S3 DevKitC has two USB ports side by side at the short end. Use the one marked UART (or COM): it's the one next to the BOOT button. The one marked USB (next to RESET) works too, but UART is the most reliable for flashing.", highlight: Highlight::Port },
                Step { text: "Plug the other end into this computer, directly rather than through a hub if you can.", highlight: Highlight::Port },
                Step { text: "A power light should come on (on some boards a coloured LED).", highlight: Highlight::None },
            ],
            Board::Esp32C3 => &[
                Step { text: "Plug the cable into the USB port at the short end of the board, between the BOOT and RESET buttons.", highlight: Highlight::Port },
                Step { text: "Plug the other end into this computer, directly rather than through a hub if you can.", highlight: Highlight::Port },
            ],
            Board::Esp32C6 | Board::Esp32C5 => &[
                Step { text: "This board has two USB-C ports side by side at the short end. Use the one marked UART: it's the one next to the RESET button. The one marked USB (next to BOOT) works too, but UART is the most reliable for flashing.", highlight: Highlight::Port },
                Step { text: "Plug the other end into this computer, directly rather than through a hub if you can.", highlight: Highlight::Port },
            ],
            Board::Pico | Board::Pico2 => &[
                Step { text: "To install firmware: hold down the white BOOTSEL button on the board...", highlight: Highlight::Bootsel },
                Step { text: "...and while still holding it, plug the Micro-USB cable into the board, then into this computer.", highlight: Highlight::Port },
                Step { text: "Let go of BOOTSEL. The Pico appears as a drive called RPI-RP2 (RP2350 on a Pico 2).", highlight: Highlight::None },
            ],
            Board::Uno => &[
                Step { text: "Plug the square end of the USB-B cable into the silver port at the corner of the board.", highlight: Highlight::Port },
                Step { text: "Plug the other end into this computer. The green ON light comes on.", highlight: Highlight::Port },
                Step { text: "Unplug any wires from pins 0 and 1 (RX/TX) while uploading: they share the USB line.", highlight: Highlight::None },
            ],
            Board::FlipperZero => &[
                Step { text: "Turn the Flipper on (hold BACK for a few seconds if the screen is off).", highlight: Highlight::None },
                Step { text: "Plug the USB-C cable into the port on the Flipper's right-hand end, the end next to the BACK button.", highlight: Highlight::Port },
                Step { text: "Plug the other end into this computer.", highlight: Highlight::Port },
            ],
        }
    }

    /// What happens while flashing, and what to do.
    pub fn flash_steps(self) -> &'static [Step] {
        match self {
            b if b.is_esp() => &[
                Step { text: "Mix Flasher first saves a backup of what's on the board now.", highlight: Highlight::None },
                Step { text: "If it keeps saying \"Connecting...\", hold BOOT, tap RESET (EN/RST), then let go of BOOT. It then carries on by itself.", highlight: Highlight::BootAndReset },
                Step { text: "Don't unplug the board until it says it's finished.", highlight: Highlight::Port },
                Step { text: "When it's done, press RESET once (or unplug and replug) to start the new program.", highlight: Highlight::Reset },
            ],
            Board::Pico | Board::Pico2 => &[
                Step { text: "Mix Flasher copies the firmware file onto the RPI-RP2 drive.", highlight: Highlight::None },
                Step { text: "The Pico restarts by itself when the copy finishes and the drive disappears. That's normal.", highlight: Highlight::None },
            ],
            Board::Uno => &[
                Step { text: "The board's lights flicker while uploading (the L, TX and RX LEDs). That's normal.", highlight: Highlight::None },
                Step { text: "Don't unplug until it says it's finished. The sketch then starts by itself.", highlight: Highlight::Port },
            ],
            _ => &[
                Step { text: "Keep the Flipper plugged in and on until it says it's finished. It restarts by itself.", highlight: Highlight::Port },
            ],
        }
    }
}

/// Where you are with plugging in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Nothing suitable yet: show the plug-in steps.
    WaitingForPlug,
    /// Still nothing after a while: likely a cable or port problem.
    NothingYet { tips: &'static [&'static str] },
    /// The right board, ready. Plug-in steps can be skipped.
    Ready { name: String, port: Option<String> },
    /// A USB-serial chip used by several boards: right kind of thing; the chip is checked when
    /// flashing starts.
    ReadyToCheck { name: String, port: Option<String>, note: &'static str },
    /// The right board in the wrong mode.
    WrongMode { name: String, fix: &'static [Step] },
    /// Something else is plugged in.
    WrongDevice { found: Vec<String>, note: String },
    /// It's there, but this user isn't allowed to open it yet.
    NoPermission { name: String },
    /// More than one possible board: unplug the others or pick one.
    Several { names: Vec<String> },
}

/// Seconds to wait before suggesting cable problems.
pub const PATIENCE_SECS: f64 = 10.0;

pub const NOTHING_TIPS: &[&str] = &[
    "Try another cable. A charge-only cable powers the board (its light comes on) but the computer can't see it. This is the most common problem.",
    "Plug straight into the computer, not a hub or a keyboard's USB port.",
    "Try another USB port on the computer.",
    "If the board's power light doesn't come on at all, the cable or the board may be faulty.",
];

pub const PERMISSION_FIX: &[&str] = &[
    "Mix Flasher can see the board but isn't allowed to open it yet.",
    "Install the Mix Flasher device rules (Setup tab \u{2192} Install what's missing), then unplug the board and plug it back in.",
    "Or add yourself to the serial-port group (dialout on Debian/Ubuntu, uucp on Arch) and log out and back in.",
];

const PICO_BOOTSEL_FIX: &[Step] = &[
    Step { text: "Unplug the Pico.", highlight: Highlight::Port },
    Step { text: "Hold down the white BOOTSEL button...", highlight: Highlight::Bootsel },
    Step { text: "...and plug it back in while holding it. Then let go.", highlight: Highlight::Port },
];

const FLIPPER_DFU_FIX: &[Step] = &[
    Step { text: "The Flipper is in recovery mode (blank screen). That's fine for repairing firmware: carry on.", highlight: Highlight::None },
    Step { text: "To leave recovery mode instead: hold LEFT and BACK together for about 5 seconds until it restarts.", highlight: Highlight::None },
];

/// What kind of match a plugged-in device is for the chosen board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Yes,
    /// A shared USB-serial chip: probably, confirmed when flashing starts.
    Probably,
    WrongMode(&'static [Step]),
    No,
}

/// USB-serial chips found on ESP32 and Arduino clone boards.
fn usb_serial_chip(d: &Device) -> bool {
    matches!(
        (d.vendor, d.product),
        (0x1a86, 0x7523 | 0x55d4 | 0x5523 | 0x55d3) | (0x10c4, 0xea60) | (0x0403, 0x6001 | 0x6015)
    )
}

fn fit(board: Board, d: &Device, want_firmware: bool) -> Fit {
    if d.known.role == Role::BiosProgrammer || d.known.role == Role::PiUsbBoot {
        return Fit::No;
    }
    match board {
        b if b.is_esp() => {
            if d.vendor == 0x303a {
                // Built-in USB: the original ESP32 has none, so this is some other ESP32.
                if b == Board::Esp32 { Fit::No } else { Fit::Probably }
            } else if usb_serial_chip(d) {
                Fit::Probably
            } else {
                Fit::No
            }
        }
        Board::Pico | Board::Pico2 => {
            let bootsel = if board == Board::Pico { 0x0003 } else { 0x000f };
            match (d.vendor, d.product) {
                (0x2e8a, p) if p == bootsel => Fit::Yes,
                (0x2e8a, 0x0003 | 0x000f) => Fit::No, // the other Pico generation
                (0x2e8a, 0x000c) => Fit::No,          // a debug probe
                (0x2e8a, _) if want_firmware => Fit::WrongMode(PICO_BOOTSEL_FIX),
                (0x2e8a, _) => Fit::Yes, // running MicroPython: fine for sending code
                _ => Fit::No,
            }
        }
        Board::Uno => match (d.vendor, d.product) {
            (0x2341 | 0x2a03, 0x0043 | 0x0001) => Fit::Yes,
            _ if usb_serial_chip(d) => Fit::Probably,
            _ => Fit::No,
        },
        Board::FlipperZero => match (d.vendor, d.product) {
            (0x0483, 0x5740) if d.known.name.contains("Flipper") => Fit::Yes,
            (0x0483, 0xdf11) => Fit::WrongMode(FLIPPER_DFU_FIX),
            _ => Fit::No,
        },
        _ => Fit::No,
    }
}

/// Where things stand for `board`, given what's plugged in now and how long you've waited.
/// `want_firmware`: installing firmware (a Pico must be in BOOTSEL), rather than sending code.
pub fn assess(board: Board, plugged: &[Device], waited_secs: f64, want_firmware: bool) -> Status {
    let mut good = Vec::new();
    let mut probable = Vec::new();
    let mut wrong_mode = Vec::new();
    let mut others = Vec::new();
    for d in plugged {
        match fit(board, d, want_firmware) {
            Fit::Yes => good.push(d),
            Fit::Probably => probable.push(d),
            Fit::WrongMode(fix) => wrong_mode.push((d, fix)),
            Fit::No => others.push(d),
        }
    }
    let candidates: Vec<&Device> = good.iter().chain(probable.iter()).copied().collect();
    if candidates.len() > 1 {
        return Status::Several { names: candidates.iter().map(|d| describe(d)).collect() };
    }
    if let Some(d) = candidates.first() {
        if !d.accessible {
            return Status::NoPermission { name: describe(d) };
        }
        let port = d.ttys.first().cloned();
        return if good.is_empty() {
            let note = match board {
                Board::Uno => "This USB chip is used by Arduino clones and by ESP32 boards. Mix Flasher checks it's an Uno before uploading.",
                _ => "This USB chip is used by many boards. Mix Flasher checks which chip it is before writing anything, and stops if it isn't the one you chose.",
            };
            Status::ReadyToCheck { name: describe(d), port, note }
        } else {
            Status::Ready { name: describe(d), port }
        };
    }
    if let Some((d, fix)) = wrong_mode.first() {
        return Status::WrongMode { name: describe(d), fix };
    }
    let boards: Vec<&&Device> = others.iter().filter(|d| d.known.role != Role::DebugTool).collect();
    if !boards.is_empty() {
        let found: Vec<String> = boards.iter().map(|d| describe(d)).collect();
        let note = if board == Board::Esp32 && boards.iter().any(|d| d.vendor == 0x303a) {
            "That's an ESP32 with built-in USB (an S2, S3, C3, C6 or C5), not the original ESP32. Choose the right one above.".to_string()
        } else if boards.iter().any(|d| d.known.role == Role::BiosProgrammer) {
            "That's the CH341A BIOS programmer, not a board.".to_string()
        } else {
            format!("That isn't a {}. Plug in the board you chose, or choose the one that's plugged in.", board.name())
        };
        return Status::WrongDevice { found, note };
    }
    if waited_secs >= PATIENCE_SECS {
        Status::NothingYet { tips: NOTHING_TIPS }
    } else {
        Status::WaitingForPlug
    }
}

fn describe(d: &Device) -> String {
    match d.ttys.first() {
        Some(t) => format!("{} on {t}", d.known.name),
        None => d.known.name.to_string(),
    }
}

/// Advice for one line of output from a flashing tool (esptool, avrdude, picotool, dfu-util).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub text: String,
    pub highlight: Highlight,
    /// The flash must stop (for example, the wrong chip).
    pub stop: bool,
}

/// Reads a line of tool output and says what to do, if anything.
pub fn hint_for_output(board: Board, line: &str) -> Option<Hint> {
    let l = line.to_lowercase();
    let h = |text: &str, highlight, stop| Some(Hint { text: text.to_string(), highlight, stop });

    // The chip esptool found, against the one chosen.
    if let Some(found) = chip_in_line(line) {
        if let Some(want) = board.esptool_chip() {
            if !found.eq_ignore_ascii_case(want) {
                return Some(Hint {
                    text: format!("This board is an {found}, not an {want}. Nothing was written. Choose {found} above and start again."),
                    highlight: Highlight::None,
                    stop: true,
                });
            }
        }
    }
    if l.contains("failed to connect") || l.contains("no serial data received") || l.contains("timed out waiting for packet header") || l.contains("wrong boot mode") {
        return h("The board didn't answer. Hold BOOT, tap RESET (EN/RST), then let go of BOOT. Mix Flasher will try again.", Highlight::BootAndReset, false);
    }
    if l.contains("permission denied") || l.contains("could not open port") || l.contains("ser_open(): can't open device") || l.contains("access denied") {
        return h(&PERMISSION_FIX.join(" "), Highlight::None, true);
    }
    if l.contains("device not configured") || l.contains("device disconnected") || l.contains("no such file or directory") && l.contains("/dev/tty") {
        return h("The board disappeared. Check the cable is pushed in firmly, then plug it back in.", Highlight::Port, true);
    }
    if l.contains("not in sync") || l.contains("programmer is not responding") || l.contains("stk500_getsync") || l.contains("stk500_recv") {
        return h("The Uno didn't answer. Unplug anything on pins 0 and 1, check you chose the right board, press the RESET button, and try again.", Highlight::Reset, false);
    }
    if l.contains("no accessible rp-series devices in bootsel mode") || l.contains("no accessible rp2040 devices in bootsel mode") {
        return h("The Pico isn't in BOOTSEL mode. Unplug it, hold BOOTSEL, plug it back in, then let go.", Highlight::Bootsel, false);
    }
    if l.contains("hard resetting via rts pin") {
        return h("Done. If the new program doesn't start by itself, press RESET once.", Highlight::Reset, false);
    }
    None
}

/// The chip name in an esptool line such as "Chip is ESP32-S3 (QFN56) (revision v0.2)" or
/// "Detecting chip type... ESP32-C3".
fn chip_in_line(line: &str) -> Option<String> {
    let rest = ["Chip is ", "Detecting chip type...", "Chip type:"]
        .iter()
        .find_map(|key| line.find(key).map(|i| &line[i + key.len()..]))?;
    let word: String = rest.trim().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    word.to_uppercase().starts_with("ESP32").then_some(word.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::identify;

    fn dev(vendor: u16, product: u16, name: Option<&str>, accessible: bool) -> Device {
        Device {
            known: identify(vendor, product, name).expect("known"),
            vendor,
            product,
            serial: None,
            port: "1-2".into(),
            ttys: vec!["/dev/ttyACM0".into()],
            accessible,
        }
    }

    #[test]
    fn already_plugged_in_skips_the_plug_steps() {
        assert!(matches!(assess(Board::Pico, &[dev(0x2e8a, 0x0003, None, true)], 0.0, true), Status::Ready { .. }));
        assert!(matches!(assess(Board::Uno, &[dev(0x2341, 0x0043, None, true)], 0.0, true), Status::Ready { .. }));
        assert!(matches!(assess(Board::FlipperZero, &[dev(0x0483, 0x5740, Some("Flipper Zero"), true)], 0.0, true), Status::Ready { .. }));
        // ESP32s sit behind shared USB chips: ready, with a chip check when flashing starts.
        assert!(matches!(assess(Board::Esp32S3, &[dev(0x1a86, 0x55d3, None, true)], 0.0, true), Status::ReadyToCheck { .. }));
        assert!(matches!(assess(Board::Esp32S3, &[dev(0x303a, 0x1001, None, true)], 0.0, true), Status::ReadyToCheck { .. }));
        assert!(matches!(assess(Board::Uno, &[dev(0x1a86, 0x7523, None, true)], 0.0, true), Status::ReadyToCheck { .. }), "Elegoo/clone Uno with CH340");
    }

    #[test]
    fn nothing_plugged_in_waits_then_suggests_the_cable() {
        assert_eq!(assess(Board::Esp32, &[], 2.0, true), Status::WaitingForPlug);
        match assess(Board::Esp32, &[], 12.0, true) {
            Status::NothingYet { tips } => assert!(tips[0].contains("charge-only")),
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn the_wrong_board_or_mode_is_explained() {
        // A running Pico when installing firmware: needs BOOTSEL.
        match assess(Board::Pico, &[dev(0x2e8a, 0x0005, None, true)], 0.0, true) {
            Status::WrongMode { fix, .. } => assert!(fix.iter().any(|s| s.highlight == Highlight::Bootsel)),
            s => panic!("{s:?}"),
        }
        // ...but fine for sending MicroPython code.
        assert!(matches!(assess(Board::Pico, &[dev(0x2e8a, 0x0005, None, true)], 0.0, false), Status::Ready { .. }));
        // A Pico 2 in BOOTSEL when a Pico was chosen.
        assert!(matches!(assess(Board::Pico, &[dev(0x2e8a, 0x000f, None, true)], 0.0, true), Status::WrongDevice { .. }));
        // An S3 (built-in USB) when the original ESP32 was chosen.
        match assess(Board::Esp32, &[dev(0x303a, 0x1001, None, true)], 0.0, true) {
            Status::WrongDevice { note, .. } => assert!(note.contains("not the original")),
            s => panic!("{s:?}"),
        }
        // The BIOS programmer is never taken for a board.
        match assess(Board::Esp32S3, &[dev(0x1a86, 0x5512, None, true)], 0.0, true) {
            Status::WrongDevice { note, .. } => assert!(note.contains("BIOS programmer")),
            s => panic!("{s:?}"),
        }
        // A Flipper in recovery mode.
        assert!(matches!(assess(Board::FlipperZero, &[dev(0x0483, 0xdf11, None, true)], 0.0, true), Status::WrongMode { .. }));
    }

    #[test]
    fn permission_and_several_boards() {
        assert!(matches!(assess(Board::Uno, &[dev(0x2341, 0x0043, None, false)], 0.0, true), Status::NoPermission { .. }));
        let two = [dev(0x10c4, 0xea60, None, true), dev(0x1a86, 0x7523, None, true)];
        assert!(matches!(assess(Board::Esp32, &two, 0.0, true), Status::Several { names } if names.len() == 2));
        // A debug probe plugged in alongside doesn't confuse things.
        let with_probe = [dev(0x0483, 0x3748, None, true), dev(0x2e8a, 0x0003, None, true)];
        assert!(matches!(assess(Board::Pico, &with_probe, 0.0, true), Status::Ready { .. }));
    }

    #[test]
    fn tool_output_becomes_steps() {
        let wrong = hint_for_output(Board::Esp32S3, "Chip is ESP32-C3 (QFN32) (revision v0.4)").unwrap();
        assert!(wrong.stop && wrong.text.contains("ESP32-C3") && wrong.text.contains("Nothing was written"));
        assert!(hint_for_output(Board::Esp32S3, "Chip is ESP32-S3 (QFN56) (revision v0.2)").is_none(), "the right chip is fine");
        assert!(hint_for_output(Board::Esp32C6, "Detecting chip type... ESP32-C6").is_none());
        let sync = hint_for_output(Board::Esp32, "A fatal error occurred: Failed to connect to ESP32: No serial data received.").unwrap();
        assert_eq!(sync.highlight, Highlight::BootAndReset);
        assert!(hint_for_output(Board::Uno, "avrdude: stk500_recv(): programmer is not responding").unwrap().text.contains("pins 0 and 1"));
        assert!(hint_for_output(Board::Uno, "avrdude: ser_open(): can't open device \"/dev/ttyACM0\": Permission denied").unwrap().stop);
        assert_eq!(hint_for_output(Board::Pico, "No accessible RP-series devices in BOOTSEL mode were found.").unwrap().highlight, Highlight::Bootsel);
        assert!(hint_for_output(Board::Esp32, "Writing at 0x00010000... (12 %)").is_none());
    }

    #[test]
    fn every_board_has_steps_and_a_cable() {
        for b in Board::ALL {
            assert!(!b.plug_steps().is_empty() && !b.flash_steps().is_empty() && !b.cable().is_empty(), "{b:?}");
        }
    }
}
