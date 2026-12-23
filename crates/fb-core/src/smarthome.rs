//! "Reverse engineer": smart-home and other devices that aren't a dev board.
//!
//! Most smart bulbs, plugs and switches are a small Wi-Fi or Zigbee module soldered onto a board. The
//! module's printed name says which chip is inside, the chip says which tool reads and writes it, and
//! for many of them an open firmware already exists. The steps the app follows are always:
//! unplug from the mains, identify, back up the whole flash (three matching reads), look inside,
//! then write, with the backup ready to restore.
//!
//! Your own devices only. Nothing here attacks a device over the air.

/// How the chip is read and written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// The chip's own serial bootloader, over a 3.3 V USB-serial adapter.
    Uart,
    /// A debug probe on the SWD pins (ST-Link, Debug Probe, J-Link).
    Swd,
    /// Over the air from the stock firmware (no soldering), only for listed firmware versions.
    Ota,
    /// The separate SPI flash chip, with the CH341A clip.
    SpiClip,
}

#[derive(Debug, Clone, Copy)]
pub struct Chip {
    pub id: &'static str,
    pub name: &'static str,
    /// Module or chip markings printed on the part (upper case). A match is only a suggestion: before
    /// anything is written, the flashing tool's own chip check must name the same chip.
    pub markings: &'static [&'static str],
    pub links: &'static [Link],
    /// Tools Mix Flasher drives for it.
    pub tools: &'static [&'static str],
    /// Open firmwares known to run on it.
    pub firmwares: &'static [&'static str],
    /// How to put it in flashing mode.
    pub flash_mode: &'static str,
    /// Anything that can lose data for good. Shown before every read or write.
    pub warning: Option<&'static str>,
}

