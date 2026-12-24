//! The small settings file: `key = value` lines, `#` for comments. Everything has a default, so
//! the file only needs the lines that differ.

use crate::touch::Calibration;
use std::path::PathBuf;

pub const DEFAULT_PATH: &str = "/etc/mix-flasher-hub.conf";

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// The framebuffer to draw on, instead of finding it.
    pub framebuffer: Option<PathBuf>,
    /// Screen size and bits per pixel, when the system's own answer is wrong or missing.
    pub size: Option<(usize, usize)>,
    pub bits: Option<u32>,
    /// The touch panel's /dev/input/eventN, instead of finding it.
    pub touch_device: Option<PathBuf>,
    pub calibration: Calibration,
    pub fps: u32,
    /// Skips the privacy screen at start (for a screen whose touch doesn't work). Only for
    /// someone who has read it and agrees.
    pub privacy_accepted: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config { framebuffer: None, size: None, bits: None, touch_device: None, calibration: Calibration::default(), fps: 12, privacy_accepted: false }
    }
}

fn yes_no(v: &str) -> Option<bool> {
    match v {
        "yes" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

impl Config {
    /// The settings, and a note for every line that couldn't be used.
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut c = Config::default();
        let mut bad = Vec::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                bad.push(format!("not a setting: {line}"));
                continue;
            };
            if !c.set(k.trim(), v.trim()) {
                bad.push(format!("not understood: {line}"));
            }
        }
        (c, bad)
    }

    fn set(&mut self, key: &str, v: &str) -> bool {
        fn put<T>(to: &mut T, from: Option<T>) -> bool {
            from.map(|x| *to = x).is_some()
        }
        let cal = &mut self.calibration;
        match key {
            "framebuffer" => put(&mut self.framebuffer, v.starts_with('/').then(|| Some(PathBuf::from(v)))),
            "size" => put(&mut self.size, v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).filter(|(w, h)| (1..=4096).contains(w) && (1..=4096).contains(h)).map(Some)),
            "bits" => put(&mut self.bits, v.parse().ok().filter(|b| [16, 32].contains(b)).map(Some)),
            "touch_device" => put(&mut self.touch_device, v.starts_with('/').then(|| Some(PathBuf::from(v)))),
            "swap_xy" => put(&mut cal.swap_xy, yes_no(v)),
            "invert_x" => put(&mut cal.invert_x, yes_no(v)),
            "invert_y" => put(&mut cal.invert_y, yes_no(v)),
            "x_min" => put(&mut cal.x_min, v.parse().ok()),
            "x_max" => put(&mut cal.x_max, v.parse().ok()),
            "y_min" => put(&mut cal.y_min, v.parse().ok()),
            "y_max" => put(&mut cal.y_max, v.parse().ok()),
            "fps" => put(&mut self.fps, v.parse().ok().filter(|f| (1..=30).contains(f))),
            "privacy_accepted" => put(&mut self.privacy_accepted, yes_no(v)),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_override_the_defaults_and_bad_lines_are_reported() {
        let (c, bad) = Config::parse("# screen\nframebuffer = /dev/fb0\nsize=320x480\nbits = 16\nswap_xy = yes\ninvert_y=1\nx_min = 100 # left\nfps=15\n");
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(c.framebuffer, Some(PathBuf::from("/dev/fb0")));
        assert_eq!((c.size, c.bits, c.fps), (Some((320, 480)), Some(16), 15));
        assert!(c.calibration.swap_xy && c.calibration.invert_y && !c.calibration.invert_x);
        assert_eq!(c.calibration.x_min, 100);
        let (c, bad) = Config::parse("fps = 900\nbits=8\nframebuffer=fb0\nnonsense\ncolour = red\n");
        assert_eq!(bad.len(), 5);
        assert_eq!(c, Config::default());
    }
}
