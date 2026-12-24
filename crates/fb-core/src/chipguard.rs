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
    let name = tool_name(program);
    let a: Vec<String> = args.iter().map(|s| s.to_ascii_lowercase()).collect();
    let has = |w: &str| a.iter().any(|x| x == w);
    let any_contains = |w: &str| a.iter().any(|x| x.contains(w));
    // A command run through another one (the password window, `env`, `timeout`, …) is checked as
    // the command it runs. Those take options with values of their own, so every later word is
    // tried as the program rather than guessing where their options end.
    if is_wrapper(&name) {
        return any_command_in(args);
    }
    if is_shell(&name) {
        let script = args.iter().position(|x| x.starts_with('-') && !x.starts_with("--") && x.contains('c')).and_then(|i| args.get(i + 1))?;
        return script.split([';', '|', '&', '\n', '(', ')']).find_map(|part| {
            let words: Vec<String> = part.split_whitespace().map(|w| w.trim_matches(['\'', '"']).to_string()).collect();
            any_command_in(&words)
        });
    }
    let why = match name.as_str() {
        "nvflash" | "nvflash64" => (a.iter().any(|x| matches!(x.as_str(), "-4" | "-5" | "-6") || x.contains("override"))).then_some("The override switches write a BIOS made for another card or chip; the card won't start with it."),
        "amdvbflash" | "atiflash" | "amdvbflashlnx" => (a.iter().any(|x| x.starts_with("-f"))).then_some("The force switches write a BIOS made for another card; the card won't start with it."),
        "espefuse" => {
            let read_only = ["summary", "dump", "adc_info", "get_custom_mac", "check_error"];
            // espefuse takes several commands at once, so one read-only word isn't enough.
            let changes = a.iter().any(|x| ["burn", "set_", "set-", "write_protect", "write-protect", "read_protect", "read-protect"].iter().any(|w| x.starts_with(w)));
            (changes || !a.iter().any(|x| read_only.contains(&x.as_str()))).then_some("Changing an ESP32's eFuses can't be undone and can stop it starting.")
        }
        "esptool" => {
            if a.iter().any(|x| x.starts_with("burn_") || x.starts_with("burn-") || x.contains("efuse")) {
                Some("Changing an ESP32's eFuses can't be undone and can stop it starting.")
            } else if a.iter().any(|x| long_option(x, "--force", 4)) {
                Some("--force skips esptool's own check that the firmware is for this chip.")
            } else if a.iter().any(|x| long_option(x, "--encrypt", 5) || long_option(x, "--encrypt-files", 5)) || any_contains("secure") && any_contains("boot") {
                Some("Flash encryption and secure boot lock an ESP32 to its keys for good.")
            } else {
                None
            }
        }
        "avrdude" => avrdude(args),
        "arduino-cli" => (a.iter().any(|x| x == "burn-bootloader")).then_some("Burning a bootloader also rewrites the chip's fuses, which can lock it if they're wrong."),
        "pio" | "platformio" => pio(&a),
        "flashrom" | "flashprog" => flashrom(args),
        "openocd" => {
            let bad = ["lock", "option_write", "options_write", "option_load", "rdp", "protect", "otp", "efuse", "fuse"];
            a.iter().any(|x| bad.iter().any(|b| x.contains(b))).then_some("Locking, protecting or writing option bytes or OTP can't always be undone.")
        }
        "stm32flash" => args.iter().any(|x| short_flags(x, "abmrwesSgi").any(|(c, _)| c == 'j')).then_some("Turning on read protection locks the chip; turning it off erases it."),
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

fn tool_name(program: &str) -> String {
    program.rsplit('/').next().unwrap_or(program).trim_end_matches(".py").to_ascii_lowercase()
}

fn is_wrapper(name: &str) -> bool {
    matches!(name, "pkexec" | "sudo" | "doas" | "env" | "nice" | "ionice" | "nohup" | "setsid" | "stdbuf" | "timeout")
}

fn is_shell(name: &str) -> bool {
    matches!(name, "sh" | "bash" | "dash" | "zsh")
}

/// Refuses if any word, taken as a program with what follows it, would be refused.
fn any_command_in(words: &[String]) -> Option<String> {
    (0..words.len()).filter(|&i| !is_wrapper(&tool_name(&words[i]))).find_map(|i| refuse(&words[i], &words[i + 1..]))
}

/// True if `x` is `option`, or a shortening of it at least `min` long (tools accept those),
/// with or without `=value`.
fn long_option(x: &str, option: &str, min: usize) -> bool {
    let name = x.split('=').next().unwrap_or("");
    name.len() >= min && option.starts_with(name)
}

/// The flags packed into one `-abc` argument, each with the text after it. Stops after a letter
/// in `takes_value`: the rest of the argument is that letter's value, not more flags.
fn short_flags<'a>(x: &'a str, takes_value: &'a str) -> impl Iterator<Item = (char, &'a str)> {
    let flags = x.strip_prefix('-').filter(|f| !f.starts_with('-')).unwrap_or("");
    let mut done = false;
    flags.char_indices().map_while(move |(i, c)| {
        if done {
            return None;
        }
        done = takes_value.contains(c);
        Some((c, &flags[i + c.len_utf8()..]))
    })
}