pub static CHIPS: &[Chip] = &[
    Chip {
        id: "esp8266",
        name: "Espressif ESP8266 / ESP8285",
        markings: &["ESP8266", "ESP8285", "ESP-01", "ESP-12", "ESP-07", "TYWE3S", "TYWE2S", "TYWE1S", "PSF-A85", "PSF-B85"],
        links: &[Link::Uart],
        tools: &["esptool"],
        firmwares: &["Tasmota", "ESPHome"],
        flash_mode: "Hold GPIO0 to GND while powering up, then let go.",
        warning: None,
    },
    Chip {
        id: "esp32",
        name: "Espressif ESP32 family",
        markings: &["ESP32", "ESP32-C3", "ESP32-S3", "ESP32-C6", "ESP-WROOM", "ESP32-WROVER", "ESP-C3"],
        links: &[Link::Uart],
        tools: &["esptool"],
        firmwares: &["Tasmota", "ESPHome", "WLED"],
        flash_mode: "Hold GPIO0 (GPIO9 on C3/C6) to GND while powering up.",
        warning: Some("If the maker turned on flash encryption, the backup is encrypted and only works on this exact chip. Never burn eFuses."),
    },
    Chip {
        id: "bk7231t",
        name: "Beken BK7231T",
        markings: &["BK7231T", "WB2S", "WB3S", "WB2L", "WB3L", "WB1S"],
        links: &[Link::Uart, Link::Ota],
        tools: &["ltchiptool", "tuya-cloudcutter"],
        firmwares: &["OpenBeken", "ESPHome (LibreTiny)"],
        flash_mode: "Connect TX1/RX1, then briefly short CEN to GND when ltchiptool asks.",
        warning: None,
    },
    Chip {
        id: "bk7231n",
        name: "Beken BK7231N",
        markings: &["BK7231N", "CB2S", "CB3S", "CBU", "CB2L", "CB3L", "CB1S"],
        links: &[Link::Uart, Link::Ota],
        tools: &["ltchiptool", "tuya-cloudcutter"],
        firmwares: &["OpenBeken", "ESPHome (LibreTiny)"],
        flash_mode: "Connect TX1/RX1, then briefly short CEN to GND when ltchiptool asks.",
        warning: None,
    },
    Chip {
        id: "rtl8710bn",
        name: "Realtek RTL8710BN",
        markings: &["RTL8710BN", "RTL8710BX", "WR2", "WR3", "WR2L", "WR3L"],
        links: &[Link::Uart],
        tools: &["ltchiptool"],
        firmwares: &["OpenBeken", "ESPHome (LibreTiny)"],
        flash_mode: "Hold TX2 (log TX) low while powering up.",
        warning: None,
    },
    Chip {
        id: "rtl8720cf",
        name: "Realtek RTL8720CF",
        markings: &["RTL8720CF", "WBR3", "WBR2"],
        links: &[Link::Uart],
        tools: &["ltchiptool"],
        firmwares: &["OpenBeken", "ESPHome (LibreTiny)"],
        flash_mode: "Hold TX2 (log TX) low while powering up.",
        warning: None,
    },
    Chip {
        id: "bl602",
        name: "Bouffalo Lab BL602",
        markings: &["BL602", "BL604", "DT-BL10"],
        links: &[Link::Uart],
        tools: &["ltchiptool"],
        firmwares: &["OpenBeken"],
        flash_mode: "Hold BOOT (IO8) high while powering up.",
        warning: None,
    },
    Chip {
        id: "w800",
        name: "WinnerMicro W600 / W800",
        markings: &["W600", "W800", "W801"],
        links: &[Link::Uart],
        tools: &["wm_tool"],
        firmwares: &["OpenBeken"],
        flash_mode: "Reset while the flasher is waiting (it sends escape characters).",
        warning: None,
    },
    Chip {
        id: "ln882h",
        name: "Lightning LN882H",
        markings: &["LN882H", "LN882HKI"],
        links: &[Link::Uart],
        tools: &["ln882h-flasher"],
        firmwares: &["OpenBeken"],
        flash_mode: "Hold BOOT (A9) low while powering up.",
        warning: None,
    },
    Chip {
        id: "tlsr825x",
        name: "Telink TLSR825x (Bluetooth / Zigbee sensors)",
        markings: &["TLSR8258", "TLSR8253", "TLSR8251", "TB-04", "TB-03F", "ZTU", "ZT3L"],
        links: &[Link::Uart, Link::Ota],
        tools: &["TlsrComProg"],
        firmwares: &["pvvx custom firmware (sensors)", "ATC_MiThermometer"],
        flash_mode: "USB-serial TX to SWS through a resistor (the guide shows how), then reset.",
        warning: None,
    },
    Chip {
        id: "efr32",
        name: "Silicon Labs EFR32 (Zigbee / Thread)",
        markings: &["EFR32MG21", "EFR32MG24", "EFR32MG1", "EFR32BG", "MGM210", "ZS3L"],
        links: &[Link::Swd],
        tools: &["openocd", "probe-rs"],
        firmwares: &["Your own (Simplicity SDK)", "Zigbee router/coordinator images"],
        flash_mode: "Connect SWDIO, SWCLK, GND and 3.3 V to a debug probe.",
        warning: Some("If debug access is locked, unlocking erases the whole chip, so the original firmware can't be backed up first."),
    },
    Chip {
        id: "nrf52",
        name: "Nordic nRF52",
        markings: &["NRF52832", "NRF52840", "NRF52833", "NRF52810"],
        links: &[Link::Swd],
        tools: &["openocd", "probe-rs"],
        firmwares: &["Your own (Zephyr, Arduino)", "OpenThread", "ZMK"],
        flash_mode: "Connect SWDIO, SWCLK, GND and 3.3 V to a debug probe.",
        warning: Some("If APPROTECT is on, \u{201c}recover\u{201d} erases the whole chip, so the original firmware can't be backed up first."),
    },
    Chip {
        id: "stm32",
        name: "ST STM32",
        markings: &["STM32F0", "STM32F1", "STM32F4", "STM32G0", "STM32L0", "STM32L4", "STM32WB", "GD32", "CKS32", "APM32"],
        links: &[Link::Swd],
        tools: &["openocd", "probe-rs", "stm32flash"],
        firmwares: &["Your own (STM32Cube, Arduino, Rust)"],
        flash_mode: "Connect SWDIO, SWCLK, GND and 3.3 V; or BOOT0 high for the serial bootloader.",
        warning: Some("Readout protection level 1: removing it erases the chip. Level 2 is permanent: Mix Flasher never sets it."),
    },
    Chip {
        id: "cc2652",
        name: "TI CC2530 / CC2652 (Zigbee)",
        markings: &["CC2530", "CC2531", "CC2652", "CC2652P", "CC1352"],
        links: &[Link::Uart, Link::Swd],
        tools: &["cc2538-bsl", "cc-tool"],
        firmwares: &["Z-Stack coordinator/router (Koenkk)"],
        flash_mode: "CC2652: hold the BSL pin low on reset. CC2530: needs a CC Debugger.",
        warning: None,
    },
    Chip {
        id: "spi-flash",
        name: "Separate SPI flash chip (8 pins, 25xx)",
        markings: &["25Q", "W25Q", "25L", "MX25", "GD25", "XM25", "EN25", "ZB25", "BY25", "P25Q", "XT25"],
        links: &[Link::SpiClip],
        tools: &["flashprog"],
        firmwares: &[],
        flash_mode: "Device unplugged from the mains and with no batteries; clip on with the CH341A as for a BIOS chip.",
        warning: Some("The clip also powers the device's main chip, which can fight the programmer. If reads don't match, the guide shows how to hold that chip in reset."),
    },
];

