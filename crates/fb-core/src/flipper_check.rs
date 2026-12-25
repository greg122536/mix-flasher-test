//! "Check my Flipper": reads the replies of the Flipper's own command line and says in plain words
//! what's fine and what isn't. Everything here only looks at text; [`crate::flipper`] asks.
//!
//! The reply formats are the ones printed by the official firmware's source (release 1.5.1):
//! `info device`, `info power`, `storage info /ext`, `storage info /int`, `date` and `uptime`.

use crate::catalog::{self, How};
use std::collections::BTreeMap;

/// The newest official release when this was written. Official firmware isn't in the catalogue
/// (its download place couldn't be reached to check a file), so this is only for comparing.
pub const OFFICIAL_SEEN: &str = "1.5.1";

/// The small file written and removed again to see if the SD card takes writes.
pub const TEST_FILE: &str = "/ext/.mixflasher-check";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warning,
    Problem,
}

impl Status {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Status::Ok => "OK",
            Status::Warning => "Warning",
            Status::Problem => "Problem",
        }
    }
}

/// Something a button can do about a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// Put this catalogue firmware on the Projects page's list.
    Firmware { id: &'static str, label: String },
    SetClock,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub status: Status,
    pub title: &'static str,
    pub text: String,
    pub fix: Option<Fix>,
}

/// What the Flipper answered.
#[derive(Debug, Clone, Default)]
pub struct Replies {
    pub device: String,
    pub power: String,
    pub sd: String,
    pub int: String,
    pub date: String,
    pub uptime: String,
    /// None: no card, so nothing was written.
    pub sd_write: Option<Result<(), String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl DateTime {
    /// Days since 1970-01-01.
    fn days(self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }

    fn seconds(self) -> i64 {
        self.days() * 86_400 + i64::from(self.hour) * 3600 + i64::from(self.minute) * 60 + i64::from(self.second)
    }

    /// The command that sets the Flipper's clock. Its weekday is 1 for Monday.
    #[must_use]
    pub fn set_command(self) -> String {
        // 1970-01-01 was a Thursday.
        let weekday = (self.days() + 3).rem_euclid(7) + 1;
        format!("date {:04}-{:02}-{:02} {:02}:{:02}:{:02} {weekday}", self.year, self.month, self.day, self.hour, self.minute, self.second)
    }
}

/// Reads the reply to `date`: `2026-12-25 10:30:00 5`.
#[must_use]
pub fn parse_date(reply: &str) -> Option<DateTime> {
    reply.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        let mut date = words.next()?.split('-').map(|n| n.parse::<u32>().ok());
        let mut time = words.next()?.split(':').map(|n| n.parse::<u32>().ok());
        let (year, month, day) = (date.next()??, date.next()??, date.next()??);
        let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
        let ok = year <= 9999 && (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 60;
        ok.then_some(DateTime { year: i32::try_from(year).ok()?, month, day, hour, minute, second })
    })
}

/// Reads `key : value` lines, as `info device` and `info power` print them.
#[must_use]
pub fn parse_info(reply: &str) -> BTreeMap<String, String> {
    reply
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_'))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Space {
    Found { total_kib: u64, free_kib: u64 },
    /// The Flipper's own words, e.g. "filesystem not ready".
    Error(String),
    Unknown,
}

/// Reads the reply to `storage info /ext` or `/int`.
#[must_use]
pub fn parse_space(reply: &str) -> Space {
    let (mut total, mut free) = (None, None);
    for line in reply.lines().map(str::trim) {
        if let Some(why) = line.strip_prefix("Storage error: ") {
            return Space::Error(why.to_string());
        }
        let number = |suffix: &str| line.strip_suffix(suffix).and_then(|n| n.parse::<u64>().ok());
        total = number("KiB total").or(total);
        free = number("KiB free").or(free);
    }
    match (total, free) {
        (Some(total_kib), Some(free_kib)) => Space::Found { total_kib, free_kib },
        _ => Space::Unknown,
    }
}

fn size(kib: u64) -> String {
    if kib >= 1024 * 1024 {
        format!("{:.1} GB", kib as f64 / (1024.0 * 1024.0))
    } else if kib >= 1024 {
        format!("{} MB", kib / 1024)
    } else {
        format!("{kib} KB")
    }
}