fn avrdude(a: &[String]) -> Option<&'static str> {
    // Case matters here: -U writes memory, -u turns off safe mode, -F skips the chip check.
    // avrdude packs flags together (`-qF`) and takes values with no space (`-Ulfuse:w:…`).
    const VALUES: &str = "pbBcCEilPxUTY";
    let protected = |mem: &str| {
        let m = mem.to_ascii_lowercase();
        let m = m.trim_end_matches(|c: char| c.is_ascii_digit());
        matches!(m, "fuse" | "lfuse" | "hfuse" | "efuse" | "fuses" | "lock" | "lockbits" | "signature" | "calibration" | "usersig" | "prodsig")
    };
    for (i, x) in a.iter().enumerate() {
        for (flag, rest) in short_flags(x, VALUES) {
            match flag {
                'u' | 'F' => return Some("That switch skips avrdude's check that it's talking to the right chip."),
                't' | 'T' => return Some("avrdude's typed commands can write fuses and lock bits."),
                'U' => {
                    let spec = if rest.is_empty() { a.get(i + 1).map_or("", String::as_str) } else { rest };
                    let mut parts = spec.split(':');
                    let (mem, op) = (parts.next().unwrap_or(""), parts.next());
                    if op.is_some() && protected(mem) && op != Some("r") && op != Some("v") {
                        return Some("Writing an AVR's fuses or lock bits can lock it (it then needs a special programmer, if it can be saved at all).");
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn pio(a: &[String]) -> Option<&'static str> {
    for (i, x) in a.iter().enumerate() {
        let target = if x == "-t" || x == "--target" { a.get(i + 1).map(String::as_str) } else { x.strip_prefix("--target=").or_else(|| x.strip_prefix("-t")) };
        if matches!(target, Some("fuses" | "bootloader" | "erase_lock" | "lock")) {
            return Some("That PlatformIO step writes fuses or a bootloader, which can lock the chip.");
        }
    }
    None
}

fn flashrom(a: &[String]) -> Option<&'static str> {
    // flashrom accepts shortened long options (`--forc`) and packed short ones (`-pinternal`,
    // `-fw`), so each argument is read the way flashrom would read it.
    const FORCE: &str = "--force skips flashprog's checks.";
    const PROGRAMMER: &str = "Only the CH341A or a Pico (serprog) may be used: never this computer's own chips.";
    let wp_ok = ["--wp-status", "--wp-list", "--wp-disable"];
    let allowed = |p: &str| matches!(p.split(':').next(), Some("ch341a_spi" | "serprog"));
    for (i, x) in a.iter().enumerate() {
        let next = || a.get(i + 1).map_or("", String::as_str);
        if long_option(x, "--force", 4) {
            return Some(FORCE);
        }
        if x.starts_with("--wp") && !wp_ok.contains(&x.as_str()) {
            return Some("Turning on a chip's write protection can be permanent on some chips.");
        }
        if long_option(x, "--programmer", 4) && !allowed(x.split_once('=').map_or_else(next, |(_, v)| v)) {
            return Some(PROGRAMMER);
        }
        for (flag, rest) in short_flags(x, "rwvcpilo") {
            match flag {
                'f' => return Some(FORCE),
                'p' if !allowed(if rest.is_empty() { next() } else { rest }) => return Some(PROGRAMMER),
                _ => {}
            }
        }
    }
    None
}

/// An ini file's settings the way PlatformIO reads them: `=` or `:` between name and value,
/// and indented lines carrying a value on.
fn ini_entries(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.split(';').next().unwrap_or("");
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if raw.starts_with(char::is_whitespace) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(l);
            }
        }
        if let Some((k, v)) = l.split_once(['=', ':']) {
            // An indented `name = value` is checked as a setting too, to be on the safe side.
            out.push((k.trim().to_string(), v.trim().to_string()));
        } else if !raw.starts_with(char::is_whitespace) {
            out.push((l.to_string(), String::new()));
        }
    }
    out
}

