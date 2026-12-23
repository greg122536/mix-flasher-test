//! Which flashprog/flashrom programmer the app may ever pass on.
//!
//! Only external programmers on a cable are allowed: the CH341A clip and, later, a Pico running
//! serprog. Everything that reaches the running computer's own chips is refused outright, with no
//! expert-mode override: `internal` (this computer's BIOS chip), `linux_mtd`, `linux_spi`, the
//! on-board graphics and network-card programmers, and anything unknown.

/// Builds the `-p` argument for flashprog. `serial` is a Pico's serial port (`/dev/ttyACM0`) for serprog.
pub fn programmer_arg(kind: &str, serial: Option<&str>) -> Result<String, String> {
    match kind {
        "ch341a_spi" if serial.is_none() => Ok("ch341a_spi".into()),
        "serprog" => match serial {
            Some(p) if is_serial_port(p) => Ok(format!("serprog:dev={p}")),
            _ => Err("serprog needs the Pico's serial port, such as /dev/ttyACM0.".into()),
        },
        "internal" | "linux_mtd" | "linux_spi" => Err(format!(
            "\u{201c}{kind}\u{201d} would write to this computer\u{2019}s own chips. Mix Flasher only flashes chips on the clip."
        )),
        _ => Err(format!("\u{201c}{kind}\u{201d} isn\u{2019}t a programmer Mix Flasher uses.")),
    }
}

fn is_serial_port(p: &str) -> bool {
    ["/dev/ttyACM", "/dev/ttyUSB"].iter().any(|pre| p.strip_prefix(pre).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_external_programmers_are_allowed() {
        assert_eq!(programmer_arg("ch341a_spi", None).unwrap(), "ch341a_spi");
        assert_eq!(programmer_arg("serprog", Some("/dev/ttyACM0")).unwrap(), "serprog:dev=/dev/ttyACM0");
        for bad in ["internal", "linux_mtd", "linux_spi", "atavia", "nicintel_spi", "gfxnvidia", "ogp_spi", "dummy", "", "ch341a_spi,internal"] {
            assert!(programmer_arg(bad, None).is_err(), "{bad} must be refused");
        }
        // Options can't be smuggled in through the port name.
        for port in ["/dev/ttyACM0,spispeed=1", "/dev/sda", "/dev/ttyACM", "../ttyACM0"] {
            assert!(programmer_arg("serprog", Some(port)).is_err(), "{port}");
        }
        assert!(programmer_arg("ch341a_spi", Some("/dev/ttyACM0")).is_err());
    }
}