/// The number that orders a version of one firmware: "1.5.1" or "unlshd-098c".
fn version_key(v: &str) -> Option<Vec<u32>> {
    let last = v.rsplit('-').next()?;
    last.split('.').map(|p| p.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok()).collect()
}

/// The pinned catalogue release of an entry: the tag in its download address.
fn pinned(id: &str) -> Option<&'static str> {
    match catalog::find(id)?.how {
        How::FlipperUpdate { url, .. } => url.rsplit('/').nth(1),
        _ => None,
    }
}

fn finding(status: Status, title: &'static str, text: impl Into<String>) -> Finding {
    Finding { status, title, text: text.into(), fix: None }
}

fn firmware(info: &BTreeMap<String, String>) -> Finding {
    const TITLE: &str = "Firmware";
    let get = |k: &str| info.get(k).map(String::as_str).filter(|v| !v.is_empty());
    let Some(version) = get("firmware.version") else {
        return finding(Status::Warning, TITLE, "The Flipper didn't say which firmware it runs. Updating it usually fixes that.");
    };
    let fork = get("firmware.origin.fork").unwrap_or("Official");
    let built = get("firmware.build.date").map(|d| format!(", built {d}")).unwrap_or_default();
    let name = format!("{fork} {version}{built}.");
    let id = match fork {
        "Official" => None,
        "Unleashed" if version.ends_with('c') => Some("flipper-unleashed-clean"),
        "Unleashed" => Some("flipper-unleashed"),
        "Momentum" => Some("flipper-momentum"),
        _ => return finding(Status::Ok, TITLE, format!("{name} Mix Flasher doesn't know this firmware, so it can't say if there's a newer one.")),
    };
    let newest = match id {
        Some(id) => pinned(id),
        None => Some(OFFICIAL_SEEN),
    };
    let (Some(newest), Some(have)) = (newest, version_key(version)) else {
        return finding(Status::Ok, TITLE, format!("{name} This looks like a development build, so it can't be compared with releases."));
    };
    let old = version_key(newest).is_some_and(|n| have < n);
    let mut out = if old {
        let what = if id.is_some() {
            format!("{name} A newer release, {newest}, is in the list: update it.")
        } else {
            format!("{name} Official {newest} is out: update it with qFlipper, or with the official .tgz file below.")
        };
        finding(Status::Warning, TITLE, what)
    } else {
        let as_of = if id.is_some() { "in Mix Flasher's list" } else { "when this app was made" };
        finding(Status::Ok, TITLE, format!("{name} Not older than {newest}, the newest {as_of}."))
    };
    out.fix = id.map(|id| Fix::Firmware { id, label: format!("{} to {}", if old { "Update" } else { "Reinstall: go" }, pinned(id).unwrap_or(newest)) });
    out
}

fn radio(info: &BTreeMap<String, String>) -> Finding {
    const TITLE: &str = "Bluetooth radio";
    const REPAIR: &str = "Reinstall the firmware: the update package carries the radio software too. If that doesn't help, use qFlipper's Repair.";
    let get = |k: &str| info.get(k).map(String::as_str);
    match get("radio.alive") {
        Some("true") => {}
        Some(_) => return finding(Status::Problem, TITLE, format!("The radio chip isn't answering, so Bluetooth won't work. {REPAIR}")),
        None => return finding(Status::Warning, TITLE, "The Flipper didn't say anything about its radio."),
    }
    if get("radio.mode") == Some("FUS") {
        return finding(Status::Problem, TITLE, format!("The radio software is missing (only its installer is there). {REPAIR}"));
    }
    match (get("radio.stack.major"), get("radio.stack.minor"), get("radio.stack.sub")) {
        (Some(a), Some(b), Some(c)) if a != "0" => finding(Status::Ok, TITLE, format!("Radio software version {a}.{b}.{c} is running.")),
        _ => finding(Status::Problem, TITLE, format!("The radio software looks damaged: it reports no version. {REPAIR}")),
    }
}

