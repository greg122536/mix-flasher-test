//! The touch panel (XPT2046, driven by the kernel's ads7846 driver): finding it, reading its
//! events with plain file reads, turning raw values into screen positions, and telling taps,
//! drags and long presses apart.

use std::path::PathBuf;

// ---------------------------------------------------------------- finding the panel

/// The /dev/input/eventN of the touch panel, from the text of /proc/bus/input/devices.
pub fn find_device(devices: &str) -> Option<PathBuf> {
    devices.split("\n\n").find_map(|block| {
        let name = block.lines().find_map(|l| l.strip_prefix("N: Name="))?.to_ascii_uppercase();
        if !(name.contains("ADS7846") || name.contains("XPT2046")) {
            return None;
        }
        let handlers = block.lines().find_map(|l| l.strip_prefix("H: Handlers="))?;
        let event = handlers.split_whitespace().find(|h| h.strip_prefix("event").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))?;
        Some(PathBuf::from("/dev/input").join(event))
    })
}

// ---------------------------------------------------------------- events

/// Size of the kernel's `struct input_event` for this program: two longs of time, then
/// type (u16), code (u16) and value (i32). 24 bytes on 64-bit, 16 on 32-bit.
pub const EVENT_SIZE: usize = 2 * std::mem::size_of::<usize>() + 8;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const BTN_TOUCH: u16 = 0x14a;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

/// Reads one event record of `size` bytes (the time at the front isn't needed).
pub fn parse_event(b: &[u8], size: usize) -> Option<Event> {
    if b.len() != size || size < 8 {
        return None;
    }
    let t = &b[size - 8..];
    Some(Event { kind: u16::from_ne_bytes([t[0], t[1]]), code: u16::from_ne_bytes([t[2], t[3]]), value: i32::from_ne_bytes([t[4], t[5], t[6], t[7]]) })
}

/// Where the panel says the finger is, in its own numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sample {
    pub down: bool,
    pub x: i32,
    pub y: i32,
}

/// Collects events into whole samples.
#[derive(Debug, Default)]
pub struct Assembler {
    now: Sample,
}

impl Assembler {
    /// A sample each time the panel finishes a report.
    pub fn push(&mut self, e: Event) -> Option<Sample> {
        match (e.kind, e.code) {
            (EV_ABS, ABS_X) => self.now.x = e.value,
            (EV_ABS, ABS_Y) => self.now.y = e.value,
            (EV_KEY, BTN_TOUCH) => self.now.down = e.value != 0,
            (EV_SYN, SYN_REPORT) => return Some(self.now),
            _ => {}
        }
        None
    }
}

// ---------------------------------------------------------------- calibration

/// How raw panel values map to the screen. The kernel overlay already swaps the panel's axes to
/// suit a landscape screen; change these in the settings file if touches land elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calibration {
    pub swap_xy: bool,
    pub invert_x: bool,
    pub invert_y: bool,
    /// Raw values at the screen's edges (after swapping).
    pub x_min: i32,
    pub x_max: i32,
    pub y_min: i32,
    pub y_max: i32,
}

impl Default for Calibration {
    fn default() -> Calibration {
        Calibration { swap_xy: false, invert_x: false, invert_y: false, x_min: 200, x_max: 3900, y_min: 250, y_max: 3850 }
    }
}

impl Calibration {
    /// Raw panel values to a point on a `w` x `h` screen.
    pub fn apply(&self, x: i32, y: i32, w: usize, h: usize) -> (f32, f32) {
        let (x, y) = if self.swap_xy { (y, x) } else { (x, y) };
        #[allow(clippy::cast_precision_loss)]
        let axis = |v: i32, lo: i32, hi: i32, size: usize, invert: bool| {
            let span = (hi.saturating_sub(lo)) as f32;
            let k = if span == 0.0 { 0.0 } else { (v.saturating_sub(lo) as f32 / span).clamp(0.0, 1.0) };
            let k = if invert { 1.0 - k } else { k };
            k * size.saturating_sub(1) as f32
        };
        (axis(x, self.x_min, self.x_max, w, self.invert_x), axis(y, self.y_min, self.y_max, h, self.invert_y))
    }
}

// ---------------------------------------------------------------- gestures

/// Held this long without moving shows the help.
pub const LONG_PRESS_SECS: f64 = 0.8;
/// Movement (screen pixels) that makes a touch a drag. Resistive panels wobble a little.
pub const DRAG_PX: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    Tap { x: f32, y: f32 },
    LongPress,
    /// The finger has started dragging.
    DragStart,
    /// How far the finger moved since the last one of these.
    Drag { dx: f32, dy: f32 },
}

#[derive(Debug, Clone, Copy)]
struct Press {
    start: (f32, f32),
    last: (f32, f32),
    at: f64,
    dragging: bool,
    long: bool,
}

#[derive(Debug, Default)]
pub struct Recognizer {
    press: Option<Press>,
}

impl Recognizer {
    /// Where the finger is now, if it's on the screen.
    pub fn finger(&self) -> Option<(f32, f32)> {
        self.press.map(|p| p.last)
    }

