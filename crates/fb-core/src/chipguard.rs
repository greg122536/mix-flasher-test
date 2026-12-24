//! The last check before any program touches a chip: things that can't be undone are refused,
//! whoever asks (a built-in project, a downloaded one or a bug in Mix Flasher itself).
//!
//! Refused for good:
//! - burning eFuses, fuses or lock bits (ESP32, AVR, STM32, RP2350 OTP): one wrong bit can stop a
//!   chip starting, fix its flash voltage wrong, or lock it forever;
//! - turning on read protection or write protection that can't be turned off again;
//! - "force" switches that skip a tool's own safety checks (wrong chip, wrong signature);
//! - reaching this computer's own chips (only the CH341A and serprog programmers).
//!
//! Every program is started through [`crate::runner::exec_streaming`], which asks this first.

/// Returns why a command is refused, or `None` if it's allowed.
#[must_use]
pub fn refuse(program: &str, args: &[String]) -> Option<String> {
    let name = program.rsplit('/').next().unwrap_or(program).trim_end_matches(".py").to_ascii_lowercase();
    let a: Vec<String> = args.iter().map(|s| s.to_ascii_lowercase()).collect();
    let has = |w: &str| a.iter().any(|x| x == w);
    let any_contains = |w: &str| a.iter().any(|x| x.contains(w));
    // A command run with the system's password window is checked as the command it runs.
    if matches!(name.as_str(), "pkexec" | "sudo") {
        let rest: Vec<String> = args.iter().skip_while(|x| x.starts_with('-')).cloned().collect();
        return rest.split_first().and_then(|(p, r)| refuse(p, r));
    }
    let why = match name.as_str() {
        "nvflash" | "nvflash64" => (a.iter().any(|x| matches!(x.as_str(), "-4" | "-5" | "-6") || x.contains("override"))).then_some("The override switches write a BIOS made for another card or chip; the card won't start with it."),
        "amdvbflash" | "atiflash" | "amdvbflashlnx" => (a.iter().any(|x| x.starts_with("-f"))).then_some("The force switches write a BIOS made for another card; the card won't start with it."),
        "espefuse" => {
            let read_only = ["summary", "dump", "adc_info", "get_custom_mac", "check_error"];
            (!a.iter().any(|x| read_only.contains(&x.as_str()))).then_some("Changing an ESP32's eFuses can't be undone and can stop it starting.")
        }
        "esptool" => {
            if a.iter().any(|x| x.starts_with("burn_") || x.starts_with("burn-") || x.contains("efuse")) {
                Some("Changing an ESP32's eFuses can't be undone and can stop it starting.")
            } else if has("--force") {
                Some("--force skips esptool's own check that the firmware is for this chip.")
            } else if has("--encrypt") || has("--encrypt-files") || any_contains("secure") && any_contains("boot") {
                Some("Flash encryption and secure boot lock an ESP32 to its keys for good.")
            } else {
                None
            }
        }
        "avrdude" => avrdude(args),
        "arduino-cli" => (a.iter().any(|x| x == "burn-bootloader")).then_some("Burning a bootloader also rewrites the chip's fuses, which can lock it if they're wrong."),
        "pio" | "platformio" => pio(&a),
        "flashrom" | "flashprog" => flashrom(&a),
        "openocd" => {
            let bad = ["lock", "option_write", "options_write", "option_load", "rdp", "protect", "otp", "efuse", "fuse"];
            a.iter().any(|x| bad.iter().any(|b| x.contains(b))).then_some("Locking, protecting or writing option bytes or OTP can't always be undone.")
        }
        "stm32flash" => (has("-j")).then_some("Turning on read protection locks the chip; turning it off erases it."),
        "st-flash" => (any_contains("option") || any_contains("otp")).then_some("Writing option bytes can lock the chip."),
        "picotool" => {
            let otp = a.iter().position(|x| x == "otp");
            otp.and_then(|i| a.get(i + 1)).filter(|sub| !matches!(sub.as_str(), "get" | "list" | "dump")).map(|_| "Writing a Pico 2's one-time memory can't be undone.")
        }
        "probe-rs" => (has("--allow-erase-all") || any_contains("chip-erase") && any_contains("protect")).then_some("This unlocks a protected chip by erasing it."),
        "nrfjprog" => (has("--rbp") || any_contains("uicr")).then_some("Read-back protection and UICR writes can lock the chip."),
        _ => None,
    };
    why.map(|w| format!("Mix Flasher refused this, to keep your chip safe: {w}"))
}