fn bad_setting(key: &str, value: &str) -> Option<&'static str> {
    if key.starts_with("board_fuses") || key.starts_with("board_bootloader") || key.starts_with("board_hardware.eesave") {
        Some("it sets the chip's fuses")
    } else if key == "upload_command" || (key == "upload_protocol" && value.split_whitespace().any(|v| v == "custom")) {
        Some("it writes the board with its own command, which Mix Flasher can't check")
    } else if key.starts_with("upload_flags") && ["fuse", "lock", "-u ", "--force", "burn", "efuse"].iter().any(|w| value.contains(w)) {
        Some("its upload settings write fuses or skip safety checks")
    } else if key == "extra_configs" && !value.split([' ', ',']).filter(|f| !f.is_empty()).all(checked_config) {
        Some("it takes settings from a file Mix Flasher doesn't read")
    } else {
        None
    }
}

/// True if an extra settings file is one the project check reads: a plain `.ini` inside it.
fn checked_config(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    path.ends_with(".ini") && !path.starts_with(['/', '~']) && !path.contains('$') && parts.len() <= 6 && parts.iter().all(|p| !p.starts_with('.') && *p != "node_modules")
}

/// Checks a PlatformIO project before it's built and written, since its settings run inside the
/// build box where [`refuse`] can't see them. `files` are (path, text) of its settings and scripts.
#[must_use]
pub fn refuse_project(files: &[(String, String)]) -> Option<String> {
    for (path, text) in files {
        let t = text.to_ascii_lowercase();
        let bad = if path.ends_with(".ini") {
            ini_entries(&t).iter().find_map(|(key, value)| bad_setting(key, value))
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

    #[test]
    fn options_cant_be_respelled_to_slip_past() {
        for (p, a) in [
            ("flashrom", "--programmer=internal -r x.bin"),
            ("flashrom", "-pinternal -r x.bin"),
            ("flashrom", "--prog internal -r x.bin"),
            ("flashrom", "-p ch341a_spi -fw x.bin"),
            ("flashrom", "-p ch341a_spi --forc -w x.bin"),
            ("flashprog", "-p ch341a_spi --wp-en"),
            ("flashprog", "-p ch341a_spi --wp-range=0,0x100000"),
            ("avrdude", "-c usbasp -qF -U flash:w:x.hex"),
            ("avrdude", "-c usbasp -vu -U flash:w:x.hex"),
            ("avrdude", "-c usbasp -qUlfuse:w:0xE2:m"),
            ("avrdude", "-c usbasp -t"),
            ("avrdude", "-c usbasp -T write_lfuse"),
            ("esptool", "--chip esp32 --forc write_flash 0x0 fw.bin"),
            ("esptool", "--chip esp32 write_flash --encr 0x0 fw.bin"),
            ("espefuse", "--port /dev/ttyUSB0 burn_efuse X 1 summary"),
            ("stm32flash", "-vj /dev/ttyUSB0"),
            ("pio", "run -tfuses"),
            ("sudo", "-u root esptool burn_efuse X"),
            ("pkexec", "--user root flashrom -p internal -w x.bin"),
            ("sudo", "env X=1 espefuse burn_efuse X 1"),
            ("env", "FOO=1 flashrom -p internal -w x.bin"),
            ("nice", "-n 5 esptool burn_efuse X"),
            ("timeout", "30 /usr/bin/nvflash -6 x.rom"),
        ] {
            assert!(r(p, a).is_some(), "{p} {a} must be refused");
        }
        let script = ["-c", "true; flashrom -p internal -w x.bin"].map(String::from);
        assert!(refuse("sh", &script).is_some(), "a shell doesn't hide it");
        // The shell scripts Mix Flasher itself runs stay allowed.
        let card = crate::gpu::Card { slot: "0000:01:00.0".into(), vendor: crate::gpu::NVIDIA, device: 1, sub_vendor: 2, sub_device: 3, boots_screen: false };
        let cmd = crate::gpu::backup_command(&card, 0, std::path::Path::new("/home/a/x"), 1000);
        assert_eq!(refuse(&cmd[0], &cmd[1..]), None);
    }

    #[test]
    fn respelling_checks_dont_stop_honest_commands() {
        for (p, a) in [
            ("flashrom", "--programmer=ch341a_spi -r x.bin"),
            ("flashrom", "-pch341a_spi -c MX25L6406E -r fw.bin"),
            ("flashrom", "-p ch341a_spi -i bios -l f.layout -w x.bin"),
            ("avrdude", "-C/etc/avrdude.conf -patmega328p -carduino -P/dev/ttyUSB0 -D -Uflash:w:F.hex:i"),
            ("esptool", "--chip esp32 write_flash --flash_mode dio --flash_size detect 0x0 fw.bin"),
            ("sudo", "nvflash --index=0 x.rom"),
            ("pkexec", "bash -c echo mix-flasher-gpu 0 /home/a/x 1000"),
        ] {
            assert_eq!(r(p, a), None, "{p} {a}");
        }
    }


    #[test]
    fn project_settings_cant_be_written_another_way() {
        for text in [
            "[env:x]\nupload_protocol: custom\n",
            "[env:x]\nupload_command : avrdude -U lock:w:0x0F:m\n",
            "[env:x]\nupload_protocol =\n    custom\n",
            "[env:x]\nupload_flags =\n    -U\n    lock:w:0x0F:m\n",
            "[env:x]\nupload_flags =\n    -v\n; note\n\n    --force\n",
            // Settings kept in a file the check doesn't read.
            "[platformio]\nextra_configs = fuses.cfg\n",
            "[platformio]\nextra_configs =\n  .hidden/more.ini\n",
            "[platformio]\nextra_configs = ../outside.ini\n",
            "[platformio]\nextra_configs = ${sysenv.HOME}/x.ini\n",
        ] {
            assert!(refuse_project(&[("platformio.ini".into(), text.into())]).is_some(), "{text}");
        }
        assert!(refuse_project(&[("more/env.ini".into(), "[env:x]\nboard_fuses.lfuse = 0xE2\n".into())]).is_some());
        let ok = "[platformio]\nextra_configs = boards/*.ini\n[env:x]\nupload_protocol: esptool\nlib_deps =\n    fastled/FastLED\nbuild_flags =\n    -DLOCK=1\n";
        assert_eq!(refuse_project(&[("platformio.ini".into(), ok.into())]), None);
    }

}