/// Chips whose markings appear in what the user typed (a module name, chip text or FCC listing).
/// Longest marking first, so "ESP32-C3" beats "ESP32" and "CB3S" isn't mistaken for something shorter.
pub fn identify(text: &str) -> Vec<&'static Chip> {
    let t = text.to_uppercase();
    let words: Vec<&str> = t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|w| !w.is_empty()).collect();
    let mut hits: Vec<(usize, &'static Chip)> = Vec::new();
    for c in CHIPS {
        let best = c
            .markings
            .iter()
            .filter(|m| {
                // Markings ending in a letter or digit must match a whole word, or the start of one
                // (chip names carry suffixes such as "W25Q64JVSIQ").
                words.iter().any(|w| w == *m || (m.len() >= 3 && w.starts_with(*m) && is_prefix_family(m)))
            })
            .map(|m| m.len())
            .max();
        if let Some(len) = best {
            hits.push((len, c));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.id.cmp(b.1.id)));
    hits.into_iter().map(|(_, c)| c).collect()
}

/// Markings that name a family whose real part numbers carry a suffix.
fn is_prefix_family(m: &str) -> bool {
    ["ESP32", "ESP-", "STM32", "GD32", "NRF52", "EFR32", "TLSR", "25Q", "W25Q", "25L", "MX25", "GD25", "XM25", "EN25", "ZB25", "BY25", "P25Q", "XT25", "CC2", "LN882", "RTL87", "BK7231", "W80", "W60", "BL60"]
        .iter()
        .any(|f| m.starts_with(f))
}

/// The serial speeds tried when looking for a device's debug output, most common first.
pub const BAUDS: &[u32] = &[115_200, 9_600, 74_880, 57_600, 38_400, 19_200, 230_400, 460_800, 921_600, 1_500_000, 2_000_000];

/// How much a capture looks like readable log text (0.0 to 1.0): printable ASCII, tabs and line ends.
pub fn readable(bytes: &[u8]) -> f32 {
    if bytes.is_empty() {
        return 0.0;
    }
    let good = bytes.iter().filter(|b| matches!(b, b' '..=b'~' | b'\r' | b'\n' | b'\t')).count();
    #[allow(clippy::cast_precision_loss)]
    let r = good as f32 / bytes.len() as f32;
    r
}