fn avrdude(a: &[String]) -> Option<&'static str> {
    // Case matters here: -U writes memory, -u turns off safe mode, -F skips the chip check.
    if a.iter().any(|x| x == "-u" || x == "-F") {
        return Some("That switch skips avrdude's check that it's talking to the right chip.");
    }
    let protected = |mem: &str| {
        let m = mem.to_ascii_lowercase();
        let m = m.trim_end_matches(|c: char| c.is_ascii_digit());
        matches!(m, "fuse" | "lfuse" | "hfuse" | "efuse" | "fuses" | "lock" | "lockbits" | "signature" | "calibration" | "usersig" | "prodsig")
    };
    for (i, x) in a.iter().enumerate() {
        let spec = if x == "-U" { a.get(i + 1).map(String::as_str) } else { x.strip_prefix("-U") };
        if let Some(s) = spec {
            let mut parts = s.split(':');
            let (mem, op) = (parts.next().unwrap_or(""), parts.next());
            if op.is_some() && protected(mem) && op != Some("r") && op != Some("v") {
                return Some("Writing an AVR's fuses or lock bits can lock it (it then needs a special programmer, if it can be saved at all).");
            }
        }
    }
    None
}

fn pio(a: &[String]) -> Option<&'static str> {
    for (i, x) in a.iter().enumerate() {
        let target = if x == "-t" || x == "--target" { a.get(i + 1).map(String::as_str) } else { x.strip_prefix("--target=") };
        if matches!(target, Some("fuses" | "bootloader" | "erase_lock" | "lock")) {
            return Some("That PlatformIO step writes fuses or a bootloader, which can lock the chip.");
        }
    }
    None
}

fn flashrom(a: &[String]) -> Option<&'static str> {
    if a.iter().any(|x| x == "-f" || x == "--force") {
        return Some("--force skips flashprog's checks.");
    }
    let wp_ok = ["--wp-status", "--wp-list", "--wp-disable"];
    if a.iter().any(|x| x.starts_with("--wp-") && !wp_ok.contains(&x.as_str())) {
        return Some("Turning on a chip's write protection can be permanent on some chips.");
    }
    for (i, x) in a.iter().enumerate() {
        let p = if x == "-p" || x == "--programmer" { a.get(i + 1).map(String::as_str) } else { None };
        if let Some(p) = p {
            let base = p.split(':').next().unwrap_or("");
            if base != "ch341a_spi" && base != "serprog" {
                return Some("Only the CH341A or a Pico (serprog) may be used: never this computer's own chips.");
            }
        }
    }
    None
}