fn battery(info: &BTreeMap<String, String>, out: &mut Vec<Finding>) {
    let num = |k: &str| info.get(k).and_then(|v| v.parse::<i64>().ok());
    match num("charge.level") {
        Some(n) => {
            let state = info.get("charge.state").map(|s| format!(", {s}")).unwrap_or_default();
            if n < 30 {
                out.push(finding(Status::Warning, "Battery charge", format!("{n}%{state}. Charge it before any firmware update.")));
            } else {
                out.push(finding(Status::Ok, "Battery charge", format!("{n}%{state}.")));
            }
        }
        None => out.push(finding(Status::Warning, "Battery charge", "The Flipper didn't say.")),
    }
    match num("battery.health") {
        Some(n) if n >= 80 => out.push(finding(Status::Ok, "Battery health", format!("{n}% of what a new one holds."))),
        Some(n) if n >= 60 => out.push(finding(Status::Warning, "Battery health", format!("{n}% of what a new one holds. It's wearing out; a new battery will be worth it later."))),
        Some(n) => out.push(finding(Status::Problem, "Battery health", format!("{n}% of what a new one holds. Replace the battery, and stop using it if it's swollen."))),
        None => out.push(finding(Status::Warning, "Battery health", "The Flipper didn't say.")),
    }
    if let Some(t) = num("battery.temp") {
        let (status, note) = match t {
            60.. => (Status::Problem, " Far too hot: unplug it and let it cool. If it happens again, replace the battery."),
            45..=59 => (Status::Warning, " Warm: let it cool before charging or updating."),
            ..=0 => (Status::Warning, " Too cold to charge: warm it up first."),
            _ => (Status::Ok, ""),
        };
        out.push(finding(status, "Battery temperature", format!("{t} \u{b0}C.{note}")));
    }
}

fn card(replies: &Replies, out: &mut Vec<Finding>) {
    const FORMAT: &str = "Back up what's on it, then format it on the Flipper itself: Settings > Storage > Format SD Card (this erases it). Mix Flasher never formats it.";
    match parse_space(&replies.sd) {
        Space::Found { total_kib, free_kib } => {
            let text = format!("{} free of {}.", size(free_kib), size(total_kib));
            if free_kib < 50 * 1024 {
                out.push(finding(Status::Warning, "SD card", format!("{text} Nearly full: delete files before an update.")));
            } else {
                out.push(finding(Status::Ok, "SD card", text));
            }
        }
        Space::Error(why) => out.push(finding(Status::Problem, "SD card", format!("No usable card ({why}). Put a microSD card in. If one is in, take it out and push it back. {FORMAT}"))),
        Space::Unknown => out.push(finding(Status::Warning, "SD card", "The Flipper's answer about the card wasn't understood.")),
    }
    match &replies.sd_write {
        Some(Ok(())) => out.push(finding(Status::Ok, "SD card writing", "A small test file was written, read back and removed.")),
        Some(Err(why)) => out.push(finding(Status::Problem, "SD card writing", format!("The test file couldn't be written correctly: {why} {FORMAT} If it still fails, use another card."))),
        None => {}
    }
}