/// Picks the serial speed from one capture per speed: the most readable one, if it's clearly text
/// (at least 32 bytes and 90 % readable) and clearly better than the runner-up.
pub fn guess_baud(captures: &[(u32, Vec<u8>)]) -> Option<u32> {
    let mut scored: Vec<(f32, u32)> = captures.iter().filter(|(_, b)| b.len() >= 32).map(|(baud, b)| (readable(b), *baud)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    match scored.as_slice() {
        [] => None,
        [(best, baud)] => (*best >= 0.9).then_some(*baud),
        [(best, baud), (next, _), ..] => (*best >= 0.9 && best - next >= 0.15).then_some(*baud),
    }
}

/// Read before any device that plugs into the wall is opened. Shown as a checklist the user ticks.
pub const MAINS_CHECKLIST: &[&str] = &[
    "Unplugged from the wall (not just switched off) for at least a minute, so the capacitors drain.",
    "Never connect the USB-serial adapter or clip while the device is plugged into the wall: many bulbs and plugs have no isolation, so their \u{201c}ground\u{201d} can be at mains voltage and would reach your computer.",
    "Power the board only from the adapter's 3.3 V pin. Never 5 V on a 3.3 V chip.",
    "Batteries out of battery-powered devices.",
    "Only your own devices.",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn module_names_point_to_the_right_chip() {
        assert_eq!(identify("Tuya CB3S module")[0].id, "bk7231n");
        assert_eq!(identify("WB2S")[0].id, "bk7231t");
        assert_eq!(identify("tywe3s")[0].id, "esp8266");
        assert_eq!(identify("WBR3")[0].id, "rtl8720cf");
        assert_eq!(identify("ESP-12F")[0].id, "esp8266");
        assert_eq!(identify("ESP-01S")[0].id, "esp8266");
        assert_eq!(identify("ESP-WROOM-32")[0].id, "esp32");
        assert_eq!(identify("ESP32-C3-MINI")[0].id, "esp32");
        assert_eq!(identify("STM32F103C8T6")[0].id, "stm32");
        assert_eq!(identify("winbond W25Q64JVSIQ")[0].id, "spi-flash");
        assert_eq!(identify("EFR32MG21A020F768")[0].id, "efr32");
        assert!(identify("a bulb").is_empty());
        assert!(identify("").is_empty());
    }

    #[test]
    fn short_markings_do_not_match_inside_other_words() {
        // "CBU" must not match "CBUS", and "WR3" must not match "WR30" (a different board).
        assert!(identify("CBUS").is_empty());
        assert!(identify("WR30").is_empty());
    }

    #[test]
    fn table_is_consistent() {
        let mut ids = HashSet::new();
        let mut marks = HashSet::new();
        for c in CHIPS {
            assert!(ids.insert(c.id), "duplicate id {}", c.id);
            assert!(!c.links.is_empty() && !c.tools.is_empty(), "{}", c.id);
            for m in c.markings {
                assert_eq!(*m, m.to_uppercase(), "markings are upper case");
                assert!(marks.insert(*m), "{m} listed under two chips");
            }
            // Chips that can be locked must say so before anything is touched.
            if c.links == [Link::Swd] {
                assert!(c.warning.is_some(), "{} needs its lock warning", c.id);
            }
        }
    }

    #[test]
    fn baud_is_found_only_when_the_text_is_clear() {
        let text = b"rst cause:2, boot mode:(3,6)\r\nload 0x4010f000, len 3460\r\nTasmota 13.2\r\n".to_vec();
        let noise: Vec<u8> = (0u8..=255).cycle().step_by(7).take(80).collect();
        let caps = vec![(9_600, noise.clone()), (74_880, text.clone()), (115_200, noise.clone())];
        assert_eq!(guess_baud(&caps), Some(74_880));
        // Two speeds both look readable: don't guess.
        assert_eq!(guess_baud(&[(9_600, text.clone()), (115_200, text.clone())]), None);
        // Too little to judge.
        assert_eq!(guess_baud(&[(115_200, b"ok\r\n".to_vec())]), None);
        assert_eq!(guess_baud(&[]), None);
        assert_eq!(guess_baud(&[(115_200, noise)]), None);
        assert!((readable(&text) - 1.0).abs() < f32::EPSILON);
    }
}
