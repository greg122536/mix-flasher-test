//! "How to build it": the parts, steps and wires for every project that needs them.
//!
//! Everything is keyed by the catalogue id, and the pictures the app draws are made from this data
//! alone. Pin numbers come from each sketch's source (a test checks they still match) or, for
//! other people's firmware, from that project's own pin settings at the version pinned in the
//! catalogue.

use crate::catalog::{Fun, How};
use crate::connect::Board;

/// Suggested wire colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Red,
    Black,
    Yellow,
    Green,
    Blue,
    White,
    Orange,
    Purple,
    Grey,
    Brown,
    Pink,
}

impl Color {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Color::Red => "red",
            Color::Black => "black",
            Color::Yellow => "yellow",
            Color::Green => "green",
            Color::Blue => "blue",
            Color::White => "white",
            Color::Orange => "orange",
            Color::Purple => "purple",
            Color::Grey => "grey",
            Color::Brown => "brown",
            Color::Pink => "pink",
        }
    }

    /// Red, green and blue, 0 to 1.
    #[must_use]
    pub fn rgb(self) -> (f64, f64, f64) {
        let c: u32 = match self {
            Color::Red => 0xe0342b,
            Color::Black => 0x0c0c0e,
            Color::Yellow => 0xf5d312,
            Color::Green => 0x2fbf4a,
            Color::Blue => 0x3b7cf0,
            Color::White => 0xf4f4f4,
            Color::Orange => 0xf5861f,
            Color::Purple => 0xa45ad6,
            Color::Grey => 0x9a9aa2,
            Color::Brown => 0x96592c,
            Color::Pink => 0xf27bb2,
        };
        let part = |shift: u32| f64::from((c >> shift) & 0xff) / 255.0;
        (part(16), part(8), part(0))
    }
}

/// Where a wire starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// A pin on the board, by its printed label ("2", "A0", "GPIO16", "GP15", "5V", "GND").
    Board(&'static str),
    /// A leg of another part.
    Part(&'static str, &'static str),
}

#[derive(Debug, Clone, Copy)]
pub struct Wire {
    pub from: Start,
    pub part: &'static str,
    pub pin: &'static str,
    pub color: Color,
    /// Empty, or for example "through a 220 \u{3a9} resistor".
    pub note: &'static str,
}

/// The wires for some of a project's boards (boards differ in pin names).
#[derive(Debug)]
pub struct Layout {
    pub boards: &'static [Board],
    pub wires: &'static [Wire],
}

#[derive(Debug)]
pub struct Guide {
    pub id: &'static str,
    pub parts: &'static [&'static str],
    pub steps: &'static [&'static str],
    pub safety: &'static [&'static str],
    pub layouts: &'static [Layout],
}

impl Guide {
    #[must_use]
    pub fn layout(&self, board: Board) -> Option<&'static Layout> {
        let layouts: &'static [Layout] = self.layouts;
        layouts.iter().find(|l| l.boards.contains(&board))
    }
}

const fn w(board_pin: &'static str, part: &'static str, pin: &'static str, color: Color, note: &'static str) -> Wire {
    Wire { from: Start::Board(board_pin), part, pin, color, note }
}

const fn link(from: &'static str, leg: &'static str, part: &'static str, pin: &'static str, color: Color, note: &'static str) -> Wire {
    Wire { from: Start::Part(from, leg), part, pin, color, note }
}

/// The guide for a catalogue entry: by its id, or else by its sketch's name.
#[must_use]
pub fn guide_for(f: &Fun) -> Option<&'static Guide> {
    let by = |key: &str| GUIDES.iter().find(|g| g.id == key);
    by(f.id).or_else(|| match f.how {
        How::Sketch { name, .. } => by(name),
        _ => None,
    })
}

/// Power and ground pins: wired, but not something a sketch names.
#[must_use]
pub fn is_power(pin: &str) -> bool {
    matches!(pin, "5V" | "3V3" | "GND" | "VBUS")
}

/// A pin as a sentence would say it: the Uno prints bare numbers.
#[must_use]
pub fn pin_text(label: &str) -> String {
    if label.chars().all(|c| c.is_ascii_digit()) {
        format!("pin {label}")
    } else {
        label.to_string()
    }
}

/// The pins printed on the usual development board.
#[must_use]
pub fn board_pins(board: Board) -> Vec<String> {
    let numbered = |prefix: &str, ns: &mut dyn Iterator<Item = u32>| ns.map(|n| format!("{prefix}{n}")).collect::<Vec<_>>();
    let (mut pins, power): (Vec<String>, &[&str]) = match board {
        Board::Uno => {
            let mut p = numbered("", &mut (0..=13));
            p.extend(numbered("A", &mut (0..=5)));
            (p, &["5V", "3V3", "GND"])
        }
        Board::Esp32 => (numbered("GPIO", &mut [0, 1, 2, 3, 4, 5].into_iter().chain(12..=19).chain(21..=23).chain(25..=27).chain(32..=36).chain([39])), &["5V", "3V3", "GND"]),
        Board::Esp32S3 => (numbered("GPIO", &mut (0..=21).chain(35..=48)), &["5V", "3V3", "GND"]),
        Board::Esp32C3 => (numbered("GPIO", &mut (0..=10).chain(18..=21)), &["5V", "3V3", "GND"]),
        Board::Esp32C6 => (numbered("GPIO", &mut (0..=13).chain([15]).chain(16..=23)), &["5V", "3V3", "GND"]),
        Board::Esp32C5 => (numbered("GPIO", &mut (0..=15).chain(23..=28)), &["5V", "3V3", "GND"]),
        Board::Pico | Board::Pico2 => (numbered("GP", &mut (0..=22).chain(26..=28)), &["VBUS", "3V3", "GND"]),
        Board::FlipperZero => (Vec::new(), &[]),
    };
    pins.extend(power.iter().map(|s| (*s).to_string()));
    pins
}