/// Turns the replies into findings. `now` is this computer's local time.
#[must_use]
pub fn assess(replies: &Replies, now: DateTime) -> Vec<Finding> {
    let info = parse_info(&replies.device);
    if !info.keys().any(|k| k.starts_with("hardware.")) {
        return vec![finding(Status::Problem, "Flipper", "Its answer to \"info device\" wasn't understood. The firmware may be very old or damaged: reinstall it with qFlipper or an update file.")];
    }
    let mut out = vec![firmware(&info), radio(&info)];
    battery(&parse_info(&replies.power), &mut out);
    card(replies, &mut out);
    match parse_space(&replies.int) {
        Space::Found { free_kib, total_kib } if free_kib < 16 => out.push(finding(Status::Warning, "Internal storage", format!("Only {} free of {}: settings may not save.", size(free_kib), size(total_kib)))),
        Space::Found { free_kib, total_kib } => out.push(finding(Status::Ok, "Internal storage", format!("{} free of {}.", size(free_kib), size(total_kib)))),
        Space::Error(why) => out.push(finding(Status::Warning, "Internal storage", format!("Couldn't be read ({why}). Put a good SD card in and restart the Flipper."))),
        Space::Unknown => {}
    }
    match info.get("hardware.region.provisioned").map(String::as_str) {
        Some("--") | Some("") | None => out.push(finding(Status::Warning, "Region", "Not set, so the official firmware limits what the radio may send. Update once with qFlipper or the Flipper phone app, which sets it.")),
        Some(r) => out.push(finding(Status::Ok, "Region", format!("Set to {r}."))),
    }
    let mut clock = match parse_date(&replies.date) {
        Some(d) => {
            let off = (d.seconds() - now.seconds()).abs();
            let shown = format!("It says {:04}-{:02}-{:02} {:02}:{:02}.", d.year, d.month, d.day, d.hour, d.minute);
            if off > 120 {
                finding(Status::Warning, "Clock", format!("{shown} That's not this computer's time."))
            } else {
                finding(Status::Ok, "Clock", shown)
            }
        }
        None => finding(Status::Warning, "Clock", "The Flipper didn't give a time that makes sense."),
    };
    if clock.status != Status::Ok {
        clock.fix = Some(Fix::SetClock);
    }
    out.push(clock);
    if info.get("enclave.valid").map(String::as_str) == Some("false") {
        out.push(finding(Status::Warning, "Secure keys", "The keys stored in the chip didn't check out, so features such as U2F may not work. Mix Flasher can't repair this; ask Flipper's support."));
    }
    if info.get("system.debug").map(String::as_str) == Some("1") {
        out.push(finding(Status::Warning, "Debug mode", "It's switched on. Turn it off under Settings > System unless you're developing."));
    }
    if let Some(up) = replies.uptime.lines().find_map(|l| l.trim().strip_prefix("Uptime: ")) {
        out.push(finding(Status::Ok, "Running for", format!("{up}. (The command line doesn't report why it last restarted.)")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Samples in the exact line formats of the official firmware 1.5.1 source
    // (furi_hal_info.c, furi_hal_power.c, storage_cli.c, cli_main_commands.c). Not captured
    // from a real Flipper.
    const DEVICE: &str = "info device\r\nformat.major                  : 3\r\nhardware.model                : Flipper Zero\r\nhardware.region.builtin       : 0\r\nhardware.region.provisioned   : US\r\nhardware.name                 : Testy\r\nfirmware.commit.hash          : 9e810dc3\r\nfirmware.version              : 1.5.1\r\nfirmware.build.date           : 15-10-2026\r\nfirmware.origin.fork          : Official\r\nfirmware.origin.git           : https://github.com/flipperdevices/flipperzero-firmware\r\nradio.alive                   : true\r\nradio.mode                    : Stack\r\nradio.stack.major             : 1\r\nradio.stack.minor             : 20\r\nradio.stack.sub               : 0\r\nenclave.valid                 : true\r\nsystem.debug                  : 0\r\n\r\n>: ";
    const POWER: &str = "info power\r\ncharge.level                  : 100\r\ncharge.state                  : charged\r\nbattery.voltage               : 4180\r\nbattery.current               : 0\r\nbattery.temp                  : 27\r\nbattery.health                : 97\r\ncapacity.full                 : 2000\r\n\r\n>: ";
    const SD: &str = "storage info /ext\r\nLabel: FLIPPER SD\r\nType: FAT32\r\n31154688KiB total\r\n31000000KiB free\r\n03SD SD32G v8.0\r\nSN:1234 05/21\r\n\r\n>: ";
    const INT: &str = "storage info /int\r\nLabel: Testy\r\nType: Virtual\r\n31154688KiB total\r\n31000000KiB free\r\n\r\n>: ";

    fn now() -> DateTime {
        DateTime { year: 2026, month: 12, day: 25, hour: 10, minute: 30, second: 0 }
    }

    fn healthy() -> Replies {
        Replies { device: DEVICE.into(), power: POWER.into(), sd: SD.into(), int: INT.into(), date: "date\r\n2026-12-25 10:30:20 5\r\n>: ".into(), uptime: "uptime\r\nUptime: 1h2m3s\r\n>: ".into(), sd_write: Some(Ok(())) }
    }

    fn get<'a>(all: &'a [Finding], title: &str) -> &'a Finding {
        all.iter().find(|f| f.title == title).unwrap_or_else(|| panic!("no {title}"))
    }

    #[test]
    fn a_healthy_flipper_is_all_ok() {
        let all = assess(&healthy(), now());
        assert!(all.iter().all(|f| f.status == Status::Ok && f.fix.is_none()), "{all:#?}");
        assert!(get(&all, "Bluetooth radio").text.contains("1.20.0"));
        assert!(get(&all, "SD card").text.contains("29.6 GB free"));
    }

    #[test]
    fn info_lines_and_dates_are_read() {
        let info = parse_info(DEVICE);
        assert_eq!(info["hardware.name"], "Testy");
        assert_eq!(info["firmware.origin.git"], "https://github.com/flipperdevices/flipperzero-firmware");
        assert_eq!(parse_date("date\r\n2026-12-25 10:30:20 5\r\n>: "), Some(DateTime { second: 20, ..now() }));
        assert_eq!(parse_date("Invalid datetime data"), None);
        // 25 December 2026 is a Friday.
        assert_eq!(now().set_command(), "date 2026-12-25 10:30:00 5");
    }

    #[test]
    fn storage_replies_are_read() {
        assert_eq!(parse_space(SD), Space::Found { total_kib: 31_154_688, free_kib: 31_000_000 });
        assert_eq!(parse_space("storage info /ext\r\nStorage error: filesystem not ready\r\n>: "), Space::Error("filesystem not ready".into()));
        assert_eq!(parse_space(">: "), Space::Unknown);
    }

    #[test]
    fn faults_are_named_and_only_fixable_ones_get_a_button() {
        let mut r = healthy();
        r.device = DEVICE.replace("radio.mode                    : Stack", "radio.mode                    : FUS").replace("provisioned   : US", "provisioned   : --");
        r.power = POWER.replace(": 97", ": 40").replace("temp                  : 27", "temp                  : 65").replace("level                  : 100", "level                  : 5");
        r.sd = "Storage error: filesystem not ready\r\n".into();
        r.sd_write = None;
        r.date = "1970-01-01 00:00:00 4".into();
        let all = assess(&r, now());
        for t in ["Bluetooth radio", "Battery health", "Battery temperature", "SD card"] {
            assert_eq!(get(&all, t).status, Status::Problem, "{t}");
        }
        for t in ["Battery charge", "Region", "Clock"] {
            assert_eq!(get(&all, t).status, Status::Warning, "{t}");
        }
        assert!(get(&all, "SD card").text.contains("Settings > Storage > Format SD Card"));
        assert_eq!(get(&all, "Clock").fix, Some(Fix::SetClock));
        assert_eq!(all.iter().filter(|f| f.fix.is_some()).count(), 1);
    }

    #[test]
    fn a_dead_radio_or_a_failed_write_is_a_problem() {
        let mut r = healthy();
        r.device = DEVICE.replace("radio.alive                   : true", "radio.alive                   : false");
        r.sd_write = Some(Err("Storage error: internal error.".into()));
        let all = assess(&r, now());
        assert_eq!(get(&all, "Bluetooth radio").status, Status::Problem);
        assert_eq!(get(&all, "SD card writing").status, Status::Problem);
    }

    #[test]
    fn old_firmware_is_noticed_for_each_known_maker() {
        let with = |fork: &str, version: &str| {
            let mut r = healthy();
            r.device = DEVICE.replace(": Official", &format!(": {fork}")).replace(": 1.5.1", &format!(": {version}"));
            get(&assess(&r, now()), "Firmware").clone()
        };
        let old = with("Unleashed", "unlshd-080");
        assert_eq!(old.status, Status::Warning);
        assert!(matches!(old.fix, Some(Fix::Firmware { id: "flipper-unleashed", ref label }) if label == "Update to unlshd-098"), "{old:?}");
        assert!(matches!(with("Unleashed", "unlshd-080c").fix, Some(Fix::Firmware { id: "flipper-unleashed-clean", .. })));
        assert_eq!(with("Momentum", "mntm-012").status, Status::Ok);
        assert_eq!(with("Momentum", "mntm-dev").status, Status::Ok);
        let official = with("Official", "1.4.3");
        assert_eq!((official.status, official.fix), (Status::Warning, None));
        assert!(with("SomethingElse", "7").text.contains("doesn't know"));
    }

    #[test]
    fn nonsense_is_not_called_healthy() {
        let all = assess(&Replies::default(), now());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].status, Status::Problem);
    }
}