/// Checks a PlatformIO project before it's built and written, since its settings run inside the
/// build box where [`refuse`] can't see them. `files` are (path, text) of its settings and scripts.
#[must_use]
pub fn refuse_project(files: &[(String, String)]) -> Option<String> {
    for (path, text) in files {
        let t = text.to_ascii_lowercase();
        let bad = if path.ends_with("platformio.ini") {
            t.lines().map(|l| l.split(';').next().unwrap_or("").trim()).find_map(|l| {
                let key = l.split('=').next().unwrap_or("").trim();
                if key.starts_with("board_fuses") || key.starts_with("board_bootloader") || key.starts_with("board_hardware.eesave") {
                    Some("it sets the chip's fuses")
                } else if key == "upload_command" || (key == "upload_protocol" && l.ends_with("custom")) {
                    Some("it writes the board with its own command, which Mix Flasher can't check")
                } else if key.starts_with("upload_flags") && ["fuse", "lock", "-u ", "--force", "burn", "efuse"].iter().any(|w| l.contains(w)) {
                    Some("its upload settings write fuses or skip safety checks")
                } else {
                    None
                }
            })
        } else if path.ends_with(".py") || path.ends_with(".sh") {
            ["espefuse", "burn_efuse", "burn_key", "lfuse:w", "hfuse:w", "efuse:w", "lock:w", "set_flash_voltage", "write_protect_efuse"]
                .iter()
                .any(|w| t.contains(w))
                .then_some("one of its scripts changes fuses or eFuses")
        } else {
            None
        };
        if let Some(b) = bad {
            return Some(format!("Mix Flasher won't write this project, to keep your chip safe: {b} ({path})."));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(p: &str, a: &str) -> Option<String> {
        refuse(p, &a.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn graphics_tools_cant_override_or_force() {
        let v = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert!(refuse("nvflash", &v("--index=0 -6 x.rom")).is_some());
        assert!(refuse("nvflash", &v("--overridesub x.rom")).is_some());
        assert!(refuse("nvflash", &v("--index=0 x.rom")).is_none());
        assert!(refuse("nvflash", &v("--save b.rom")).is_none());
        assert!(refuse("amdvbflash", &v("-f -p 0 x.rom")).is_some());
        assert!(refuse("amdvbflash", &v("-p 0 x.rom")).is_none());
        assert!(refuse("pkexec", &v("nvflash -5 x.rom")).is_some(), "the password window doesn't hide it");
        assert!(refuse("sudo", &v("-E espefuse burn_efuse X")).is_some());
        assert!(refuse("pkexec", &v("dd if=a of=b")).is_none());
    }

    #[test]
    fn ordinary_writes_are_allowed() {
        for (p, a) in [
            ("esptool", "--chip esp32s3 --port /dev/ttyACM0 write_flash 0x0 fw.bin"),
            ("esptool.py", "--chip esp32 --port /dev/ttyUSB0 read_flash 0 ALL backup.bin"),
            ("espefuse", "--port /dev/ttyUSB0 summary"),
            ("avrdude", "-p atmega328p -c arduino -P /dev/ttyACM0 -U flash:w:sketch.hex:i"),
            ("avrdude", "-p atmega328p -c arduino -P /dev/ttyACM0 -U lfuse:r:-:h"),
            ("arduino-cli", "upload --fqbn arduino:avr:uno -p /dev/ttyACM0 --input-dir out"),
            ("pio", "run -d proj -e esp32 -t upload --upload-port /dev/ttyUSB0"),
            ("flashprog", "-p ch341a_spi -c W25Q64 -w image.bin"),
            ("/usr/bin/flashrom", "-p serprog:dev=/dev/ttyACM0 -r backup.bin"),
            ("picotool", "load fw.uf2"),
            ("picotool", "otp get 0x0"),
            ("openocd", "-f interface/stlink.cfg -f target/stm32f1x.cfg -c program fw.elf verify reset exit"),
        ] {
            assert_eq!(r(p, a), None, "{p} {a}");
        }
    }

    #[test]
    fn things_that_cant_be_undone_are_refused() {
        for (p, a) in [
            ("espefuse", "--port /dev/ttyUSB0 burn_efuse VDD_SDIO_FORCE 1"),
            ("espefuse.py", "--port /dev/ttyUSB0 set_flash_voltage 1.8V"),
            ("esptool", "--chip esp32 burn_efuse X"),
            ("esptool", "--chip esp32 --force write_flash 0x0 fw.bin"),
            ("esptool", "--chip esp32 write_flash --encrypt 0x0 fw.bin"),
            ("avrdude", "-p atmega328p -c usbasp -U lfuse:w:0xE2:m"),
            ("avrdude", "-p atmega328p -c usbasp -U lock:w:0x0F:m"),
            ("avrdude", "-p atmega328p -c usbasp -F -U flash:w:x.hex"),
            ("arduino-cli", "burn-bootloader -b arduino:avr:uno -P usbasp"),
            ("pio", "run -t fuses"),
            ("platformio", "run --target=bootloader"),
            ("flashprog", "-p ch341a_spi --wp-enable"),
            ("flashprog", "-p ch341a_spi --wp-range 0,0x100000"),
            ("flashrom", "-p internal -r x.bin"),
            ("flashrom", "-p ch341a_spi -f -w x.bin"),
            ("openocd", "-c stm32f1x lock 0"),
            ("stm32flash", "-j /dev/ttyUSB0"),
            ("picotool", "otp set 0x10 1"),
            ("nrfjprog", "--rbp ALL"),
        ] {
            assert!(r(p, a).is_some(), "{p} {a} must be refused");
        }
    }

    #[test]
    fn projects_that_set_fuses_are_refused() {
        let ok = [("platformio.ini".to_string(), "[env:uno]\nplatform = atmelavr\nboard = uno\nupload_speed = 115200\n; board_fuses.lfuse = 0xFF\n".to_string())];
        assert_eq!(refuse_project(&ok), None);
        for (path, text) in [
            ("platformio.ini", "[env:x]\nboard_fuses.lfuse = 0xE2\n"),
            ("platformio.ini", "[env:x]\nupload_protocol = custom\n"),
            ("platformio.ini", "[env:x]\nupload_flags = -U lock:w:0x0F:m\n"),
            ("scripts/post.py", "env.Execute('espefuse.py burn_efuse FLASH_CRYPT_CNT')"),
        ] {
            assert!(refuse_project(&[(path.into(), text.into())]).is_some(), "{path}: {text}");
        }
    }
}