/// Every guide.
pub static GUIDES: &[Guide] = &[
    Guide {
        id: "uno-simon-says",
        parts: &[
            "4 LEDs (ideally four colours)",
            "4 push buttons",
            "1 passive buzzer",
            "4 x 220 Ω resistors",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Run a wire from the board’s GND to the breadboard’s blue (−) rail, and use that rail for every GND wire.",
            "On each LED the longer leg is +. It goes to the board pin through its resistor; the shorter leg goes to GND. Line the four LEDs up: pins 2, 3, 4 and 5.",
            "A small button has four legs. Put it across the middle gap of the breadboard and use two legs that are diagonally opposite. Put each one under its LED: pins 6, 7, 8 and 9.",
            "Buzzer: + to pin 10, the other leg to GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "LEDs only work one way round (long leg is +). Never connect an LED without its resistor.",
            "The passive buzzer has a + mark: put it the right way round.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("2", "LED 1 (red)", "long leg (+)", Color::Orange, "through a 220 Ω resistor"),
                w("GND", "LED 1 (red)", "short leg (−)", Color::Black, ""),
                w("3", "LED 2 (yellow)", "long leg (+)", Color::Yellow, "through a 220 Ω resistor"),
                w("GND", "LED 2 (yellow)", "short leg (−)", Color::Black, ""),
                w("4", "LED 3 (green)", "long leg (+)", Color::Green, "through a 220 Ω resistor"),
                w("GND", "LED 3 (green)", "short leg (−)", Color::Black, ""),
                w("5", "LED 4 (blue)", "long leg (+)", Color::Blue, "through a 220 Ω resistor"),
                w("GND", "LED 4 (blue)", "short leg (−)", Color::Black, ""),
                w("6", "Button 1", "one leg", Color::White, ""),
                w("GND", "Button 1", "other leg", Color::Black, "the leg diagonally opposite"),
                w("7", "Button 2", "one leg", Color::Grey, ""),
                w("GND", "Button 2", "other leg", Color::Black, "the leg diagonally opposite"),
                w("8", "Button 3", "one leg", Color::Brown, ""),
                w("GND", "Button 3", "other leg", Color::Black, "the leg diagonally opposite"),
                w("9", "Button 4", "one leg", Color::Pink, ""),
                w("GND", "Button 4", "other leg", Color::Black, "the leg diagonally opposite"),
                w("10", "Buzzer", "+", Color::Purple, ""),
                w("GND", "Buzzer", "−", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-reaction-timer",
        parts: &[
            "1 push button",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "A small button has four legs. Put it across the middle gap of the breadboard and use two legs that are diagonally opposite.",
            "One leg to pin 2, the diagonal leg to GND. The board’s own “L” LED is the light, so nothing else is needed.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("2", "Button", "one leg", Color::Yellow, ""),
                w("GND", "Button", "other leg", Color::Black, "the leg diagonally opposite"),
            ] },
        ],
    },
    Guide {
        id: "uno-distance-display",
        parts: &[
            "HC-SR04 ultrasonic sensor",
            "LCD1602 screen",
            "10k potentiometer",
            "1 x 220 Ω resistor (screen backlight)",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Run the board’s 5V to the breadboard’s red (+) rail. Run a wire from the board’s GND to the breadboard’s blue (−) rail, and use that rail for every GND wire.",
            "Push the LCD1602 into the breadboard. Its pins are numbered from the left: VSS, VDD, V0, RS, RW, E, D0 to D7, A, K. D0 to D3 stay empty.",
            "Wire the screen and the potentiometer as in the picture.",
            "Wire the sensor: VCC to 5V, Trig to pin 2, Echo to pin 3, GND to GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
            "Turn the potentiometer after writing until the letters on the screen are clear.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("GND", "LCD1602", "VSS", Color::Black, ""),
                w("5V", "LCD1602", "VDD", Color::Red, ""),
                w("7", "LCD1602", "RS", Color::Yellow, ""),
                w("GND", "LCD1602", "RW", Color::Black, ""),
                w("8", "LCD1602", "E", Color::Green, ""),
                w("9", "LCD1602", "D4", Color::Blue, ""),
                w("10", "LCD1602", "D5", Color::White, ""),
                w("11", "LCD1602", "D6", Color::Orange, ""),
                w("12", "LCD1602", "D7", Color::Purple, ""),
                w("5V", "LCD1602", "A (backlight +)", Color::Red, "through a 220 Ω resistor"),
                w("GND", "LCD1602", "K (backlight −)", Color::Black, ""),
                w("5V", "10k potentiometer", "one outer leg", Color::Red, ""),
                w("GND", "10k potentiometer", "other outer leg", Color::Black, ""),
                link("10k potentiometer", "middle leg", "LCD1602", "V0 (contrast)", Color::Grey, ""),
                w("5V", "HC-SR04", "VCC", Color::Red, ""),
                w("2", "HC-SR04", "Trig", Color::Yellow, ""),
                w("3", "HC-SR04", "Echo", Color::Green, ""),
                w("GND", "HC-SR04", "GND", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-weather-station",
        parts: &[
            "DHT11 temperature and humidity sensor",
            "LCD1602 screen",
            "10k potentiometer",
            "1 x 220 Ω resistor (screen backlight)",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Run the board’s 5V to the breadboard’s red (+) rail. Run a wire from the board’s GND to the breadboard’s blue (−) rail, and use that rail for every GND wire.",
            "Push the LCD1602 into the breadboard. Its pins are numbered from the left: VSS, VDD, V0, RS, RW, E, D0 to D7, A, K. D0 to D3 stay empty.",
            "Wire the screen and the potentiometer as in the picture.",
            "Wire the sensor by the letters printed on it: VCC (+) to 5V, DATA (S) to pin 2, GND (−) to GND. Some have the legs in another order.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
            "Turn the potentiometer after writing until the letters on the screen are clear.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
            "Check the sensor’s own labels before powering it: swapped power legs can break it.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("GND", "LCD1602", "VSS", Color::Black, ""),
                w("5V", "LCD1602", "VDD", Color::Red, ""),
                w("7", "LCD1602", "RS", Color::Yellow, ""),
                w("GND", "LCD1602", "RW", Color::Black, ""),
                w("8", "LCD1602", "E", Color::Green, ""),
                w("9", "LCD1602", "D4", Color::Blue, ""),
                w("10", "LCD1602", "D5", Color::White, ""),
                w("11", "LCD1602", "D6", Color::Orange, ""),
                w("12", "LCD1602", "D7", Color::Purple, ""),
                w("5V", "LCD1602", "A (backlight +)", Color::Red, "through a 220 Ω resistor"),
                w("GND", "LCD1602", "K (backlight −)", Color::Black, ""),
                w("5V", "10k potentiometer", "one outer leg", Color::Red, ""),
                w("GND", "10k potentiometer", "other outer leg", Color::Black, ""),
                link("10k potentiometer", "middle leg", "LCD1602", "V0 (contrast)", Color::Grey, ""),
                w("5V", "DHT11", "VCC (+)", Color::Red, ""),
                w("2", "DHT11", "DATA (S)", Color::Yellow, ""),
                w("GND", "DHT11", "GND (−)", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-theremin",
        parts: &[
            "HC-SR04 ultrasonic sensor",
            "1 passive buzzer",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Run a wire from the board’s GND to the breadboard’s blue (−) rail, and use that rail for every GND wire.",
            "Sensor: VCC to 5V, Trig to pin 2, Echo to pin 3, GND to GND.",
            "Buzzer: + to pin 8, the other leg to GND.",
            "Point the sensor upwards so your hand can move above it.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "The passive buzzer has a + mark: put it the right way round.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("5V", "HC-SR04", "VCC", Color::Red, ""),
                w("2", "HC-SR04", "Trig", Color::Yellow, ""),
                w("3", "HC-SR04", "Echo", Color::Green, ""),
                w("GND", "HC-SR04", "GND", Color::Black, ""),
                w("8", "Buzzer", "+", Color::Purple, ""),
                w("GND", "Buzzer", "−", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-servo-radar",
        parts: &[
            "SG90 servo",
            "HC-SR04 ultrasonic sensor",
            "Jumper wires (male to female for the sensor)",
            "Tape",
        ],
        steps: &[
            "Servo plug: the orange wire to pin 9, red to 5V, brown to GND.",
            "Sensor: VCC to 5V, Trig to pin 2, Echo to pin 3, GND to GND. Use long wires so it can turn.",
            "Tape the sensor on top of the servo arm.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
            "Keep fingers and wires clear of the servo arm while it moves.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("9", "SG90 servo", "signal (orange)", Color::Orange, ""),
                w("5V", "SG90 servo", "power (red)", Color::Red, ""),
                w("GND", "SG90 servo", "ground (brown)", Color::Brown, ""),
                w("5V", "HC-SR04", "VCC", Color::Red, ""),
                w("2", "HC-SR04", "Trig", Color::Yellow, ""),
                w("3", "HC-SR04", "Echo", Color::Green, ""),
                w("GND", "HC-SR04", "GND", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-dice",
        parts: &[
            "1-digit 7-segment display (common cathode, 5161AS)",
            "1 push button",
            "7 x 220 Ω resistors",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Put the display across the middle gap of the breadboard, decimal point at the bottom right.",
            "Looking at the front, the top legs from the left are g, f, COM, a, b. The bottom legs are e, d, COM, c, decimal point.",
            "Wire segments a to g to pins 2 to 8, each through its own 220 Ω resistor. Wire one COM leg to GND.",
            "A small button has four legs. Put it across the middle gap of the breadboard and use two legs that are diagonally opposite. Wire it between pin 10 and GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project. If the digit looks inside out, your display is common anode: see the top of the sketch.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
            "Every segment needs its own resistor.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("2", "7-segment display", "segment a", Color::Yellow, "through a 220 Ω resistor"),
                w("3", "7-segment display", "segment b", Color::Green, "through a 220 Ω resistor"),
                w("4", "7-segment display", "segment c", Color::Blue, "through a 220 Ω resistor"),
                w("5", "7-segment display", "segment d", Color::White, "through a 220 Ω resistor"),
                w("6", "7-segment display", "segment e", Color::Orange, "through a 220 Ω resistor"),
                w("7", "7-segment display", "segment f", Color::Purple, "through a 220 Ω resistor"),
                w("8", "7-segment display", "segment g", Color::Grey, "through a 220 Ω resistor"),
                w("GND", "7-segment display", "common (COM)", Color::Black, ""),
                w("10", "Button", "one leg", Color::Pink, ""),
                w("GND", "Button", "other leg", Color::Black, "the leg diagonally opposite"),
            ] },
        ],
    },
    Guide {
        id: "uno-snake",
        parts: &[
            "MAX7219 8x8 LED matrix module",
            "Joystick module",
            "Jumper wires (male to female)",
        ],
        steps: &[
            "Matrix: use the pins on its input side (marked DIN). VCC to 5V, GND to GND, DIN to pin 12, CS to pin 10, CLK to pin 11.",
            "Joystick: +5V to 5V, GND to GND, VRx to A0, VRy to A1, SW to pin 2.",
            "The Uno has one 5V pin used twice here: share it through the breadboard’s red (+) rail.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("5V", "MAX7219 matrix", "VCC", Color::Red, ""),
                w("GND", "MAX7219 matrix", "GND", Color::Black, ""),
                w("12", "MAX7219 matrix", "DIN", Color::Yellow, ""),
                w("10", "MAX7219 matrix", "CS", Color::Green, ""),
                w("11", "MAX7219 matrix", "CLK", Color::Blue, ""),
                w("5V", "Joystick", "+5V", Color::Red, ""),
                w("GND", "Joystick", "GND", Color::Black, ""),
                w("A0", "Joystick", "VRx", Color::White, ""),
                w("A1", "Joystick", "VRy", Color::Orange, ""),
                w("2", "Joystick", "SW", Color::Purple, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-card-lock",
        parts: &[
            "RC522 RFID reader",
            "A card or tag",
            "1 green LED and 1 red LED",
            "2 x 220 Ω resistors",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Run a wire from the board’s GND to the breadboard’s blue (−) rail, and use that rail for every GND wire.",
            "Reader: its 3.3V pin goes to the board’s 3V3 pin (not 5V). Then GND, RST to 9, SDA to 10, MOSI to 11, MISO to 12, SCK to 13. IRQ stays empty.",
            "Green LED to pin 5 and red LED to pin 4, each through a 220 Ω resistor; short legs to GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "The reader is a 3.3 V part: powering it from 5V can destroy it.",
            "The Uno’s signal pins give 5 V. Kit lessons wire them straight to the reader; to be gentler on it, put a divider (1k in line, 2k to GND) on SCK, MOSI, SDA and RST.",
            "LEDs only work one way round (long leg is +). Never connect an LED without its resistor.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("3V3", "RC522 reader", "3.3V", Color::Red, "3.3 V only, never 5V"),
                w("GND", "RC522 reader", "GND", Color::Black, ""),
                w("9", "RC522 reader", "RST", Color::Yellow, ""),
                w("10", "RC522 reader", "SDA (SS)", Color::Green, ""),
                w("11", "RC522 reader", "MOSI", Color::Blue, ""),
                w("12", "RC522 reader", "MISO", Color::White, ""),
                w("13", "RC522 reader", "SCK", Color::Orange, ""),
                w("5", "Green LED", "long leg (+)", Color::Green, "through a 220 Ω resistor"),
                w("GND", "Green LED", "short leg (−)", Color::Black, ""),
                w("4", "Red LED", "long leg (+)", Color::Pink, "through a 220 Ω resistor"),
                w("GND", "Red LED", "short leg (−)", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-remote-lights",
        parts: &[
            "IR receiver",
            "IR remote (with its battery)",
            "3 LEDs",
            "3 x 220 Ω resistors",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Run a wire from the board’s GND to the breadboard’s blue (−) rail, and use that rail for every GND wire.",
            "IR receiver: check its labels. Signal to pin 11, VCC to 5V, GND to GND.",
            "On each LED the longer leg is +. It goes to the board pin through its resistor; the shorter leg goes to GND. Use pins 4, 5 and 6.",
            "Check every wire against the picture, then plug in the USB cable and write the project. Pull the plastic tab out of a new remote.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "LEDs only work one way round (long leg is +). Never connect an LED without its resistor.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("11", "IR receiver", "signal (S)", Color::Yellow, ""),
                w("5V", "IR receiver", "VCC (+)", Color::Red, ""),
                w("GND", "IR receiver", "GND (−)", Color::Black, ""),
                w("4", "LED 1", "long leg (+)", Color::Green, "through a 220 Ω resistor"),
                w("GND", "LED 1", "short leg (−)", Color::Black, ""),
                w("5", "LED 2", "long leg (+)", Color::Blue, "through a 220 Ω resistor"),
                w("GND", "LED 2", "short leg (−)", Color::Black, ""),
                w("6", "LED 3", "long leg (+)", Color::White, "through a 220 Ω resistor"),
                w("GND", "LED 3", "short leg (−)", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-buzzer-songs",
        parts: &[
            "1 passive buzzer",
            "1 push button",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Buzzer: + to pin 8, the other leg to GND.",
            "A small button has four legs. Put it across the middle gap of the breadboard and use two legs that are diagonally opposite. Wire it between pin 2 and GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "The passive buzzer has a + mark: put it the right way round.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("8", "Buzzer", "+", Color::Purple, ""),
                w("GND", "Buzzer", "−", Color::Black, ""),
                w("2", "Button", "one leg", Color::Yellow, ""),
                w("GND", "Button", "other leg", Color::Black, "the leg diagonally opposite"),
            ] },
        ],
    },
    Guide {
        id: "s3-push-to-talk",
        parts: &["INMP441 I2S microphone", "Jumper wires"],
        steps: &[
            "Wire the microphone as in the picture: power to 3V3 (never 5V), L/R to GND.",
            "Plug the USB cable into the S3 and write the project.",
            "On this computer run listen.py (the project's description says where it is). Hold BOOT and speak; let go to get the words written down.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: these pins are damaged by 5 V. Never join 3V3 or 5V straight to GND.", "Record people only if they agree."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("3V3", "INMP441 microphone", "VDD", Color::Red, ""),
                w("GND", "INMP441 microphone", "GND", Color::Black, ""),
                w("GND", "INMP441 microphone", "L/R", Color::Black, "picks the left channel"),
                w("GPIO4", "INMP441 microphone", "SCK", Color::Yellow, ""),
                w("GPIO5", "INMP441 microphone", "WS", Color::Green, ""),
                w("GPIO6", "INMP441 microphone", "SD", Color::Blue, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-voice-commands",
        parts: &["INMP441 I2S microphone", "Jumper wires"],
        steps: &[
            "Wire the microphone as in the picture: power to 3V3 (never 5V), L/R to GND.",
            "Write the project, then open a serial monitor at 115200.",
            "Type teach 1 lamp and say the word three times when asked. Then say it to change the light.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: these pins are damaged by 5 V. Never join 3V3 or 5V straight to GND."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("3V3", "INMP441 microphone", "VDD", Color::Red, ""),
                w("GND", "INMP441 microphone", "GND", Color::Black, ""),
                w("GND", "INMP441 microphone", "L/R", Color::Black, "picks the left channel"),
                w("GPIO4", "INMP441 microphone", "SCK", Color::Yellow, ""),
                w("GPIO5", "INMP441 microphone", "WS", Color::Green, ""),
                w("GPIO6", "INMP441 microphone", "SD", Color::Blue, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-voice-recorder",
        parts: &["INMP441 I2S microphone", "microSD card module (3.3 V) and card (optional)", "Jumper wires"],
        steps: &[
            "Wire the microphone as in the picture: power to 3V3 (never 5V), L/R to GND.",
            "Optional: wire the card module (3.3 V type) and put in a FAT32 card.",
            "Write the project. Press BOOT to start recording and again to stop.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: these pins are damaged by 5 V. Never join 3V3 or 5V straight to GND.", "Record people only if they agree.", "Use a card module made for 3.3 V; a 5 V-only one can damage the S3."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("3V3", "INMP441 microphone", "VDD", Color::Red, ""),
                w("GND", "INMP441 microphone", "GND", Color::Black, ""),
                w("GND", "INMP441 microphone", "L/R", Color::Black, "picks the left channel"),
                w("GPIO4", "INMP441 microphone", "SCK", Color::Yellow, ""),
                w("GPIO5", "INMP441 microphone", "WS", Color::Green, ""),
                w("GPIO6", "INMP441 microphone", "SD", Color::Blue, ""),
                w("3V3", "microSD card module", "VCC", Color::Red, "3.3 V module only"),
                w("GND", "microSD card module", "GND", Color::Black, ""),
                w("GPIO10", "microSD card module", "CS", Color::Orange, ""),
                w("GPIO11", "microSD card module", "MOSI", Color::Purple, ""),
                w("GPIO12", "microSD card module", "SCK", Color::White, ""),
                w("GPIO13", "microSD card module", "MISO", Color::Grey, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-gesture-trainer",
        parts: &["MPU6050 (GY-521) motion sensor", "Jumper wires"],
        steps: &[
            "Wire the sensor as in the picture, power from 3V3.",
            "Write the project, then open a serial monitor at 115200 and follow what it asks: show each movement 5 times.",
            "Hold the sensor the same way up each time.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: these pins are damaged by 5 V. Never join 3V3 or 5V straight to GND."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("3V3", "MPU6050 sensor", "VCC", Color::Red, ""),
                w("GND", "MPU6050 sensor", "GND", Color::Black, ""),
                w("GPIO8", "MPU6050 sensor", "SDA", Color::Blue, ""),
                w("GPIO9", "MPU6050 sensor", "SCL", Color::Yellow, ""),
            ] },
        ],
    },
    Guide {
        id: "pico-uart-sniffer",
        parts: &["Jumper wires", "The gadget\u{2019}s serial pins (TX, RX, GND), 3.3 V"],
        steps: &[
            "Find the gadget\u{2019}s serial pads: often 3 or 4 in a row marked TX, RX, GND (and VCC, which you leave alone).",
            "Gadget TX to GP1 (input A), gadget RX to GP5 (input B), and GND to GND. Never connect VCC.",
            "Power the gadget as usual, write the project, then open a serial monitor at 115200. Type a speed and press Enter if the text looks like rubbish.",
        ],
        safety: &["Unplug the board and the gadget before you add or move any wire.", "3.3 V signals only: measure first. 5 V serial needs a level shifter.", "Only open and listen to gadgets you own."],
        layouts: &[
            Layout { boards: &[Board::Pico, Board::Pico2], wires: &[
                w("GP1", "Gadget", "TX", Color::Yellow, "input A"),
                w("GP5", "Gadget", "RX", Color::White, "input B"),
                w("GND", "Gadget", "GND", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "pico-i2c-scanner",
        parts: &["The I2C module to check (3.3 V)", "Jumper wires"],
        steps: &[
            "Wire the module as in the picture, power from 3V3.",
            "Write the project, then open a serial monitor at 115200: it lists what it finds every 3 seconds.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: the Pico\u{2019}s pins are damaged by 5 V. Never join 3V3 or VBUS straight to GND."],
        layouts: &[
            Layout { boards: &[Board::Pico, Board::Pico2], wires: &[
                w("3V3", "I2C module", "VCC", Color::Red, ""),
                w("GND", "I2C module", "GND", Color::Black, ""),
                w("GP4", "I2C module", "SDA", Color::Blue, ""),
                w("GP5", "I2C module", "SCL", Color::Yellow, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-arduino-isp",
        parts: &["The board or chip to program (another Uno, an ATmega328P or an ATtiny85)", "Jumper wires", "10 \u{b5}F capacitor"],
        steps: &[
            "First write this project to the programmer Uno, with nothing else connected.",
            "Then wire it to the target as in the picture: pin 10 to the target\u{2019}s RESET, 11 to MOSI, 12 to MISO, 13 to SCK, plus 5V and GND. On another Uno the target\u{2019}s pins have the same numbers (10 goes to RESET).",
            "Put the 10 \u{b5}F capacitor between RESET and GND of the programmer Uno (long leg to RESET), so it doesn\u{2019}t reset itself.",
            "Program the target with avrdude -c stk500v1 -b 19200 -P <port>, or burn a bootloader from the Arduino tools with \u{201c}Arduino as ISP\u{201d}.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "Burning fuses can lock a chip: only change fuses when you know the values are right for that chip."],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("10", "Target", "RESET", Color::Yellow, ""),
                w("11", "Target", "MOSI (pin 11)", Color::Blue, ""),
                w("12", "Target", "MISO (pin 12)", Color::Green, ""),
                w("13", "Target", "SCK (pin 13)", Color::Orange, ""),
                w("5V", "Target", "5V", Color::Red, ""),
                w("GND", "Target", "GND", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-logic-probe",
        parts: &["Jumper wire as the probe", "Jumper wire for ground"],
        steps: &[
            "A wire from A0 is the probe. Another wire joins the Uno\u{2019}s GND to the circuit\u{2019}s ground.",
            "Write the project, open a serial monitor at 115200, and touch the probe to the point you want to check.",
        ],
        safety: &["5 V circuits or lower only. Never mains, never anything above 5 V.", "Always join the grounds first."],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("A0", "Probe", "tip", Color::Yellow, "touch it to the point to check"),
                w("GND", "Circuit", "ground", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-i2c-scanner",
        parts: &["The I2C module to check", "Jumper wires"],
        steps: &[
            "Wire the module as in the picture. Use 3.3 V or 5 V, whichever the module says.",
            "Write the project, then open a serial monitor at 115200: it lists what it finds every 3 seconds.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "Never join 5V straight to GND."],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("5V", "I2C module", "VCC", Color::Red, ""),
                w("GND", "I2C module", "GND", Color::Black, ""),
                w("A4", "I2C module", "SDA", Color::Blue, ""),
                w("A5", "I2C module", "SCL", Color::Yellow, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-i2c-scanner",
        parts: &["The I2C module to check (3.3 V)", "Jumper wires"],
        steps: &[
            "Wire the module as in the picture, power from 3V3.",
            "Write the project, then open a serial monitor at 115200: it lists what it finds every 3 seconds.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: these pins are damaged by 5 V. Never join 3V3 or 5V straight to GND."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("3V3", "I2C module", "VCC", Color::Red, ""),
                w("GND", "I2C module", "GND", Color::Black, ""),
                w("GPIO8", "I2C module", "SDA", Color::Blue, ""),
                w("GPIO9", "I2C module", "SCL", Color::Yellow, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-usb-macro",
        parts: &["Push button (optional; BOOT works too)", "Jumper wires"],
        steps: &[
            "Optional: a push button between GPIO5 and GND.",
            "Write the project, then plug into the socket marked USB.",
            "Set the phrase or shortcut in a serial monitor at 115200, then press the button.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "Don\u{2019}t store passwords in it: anyone holding the board can read what it types."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("GPIO5", "Push button", "one leg", Color::Yellow, ""),
                w("GND", "Push button", "other leg", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-ir-remote",
        parts: &["IR receiver (VS1838B)", "IR LED", "NPN transistor (2N2222 or S8050)", "1 k\u{3a9} and 100 \u{3a9} resistors", "Breadboard and jumper wires"],
        steps: &[
            "Wire the receiver: OUT to GPIO4, power from 3V3.",
            "Wire the sender: GPIO5 through the 1 k\u{3a9} resistor to the transistor\u{2019}s middle leg (base), emitter to GND, IR LED from 3V3 through 100 \u{3a9} to the collector.",
            "Write the project and follow the serial monitor at 115200 to learn your remote\u{2019}s buttons.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V only: these pins are damaged by 5 V. Never join 3V3 or 5V straight to GND.", "Check the transistor\u{2019}s legs on its data sheet: E-B-C order differs between makers."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("3V3", "IR receiver", "VCC", Color::Red, ""),
                w("GND", "IR receiver", "GND", Color::Black, ""),
                w("GPIO4", "IR receiver", "OUT", Color::Yellow, ""),
                w("GPIO5", "1k resistor", "one end", Color::Green, ""),
                link("1k resistor", "other end", "Transistor", "base", Color::Green, ""),
                w("GND", "Transistor", "emitter", Color::Black, ""),
                w("3V3", "100R resistor", "one end", Color::Red, ""),
                link("100R resistor", "other end", "IR LED", "long leg (+)", Color::Red, ""),
                link("IR LED", "short leg (\u{2212})", "Transistor", "collector", Color::Blue, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-pin-meter",
        parts: &["Jumper wires (probes)"],
        steps: &[
            "Join your circuit\u{2019}s GND to the board\u{2019}s GND first.",
            "Use GPIO1, 2, 4, 5, 6 and 7 as probe wires.",
            "Write the project and watch the serial monitor at 115200.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "0 to 3.3 V only. Never touch a probe to 5 V, 12 V, mains or a car battery: it would destroy the board."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("GND", "Your circuit", "GND", Color::Black, "join the grounds first"),
                w("GPIO1", "Probe 1", "tip", Color::Yellow, ""),
                w("GPIO2", "Probe 2", "tip", Color::Green, ""),
                w("GPIO4", "Probe 3", "tip", Color::Blue, ""),
                w("GPIO5", "Probe 4", "tip", Color::White, ""),
                w("GPIO6", "Probe 5", "tip", Color::Orange, ""),
                w("GPIO7", "Probe 6", "tip", Color::Purple, ""),
            ] },
        ],
    },
    Guide {
        id: "s3-serial-bridge",
        parts: &["Jumper wires to the other device"],
        steps: &[
            "Join the two GNDs.",
            "GPIO17 to the other device\u{2019}s RX, GPIO18 to its TX (crossed over).",
            "Write the project and open a serial monitor; BOOT changes the speed.",
        ],
        safety: &["Unplug the board before you add or move any wire.", "3.3 V serial only: not RS-232 and not 5 V devices without a level shifter."],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("GND", "Other device", "GND", Color::Black, ""),
                w("GPIO17", "Other device", "RX", Color::Yellow, "S3 sends"),
                w("GPIO18", "Other device", "TX", Color::Green, "S3 receives"),
            ] },
        ],
    },
    Guide {
        id: "uno-wall-wire-finder",
        parts: &["10 cm piece of solid wire (the sensing antenna)", "10 megohm resistor", "Breadboard and jumper wires"],
        steps: &[
            "Push the 10 cm wire into A0 (or into the breadboard row joined to A0). Leave its other end free: it's the antenna.",
            "Put the 10 megohm resistor between A0 and GND. Without it the reading drifts.",
            "Plug in the USB cable, write the project, then open the Live view's \u{201c}Wall wire scan\u{201d}.",
            "Hold the board by the cable end, away from walls, and measure the air first. Then slide the antenna slowly along the wall, marking each spot.",
        ],
        safety: &[
            "This never touches mains: keep it that way. Don't open sockets or switches, and don't push the wire into anything.",
            "A hint only. It misses cables that are switched off, shielded or deep. Never drill or cut because of it: switch the circuit off at the breaker first.",
            "Unplug the board before you add or move any wire.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("A0", "Antenna wire", "one end (other end free)", Color::Yellow, ""),
                w("A0", "10M resistor", "one end", Color::Yellow, "same breadboard row"),
                w("GND", "10M resistor", "other end", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "esp-wall-wire-finder",
        parts: &["10 cm piece of solid wire (the sensing antenna)", "10 megohm resistor", "Breadboard and jumper wires"],
        steps: &[
            "Push the 10 cm wire into the sense pin (GPIO34 on the original ESP32, GPIO1 on the S3, C3, C6 and C5). Leave its other end free: it's the antenna.",
            "Put the 10 megohm resistor between that pin and GND. Without it the reading drifts.",
            "Plug in the USB cable, write the project, then open the Live view's \u{201c}Wall wire scan\u{201d}.",
            "Hold the board by the cable end, away from walls, and measure the air first. Then slide the antenna slowly along the wall, marking each spot.",
        ],
        safety: &[
            "This never touches mains: keep it that way. Don't open sockets or switches, and don't push the wire into anything.",
            "A hint only. It misses cables that are switched off, shielded or deep. Never drill or cut because of it: switch the circuit off at the breaker first.",
            "Unplug the board before you add or move any wire.",
        ],
        layouts: &[
            Layout { boards: &[Board::Esp32], wires: &[
                w("GPIO34", "Antenna wire", "one end (other end free)", Color::Yellow, ""),
                w("GPIO34", "10M resistor", "one end", Color::Yellow, "same breadboard row"),
                w("GND", "10M resistor", "other end", Color::Black, ""),
            ] },
            Layout { boards: &[Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], wires: &[
                w("GPIO1", "Antenna wire", "one end (other end free)", Color::Yellow, ""),
                w("GPIO1", "10M resistor", "one end", Color::Yellow, "same breadboard row"),
                w("GND", "10M resistor", "other end", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-night-light",
        parts: &[
            "Photoresistor (light sensor)",
            "10k resistor",
            "1 LED",
            "1 x 220 Ω resistor",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Put the photoresistor on the breadboard. One leg to 5V, the other leg to A0.",
            "Put the 10k resistor between that same A0 row and GND.",
            "LED long leg to pin 9 through 220 Ω, short leg to GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project. Cover the sensor with your hand: the LED gets brighter.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "LEDs only work one way round (long leg is +). Never connect an LED without its resistor.",
            "Never join 5V or 3V3 straight to GND, and check the red and black wires twice.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("5V", "Photoresistor", "one leg", Color::Red, ""),
                w("A0", "Photoresistor", "other leg", Color::Yellow, ""),
                w("A0", "10k resistor", "one end", Color::Yellow, "same breadboard row"),
                w("GND", "10k resistor", "other end", Color::Black, ""),
                w("9", "LED", "long leg (+)", Color::Green, "through a 220 Ω resistor"),
                w("GND", "LED", "short leg (−)", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "uno-notifier",
        parts: &[
            "1 push button (optional)",
            "Jumper wires",
        ],
        steps: &[
            "The button is only needed to send the quick reply. Wire it between pin 2 and GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
        ],
        layouts: &[
            Layout { boards: &[Board::Uno], wires: &[
                w("2", "Button", "one leg", Color::Yellow, ""),
                w("GND", "Button", "other leg", Color::Black, "the leg diagonally opposite"),
            ] },
        ],
    },
    Guide {
        id: "esp-touch-piano",
        parts: &[
            "8 short jumper wires",
            "1 passive buzzer",
            "Breadboard and jumper wires",
        ],
        steps: &[
            "Check which board you have (the original ESP32 or the ESP32-S3): the pins differ, so pick it above the picture. Pins may be printed as GPIO4, IO4, D4 or just 4.",
            "Plug one end of a short wire into each touch pin in the picture. Leave the other end free: that is the key you touch.",
            "Buzzer: + to the pin in the picture, the other leg to GND.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
            "Don’t touch the wires while it starts: it measures them first.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "The passive buzzer has a + mark: put it the right way round.",
            "Touch only the free wire ends, never the 5V or 3V3 pins.",
            "On the original ESP32, don’t hold the GPIO12 wire while the board starts, or it may not start.",
        ],
        layouts: &[
            Layout { boards: &[Board::Esp32], wires: &[
                w("GPIO4", "Note wire 1", "bare end (touch this)", Color::Yellow, ""),
                w("GPIO15", "Note wire 2", "bare end (touch this)", Color::Green, ""),
                w("GPIO13", "Note wire 3", "bare end (touch this)", Color::Blue, ""),
                w("GPIO12", "Note wire 4", "bare end (touch this)", Color::White, ""),
                w("GPIO14", "Note wire 5", "bare end (touch this)", Color::Orange, ""),
                w("GPIO27", "Note wire 6", "bare end (touch this)", Color::Purple, ""),
                w("GPIO33", "Note wire 7", "bare end (touch this)", Color::Grey, ""),
                w("GPIO32", "Note wire 8", "bare end (touch this)", Color::Brown, ""),
                w("GPIO25", "Buzzer", "+", Color::Red, ""),
                w("GND", "Buzzer", "−", Color::Black, ""),
            ] },
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("GPIO1", "Note wire 1", "bare end (touch this)", Color::Yellow, ""),
                w("GPIO2", "Note wire 2", "bare end (touch this)", Color::Green, ""),
                w("GPIO3", "Note wire 3", "bare end (touch this)", Color::Blue, ""),
                w("GPIO4", "Note wire 4", "bare end (touch this)", Color::White, ""),
                w("GPIO5", "Note wire 5", "bare end (touch this)", Color::Orange, ""),
                w("GPIO6", "Note wire 6", "bare end (touch this)", Color::Purple, ""),
                w("GPIO7", "Note wire 7", "bare end (touch this)", Color::Grey, ""),
                w("GPIO8", "Note wire 8", "bare end (touch this)", Color::Brown, ""),
                w("GPIO18", "Buzzer", "+", Color::Red, ""),
                w("GND", "Buzzer", "−", Color::Black, ""),
            ] },
        ],
    },
    Guide {
        id: "pico-mute-button",
        parts: &[
            "1 push button (a big one is nice)",
            "Jumper wires",
        ],
        steps: &[
            "A small button has four legs. Put it across the middle gap of the breadboard and use two legs that are diagonally opposite.",
            "One leg to GP15, the other to any GND pin. Pin names are printed under the board.",
            "Check every wire against the picture, then plug in the USB cable and write the project.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
        ],
        layouts: &[
            Layout { boards: &[Board::Pico, Board::Pico2], wires: &[
                w("GP15", "Button", "one leg", Color::Yellow, ""),
                w("GND", "Button", "other leg", Color::Black, "the leg diagonally opposite"),
            ] },
        ],
    },
    Guide {
        id: "debugprobe",
        parts: &[
            "Jumper wires to the other board’s SWD pins",
            "The board you want to program (3.3 V)",
        ],
        steps: &[
            "Write the debug probe onto the Pico first, then unplug both boards.",
            "Join SWCLK, SWDIO and GND to the other board’s pins of the same names.",
            "For its serial messages too, also join GP4 to the other board’s RX and GP5 to its TX.",
            "Power the other board from its own supply, then plug the Pico into this computer.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire. This goes for both boards.",
            "Only use it with 3.3 V boards: the Pico’s pins are not 5 V safe.",
            "Don’t join the two boards’ power pins unless you know the other board takes its power that way.",
        ],
        layouts: &[
            Layout { boards: &[Board::Pico, Board::Pico2], wires: &[
                w("GP2", "Other board", "SWCLK", Color::Yellow, ""),
                w("GP3", "Other board", "SWDIO", Color::Green, ""),
                w("GND", "Other board", "GND", Color::Black, ""),
                w("GP4", "Other board", "RX", Color::Orange, "optional serial"),
                w("GP5", "Other board", "TX", Color::Blue, "optional serial"),
            ] },
        ],
    },
    Guide {
        id: "gp2040-ce",
        parts: &[
            "Up to 14 arcade or push buttons (any you skip just do nothing)",
            "Wires",
            "A box or board to mount them in",
        ],
        steps: &[
            "Run one GND wire from the Pico and chain it to one leg of every button.",
            "Run the other leg of each button to its own pin as in the picture.",
            "Wire at least Start (S2): you hold it to open the settings page.",
            "Plug the Pico into the computer or console: it shows up as a game controller.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Buttons only join a pin to GND. Never wire a button to 5V or VBUS.",
        ],
        layouts: &[
            Layout { boards: &[Board::Pico], wires: &[
                w("GP2", "Button Up", "one leg", Color::Yellow, ""),
                w("GND", "Button Up", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP3", "Button Down", "one leg", Color::Green, ""),
                w("GND", "Button Down", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP4", "Button Right", "one leg", Color::Blue, ""),
                w("GND", "Button Right", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP5", "Button Left", "one leg", Color::White, ""),
                w("GND", "Button Left", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP6", "Button B1 (A / Cross)", "one leg", Color::Orange, ""),
                w("GND", "Button B1 (A / Cross)", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP7", "Button B2 (B / Circle)", "one leg", Color::Purple, ""),
                w("GND", "Button B2 (B / Circle)", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP10", "Button B3 (X / Square)", "one leg", Color::Grey, ""),
                w("GND", "Button B3 (X / Square)", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP11", "Button B4 (Y / Triangle)", "one leg", Color::Brown, ""),
                w("GND", "Button B4 (Y / Triangle)", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP13", "Button L1", "one leg", Color::Pink, ""),
                w("GND", "Button L1", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP12", "Button R1", "one leg", Color::Yellow, ""),
                w("GND", "Button R1", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP9", "Button L2", "one leg", Color::Green, ""),
                w("GND", "Button L2", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP8", "Button R2", "one leg", Color::Blue, ""),
                w("GND", "Button R2", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP16", "Button S1 (Select)", "one leg", Color::White, ""),
                w("GND", "Button S1 (Select)", "other leg", Color::Black, "the leg diagonally opposite"),
                w("GP17", "Button S2 (Start)", "one leg", Color::Orange, ""),
                w("GND", "Button S2 (Start)", "other leg", Color::Black, "the leg diagonally opposite"),
            ] },
        ],
    },
    Guide {
        id: "wled",
        parts: &[
            "WS2812B LED strip",
            "5 V power supply big enough for the strip (about 60 mA for each LED at full white)",
            "330 Ω resistor",
            "1000 µF capacitor (recommended)",
            "Wires",
        ],
        steps: &[
            "Find the arrow on the strip: connect to the end it points away from (DIN).",
            "With the supply unplugged, join supply + to the strip’s 5V and supply − to the strip’s GND.",
            "Join the board’s GND to the same GND.",
            "Join the data pin in the picture to DIN through the 330 Ω resistor. The pin differs on the C3, so pick your board above the picture.",
            "Power the strip from its supply, and the board from USB. In WLED, set how many LEDs you have.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire. Unplug the strip’s supply too.",
            "Don’t power a long strip from the board or USB: use its own 5 V supply.",
            "Check + and − before switching on: a strip powered backwards is destroyed.",
            "Never wire the supply’s 5 V to a data pin or to 3V3.",
        ],
        layouts: &[
            Layout { boards: &[Board::Esp32, Board::Esp32S3], wires: &[
                w("GPIO16", "WS2812B strip", "DIN (data in)", Color::Green, "through a 330 Ω resistor"),
                w("GND", "WS2812B strip", "GND", Color::Black, ""),
                w("GND", "5 V power supply", "−", Color::Black, "board and supply share GND"),
                link("5 V power supply", "−", "WS2812B strip", "GND", Color::Black, "thick wire"),
                link("5 V power supply", "+", "WS2812B strip", "5V", Color::Red, "thick wire; add a 1000 µF capacitor"),
            ] },
            Layout { boards: &[Board::Esp32C3], wires: &[
                w("GPIO2", "WS2812B strip", "DIN (data in)", Color::Green, "through a 330 Ω resistor"),
                w("GND", "WS2812B strip", "GND", Color::Black, ""),
                w("GND", "5 V power supply", "−", Color::Black, "board and supply share GND"),
                link("5 V power supply", "−", "WS2812B strip", "GND", Color::Black, "thick wire"),
                link("5 V power supply", "+", "WS2812B strip", "5V", Color::Red, "thick wire; add a 1000 µF capacitor"),
            ] },
        ],
    },
    Guide {
        id: "esp32-bus-pirate",
        parts: &[
            "Jumper wires",
            "The chip or board you want to talk to (your own, 3.3 V)",
        ],
        steps: &[
            "Only wire the group you need: I2C, serial (UART) or SPI. GND is always needed.",
            "Find the matching pin names in the other chip’s datasheet.",
            "Plug the board into this computer and open its terminal (see “How to open it”).",
        ],
        safety: &[
            "Unplug the board before you add or move any wire. This goes for the other chip too.",
            "The ESP32-S3’s pins take 3.3 V at most. Never connect a 5 V signal straight to them: use a level shifter or divider.",
            "Don’t feed 3V3 into a board that already has its own power.",
        ],
        layouts: &[
            Layout { boards: &[Board::Esp32S3], wires: &[
                w("GND", "Your chip or board", "GND", Color::Black, ""),
                w("3V3", "Your chip or board", "VCC", Color::Red, "only for a small 3.3 V chip with no power of its own"),
                w("GPIO6", "Your chip or board", "I2C SDA", Color::Yellow, ""),
                w("GPIO7", "Your chip or board", "I2C SCL", Color::Green, ""),
                w("GPIO18", "Your chip or board", "UART RX", Color::Orange, "board sends (TX)"),
                w("GPIO17", "Your chip or board", "UART TX", Color::Blue, "board receives (RX)"),
                w("GPIO10", "Your chip or board", "SPI CS", Color::White, ""),
                w("GPIO12", "Your chip or board", "SPI CLK", Color::Purple, ""),
                w("GPIO11", "Your chip or board", "SPI MISO (DO)", Color::Grey, ""),
                w("GPIO13", "Your chip or board", "SPI MOSI (DI)", Color::Brown, ""),
            ] },
        ],
    },
    Guide {
        id: "meshtastic",
        parts: &[
            "SX1262 LoRa radio for your country’s band",
            "Its antenna",
            "Jumper wires (none if the radio board plugs straight onto the Pico)",
        ],
        steps: &[
            "Screw or clip the antenna onto the radio first.",
            "A radio board made for the Pico (such as Waveshare’s Pico LoRa SX1262) just plugs on: match the USB end printed on it. No wires needed.",
            "With a separate module, wire it as in the picture.",
            "Plug in, write Meshtastic, then set your region before using the radio.",
        ],
        safety: &[
            "Unplug the board before you add or move any wire.",
            "Never power the radio without its antenna: it can damage the radio.",
            "Use 3V3, not VBUS or 5V.",
            "Follow your country’s radio rules.",
        ],
        layouts: &[
            Layout { boards: &[Board::Pico, Board::Pico2], wires: &[
                w("3V3", "SX1262 radio", "3V3", Color::Red, ""),
                w("GND", "SX1262 radio", "GND", Color::Black, ""),
                w("GP10", "SX1262 radio", "SCK", Color::Yellow, ""),
                w("GP11", "SX1262 radio", "MOSI", Color::Green, ""),
                w("GP12", "SX1262 radio", "MISO", Color::Blue, ""),
                w("GP3", "SX1262 radio", "CS (NSS)", Color::White, ""),
                w("GP15", "SX1262 radio", "RESET", Color::Orange, ""),
                w("GP20", "SX1262 radio", "DIO1", Color::Purple, ""),
                w("GP2", "SX1262 radio", "BUSY", Color::Grey, ""),
            ] },
        ],
    },
    Guide {
        id: "flipper-unleashed",
        parts: &[
            "microSD card (in the Flipper)",
            "USB cable",
        ],
        steps: &[
            "Turn the Flipper off.",
            "Push a microSD card into the Flipper’s card slot the way the Flipper’s manual shows, until it clicks.",
            "Turn it on. If it asks, let it format the card (this erases the card).",
            "Charge it at least half full, plug it in and write the firmware.",
        ],
        safety: &[
            "Don’t unplug the Flipper or press buttons while the update runs.",
            "Copy anything you want to keep off the card before formatting it.",
        ],
        layouts: &[
            Layout { boards: &[Board::FlipperZero], wires: &[] },
        ],
    },
    Guide {
        id: "flipper-unleashed-clean",
        parts: &[
            "microSD card (in the Flipper)",
            "USB cable",
        ],
        steps: &[
            "Turn the Flipper off.",
            "Push a microSD card into the Flipper’s card slot the way the Flipper’s manual shows, until it clicks.",
            "Turn it on. If it asks, let it format the card (this erases the card).",
            "Charge it at least half full, plug it in and write the firmware.",
        ],
        safety: &[
            "Don’t unplug the Flipper or press buttons while the update runs.",
            "Copy anything you want to keep off the card before formatting it.",
        ],
        layouts: &[
            Layout { boards: &[Board::FlipperZero], wires: &[] },
        ],
    },
    Guide {
        id: "flipper-momentum",
        parts: &[
            "microSD card (in the Flipper)",
            "USB cable",
        ],
        steps: &[
            "Turn the Flipper off.",
            "Push a microSD card into the Flipper’s card slot the way the Flipper’s manual shows, until it clicks.",
            "Turn it on. If it asks, let it format the card (this erases the card).",
            "Charge it at least half full, plug it in and write the firmware.",
        ],
        safety: &[
            "Don’t unplug the Flipper or press buttons while the update runs.",
            "Copy anything you want to keep off the card before formatting it.",
        ],
        layouts: &[
            Layout { boards: &[Board::FlipperZero], wires: &[] },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use std::collections::{BTreeSet, HashSet};

    #[test]
    fn every_project_with_parts_has_a_guide() {
        let missing: Vec<&str> = catalog::all().filter(|f| !f.parts.is_empty() && guide_for(f).is_none()).map(|f| f.id).collect();
        assert!(missing.is_empty(), "These projects need parts but have no \"How to build it\" guide: {}. Add one for each to fb-core/src/wiring.rs.", missing.join(", "));
    }

    #[test]
    fn every_guide_covers_its_boards_with_real_pins() {
        let mut seen = HashSet::new();
        for g in GUIDES {
            assert!(seen.insert(g.id), "duplicate guide {}", g.id);
            assert!(!g.parts.is_empty() && !g.steps.is_empty() && !g.safety.is_empty(), "{}", g.id);
        }
        for f in catalog::all() {
            let Some(g) = guide_for(f) else { continue };
            for b in f.boards {
                let l = g.layout(*b).unwrap_or_else(|| panic!("{} has no wiring for {b:?}", f.id));
                let pins = board_pins(*b);
                for wire in l.wires {
                    match wire.from {
                        Start::Board(p) => assert!(pins.iter().any(|x| x == p), "{}: {p} isn't a pin on the {b:?}", f.id),
                        // A part-to-part wire must start at a part that exists in the same picture.
                        Start::Part(part, _) => assert!(l.wires.iter().any(|o| o.part == part), "{}: {part}", f.id),
                    }
                }
            }
        }
    }

    /// Lines of a sketch that are compiled for `board` (only the chip `#if`s are followed).
    fn lines_for(source: &str, board: Board) -> Vec<&str> {
        let target = match board {
            Board::Esp32 => "CONFIG_IDF_TARGET_ESP32",
            Board::Esp32S3 => "CONFIG_IDF_TARGET_ESP32S3",
            _ => "",
        };
        // (this branch is compiled, a branch of this #if has been taken, it's a chip #if)
        let mut stack: Vec<(bool, bool, bool)> = Vec::new();
        let mut out = Vec::new();
        for line in source.lines() {
            let t = line.trim_start();
            if t.starts_with("#if") {
                let chip = t.contains("CONFIG_IDF_TARGET");
                let on = !chip || t.contains(&format!("({target})"));
                stack.push((on, on, chip));
            } else if t.starts_with("#else") || t.starts_with("#elif") {
                if let Some(top) = stack.last_mut() {
                    if top.2 {
                        top.0 = !top.1 && (t.starts_with("#else") || t.contains(&format!("({target})")));
                        top.1 |= top.0;
                    }
                }
            } else if t.starts_with("#endif") {
                stack.pop();
            } else if stack.iter().all(|s| s.0) {
                out.push(line);
            }
        }
        out
    }

    fn pin_name(n: &str) -> bool {
        matches!(n, "LED" | "LEDS" | "BUTTON" | "BUTTONS" | "BUZZER" | "TRIG" | "ECHO" | "SEG" | "SW" | "PADS" | "GREEN" | "RED" | "LIGHT" | "PINS" | "IN" | "OUT")
            || ["_PIN", "_SCK", "_WS", "_SD", "_CS", "_MOSI", "_MISO"].iter().any(|s| n.ends_with(s))
    }

    /// The pin numbers a sketch uses: named constants, `#define`s and the usual library calls.
    fn pins_in(source: &str, board: Board) -> BTreeSet<String> {
        let label = |v: &str| {
            let v = v.trim();
            if v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty() {
                Some(match board {
                    Board::Uno => v.to_string(),
                    Board::Pico | Board::Pico2 => format!("GP{v}"),
                    _ => format!("GPIO{v}"),
                })
            } else {
                v.strip_prefix('A').filter(|r| r.len() == 1 && r.chars().all(|c| c.is_ascii_digit())).map(|_| v.to_string())
            }
        };
        let mut pins = BTreeSet::new();
        for raw in lines_for(source, board) {
            let (code, comment) = raw.split_once("//").unwrap_or((raw, ""));
            // The board's own light isn't something to wire.
            if comment.contains("built-in") {
                continue;
            }
            let code = code.trim();
            if let Some(rest) = code.strip_prefix("#define ") {
                let mut it = rest.split_whitespace();
                if let (Some(n), Some(v)) = (it.next(), it.next()) {
                    if pin_name(n) {
                        pins.extend(label(v));
                    }
                }
            }
            if let Some(rest) = ["const byte ", "const int ", "const uint8_t ", "static const int "].iter().find_map(|p| code.strip_prefix(p)) {
                let rest = rest.trim_end_matches(';');
                if let Some((name, list)) = rest.split_once('=').filter(|(n, _)| n.contains('[')) {
                    if pin_name(name.split('[').next().unwrap_or("").trim()) {
                        pins.extend(list.trim().trim_matches(|c| c == '{' || c == '}').split(',').filter_map(label));
                    }
                } else {
                    for d in rest.split(',') {
                        if let Some((n, v)) = d.split_once('=') {
                            if pin_name(n.trim()) {
                                pins.extend(label(v));
                            }
                        }
                    }
                }
            }
            for (call, args) in [("lcd(", 6), ("MFRC522 rfid(", 2), ("LedControl lc(", 3), ("dht(", 1), ("IrReceiver.begin(", 1), (".attach(", 1), ("analogRead(", 1), ("Wire.begin(", 2), ("SERIAL_8N1, ", 2)] {
                for (at, _) in code.match_indices(call) {
                    let inner = code[at + call.len()..].split(')').next().unwrap_or("");
                    // A5 is left unconnected on purpose: its noise seeds the random numbers.
                    pins.extend(inner.split(',').take(args).filter_map(label).filter(|p| !(call == "analogRead(" && p == "A5")));
                }
            }
            // The Uno's hardware SPI pins aren't named in the sketch.
            if code.starts_with("SPI.begin") && board == Board::Uno {
                pins.extend(["11", "12", "13"].map(String::from));
            }
        }
        pins
    }

    #[test]
    fn guides_use_the_same_pins_as_the_sketches() {
        let mut checked = 0;
        for f in catalog::all() {
            let How::Sketch { files, .. } = f.how else { continue };
            let Some(g) = guide_for(f) else { continue };
            for b in f.boards {
                let Some(l) = g.layout(*b) else { continue };
                let in_guide: BTreeSet<String> = l
                    .wires
                    .iter()
                    .filter_map(|w| match w.from {
                        Start::Board(p) if !is_power(p) => Some(p.to_string()),
                        _ => None,
                    })
                    .collect();
                // The sketch and its own headers; the board's light is built in, not wired.
                let source: String = files.iter().filter(|s| (s.path.ends_with(".ino") || s.path.ends_with(".h")) && !s.path.ends_with("board_light.h")).map(|s| s.body).collect::<Vec<_>>().join("\n");
                assert_eq!(in_guide, pins_in(&source, *b), "{} on {b:?}: the guide (left) and the sketch (right) disagree", f.id);
                checked += 1;
            }
        }
        assert!(checked >= 16, "only {checked} checked");
    }

    #[test]
    fn the_pin_reader_follows_the_chip_branches() {
        let src = "#if defined(CONFIG_IDF_TARGET_ESP32S3)\nconst int BUZZER = 18;\n#else\nconst int BUZZER = 25;\n#endif\n#define LED_PIN 4\n";
        assert_eq!(pins_in(src, Board::Esp32S3), ["GPIO18", "GPIO4"].map(String::from).into());
        assert_eq!(pins_in(src, Board::Esp32), ["GPIO25", "GPIO4"].map(String::from).into());
    }
}