    /// Takes a screen position (`down`: the finger is on the panel).
    pub fn update(&mut self, down: bool, at: (f32, f32), now: f64) -> Vec<Gesture> {
        let mut out = Vec::new();
        match (&mut self.press, down) {
            (None, true) => self.press = Some(Press { start: at, last: at, at: now, dragging: false, long: false }),
            (Some(p), true) => {
                if !p.dragging && !p.long && (at.0 - p.start.0).hypot(at.1 - p.start.1) > DRAG_PX {
                    p.dragging = true;
                    p.last = p.start;
                    out.push(Gesture::DragStart);
                }
                if p.dragging {
                    out.push(Gesture::Drag { dx: at.0 - p.last.0, dy: at.1 - p.last.1 });
                }
                p.last = at;
            }
            (Some(p), false) => {
                if !p.dragging && !p.long {
                    out.push(Gesture::Tap { x: p.start.0, y: p.start.1 });
                }
                self.press = None;
            }
            (None, false) => {}
        }
        out
    }

    /// Call often: a finger held still sends no events, so a long press is noticed here.
    pub fn tick(&mut self, now: f64) -> Option<Gesture> {
        let p = self.press.as_mut()?;
        if p.dragging || p.long || now - p.at < LONG_PRESS_SECS {
            return None;
        }
        p.long = true;
        Some(Gesture::LongPress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = "I: Bus=0003 Vendor=046d Product=c31c Version=0110\n\
N: Name=\"Logitech USB Keyboard\"\n\
H: Handlers=sysrq kbd event0\n\
\n\
I: Bus=0000 Vendor=0000 Product=0000 Version=0000\n\
N: Name=\"ADS7846 Touchscreen\"\n\
P: Phys=spi0.1/input0\n\
H: Handlers=mouse0 event3 \n\
B: EV=b\n\
\n";

    #[test]
    fn the_touch_panel_is_found_among_other_inputs() {
        assert_eq!(find_device(DEVICES), Some(PathBuf::from("/dev/input/event3")));
        assert_eq!(find_device(&DEVICES.replace("ADS7846", "xpt2046")), Some(PathBuf::from("/dev/input/event3")));
        assert_eq!(find_device(&DEVICES.replace("ADS7846", "Other")), None);
        assert_eq!(find_device(&DEVICES.replace("event3", "eventX")), None);
        assert_eq!(find_device(""), None);
    }

    fn record(size: usize, kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut b = vec![0x55u8; size - 8];
        b.extend(kind.to_ne_bytes());
        b.extend(code.to_ne_bytes());
        b.extend(value.to_ne_bytes());
        b
    }

    #[test]
    fn event_records_of_both_sizes_become_samples() {
        for size in [16, 24, EVENT_SIZE] {
            let mut a = Assembler::default();
            let events = [(EV_KEY, BTN_TOUCH, 1), (EV_ABS, ABS_X, 1200), (EV_ABS, ABS_Y, 3000), (EV_ABS, 24, 90), (EV_SYN, SYN_REPORT, 0)];
            let got: Vec<Sample> = events.iter().filter_map(|(k, c, v)| a.push(parse_event(&record(size, *k, *c, *v), size).unwrap())).collect();
            assert_eq!(got, vec![Sample { down: true, x: 1200, y: 3000 }]);
            assert_eq!(a.push(Event { kind: EV_KEY, code: BTN_TOUCH, value: 0 }), None);
            assert_eq!(a.push(Event { kind: EV_SYN, code: SYN_REPORT, value: 0 }), Some(Sample { down: false, x: 1200, y: 3000 }));
        }
        assert_eq!(parse_event(&[0; 15], 16), None);
    }

    #[test]
    fn calibration_scales_swaps_inverts_and_stays_on_screen() {
        let c = Calibration { swap_xy: false, invert_x: false, invert_y: false, x_min: 100, x_max: 1100, y_min: 200, y_max: 2200 };
        assert_eq!(c.apply(100, 200, 480, 320), (0.0, 0.0));
        assert_eq!(c.apply(1100, 2200, 480, 320), (479.0, 319.0));
        assert_eq!(c.apply(-50, 99_999, 480, 320), (0.0, 319.0));
        let inv = Calibration { invert_x: true, invert_y: true, ..c };
        assert_eq!(inv.apply(100, 200, 480, 320), (479.0, 319.0));
        let swapped = Calibration { swap_xy: true, ..c };
        assert_eq!(swapped.apply(200, 1100, 480, 320), (479.0, 0.0));
        // A silly range doesn't divide by zero.
        assert_eq!(Calibration { x_max: 100, ..c }.apply(500, 200, 480, 320).0, 0.0);
    }

    #[test]
    fn taps_drags_and_long_presses_are_told_apart() {
        let mut r = Recognizer::default();
        assert!(r.update(true, (100.0, 100.0), 0.0).is_empty());
        assert!(r.update(true, (104.0, 101.0), 0.1).is_empty(), "wobble isn't a drag");
        assert_eq!(r.update(false, (104.0, 101.0), 0.2), vec![Gesture::Tap { x: 100.0, y: 100.0 }]);

        r.update(true, (100.0, 100.0), 1.0);
        assert_eq!(r.update(true, (140.0, 100.0), 1.1), vec![Gesture::DragStart, Gesture::Drag { dx: 40.0, dy: 0.0 }]);
        assert_eq!(r.update(true, (150.0, 90.0), 1.2), vec![Gesture::Drag { dx: 10.0, dy: -10.0 }]);
        assert_eq!(r.tick(5.0), None, "a drag never turns into a long press");
        assert!(r.update(false, (150.0, 90.0), 1.3).is_empty());

        r.update(true, (50.0, 50.0), 2.0);
        assert_eq!(r.tick(2.5), None);
        assert_eq!(r.tick(2.9), Some(Gesture::LongPress));
        assert_eq!(r.tick(3.5), None, "only once");
        assert!(r.update(false, (50.0, 50.0), 3.6).is_empty(), "no tap after a long press");
    }
}
