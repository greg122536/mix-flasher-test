//! Simple drawings of each board (SVG) showing where the cable goes and which button to press,
//! with the part that matters picked out in yellow. Plain illustrations, not photos or logos;
//! the same pictures are used in the app, on the Raspberry Pi and in the written guides.

use crate::connect::{Board, Highlight};
use std::fmt::Write as _;

const W: f32 = 460.0;
const H: f32 = 320.0;
const YELLOW: &str = "#ffd21e";
/// Where the laptop sits (left edge x, bottom y).
const LAPTOP: (f32, f32) = (370.0, 250.0);
/// The cable's last turn, clear of every board.
const TURN_X: f32 = 330.0;

struct Svg(String);

#[allow(clippy::too_many_arguments)]
impl Svg {
    fn new() -> Svg {
        let mut s = String::new();
        let _ = write!(
            s,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" font-family="sans-serif">"##
        );
        let _ = write!(s, r##"<rect width="{W}" height="{H}" rx="14" fill="#14162a"/>"##);
        Svg(s)
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: &str, stroke: &str) {
        let _ = write!(self.0, r##"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{fill}" stroke="{stroke}" stroke-width="1.5"/>"##);
    }
    fn circle(&mut self, x: f32, y: f32, r: f32, fill: &str) {
        let _ = write!(self.0, r##"<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}"/>"##);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, fill: &str, anchor: &str, t: &str) {
        let t = t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let _ = write!(self.0, r##"<text x="{x}" y="{y}" font-size="{size}" fill="{fill}" text-anchor="{anchor}">{t}</text>"##);
    }
    fn path(&mut self, d: &str, stroke: &str, width: f32) {
        let _ = write!(self.0, r##"<path d="{d}" fill="none" stroke="{stroke}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>"##);
    }
    /// A yellow ring round something that matters, with a short caption.
    fn mark(&mut self, x: f32, y: f32, w: f32, h: f32, caption: &str, cap_x: f32, cap_y: f32) {
        let _ = write!(
            self.0,
            r##"<rect x="{}" y="{}" width="{}" height="{}" rx="8" fill="{YELLOW}" fill-opacity="0.15" stroke="{YELLOW}" stroke-width="3"/>"##,
            x - 5.0,
            y - 5.0,
            w + 10.0,
            h + 10.0
        );
        self.path(&format!("M{cap_x},{} L{},{}", cap_y - 4.0, x + w / 2.0, y + h / 2.0), YELLOW, 2.0);
        let width = caption.chars().count() as f32 * 7.2 + 14.0;
        self.rect(cap_x - width / 2.0, cap_y - 16.0, width, 22.0, 6.0, YELLOW, YELLOW);
        self.text(cap_x, cap_y, 13.0, "#14162a", "middle", caption);
    }
    /// A row of header pins.
    fn pins(&mut self, x: f32, y: f32, n: usize, dx: f32, dy: f32) {
        for i in 0..n {
            #[allow(clippy::cast_precision_loss)]
            let k = i as f32;
            self.rect(x + dx * k - 3.0, y + dy * k - 3.0, 6.0, 6.0, 1.0, "#1b1b1b", "#c9a227");
        }
    }
    /// A button: dark base, round cap, label above or below it.
    fn button(&mut self, x: f32, y: f32, label: &str, cap: &str, above: bool) {
        self.rect(x - 9.0, y - 9.0, 18.0, 18.0, 2.0, "#2a2a2a", "#555");
        self.circle(x, y, 5.5, cap);
        self.text(x, if above { y - 13.0 } else { y + 22.0 }, 10.0, "#e8e8e8", "middle", label);
    }
    /// The cable along `route` (from the board's port) to the computer, drawn last-but-one.
    fn cable(&mut self, route: &[(f32, f32)], highlight: bool) {
        let mut d = String::new();
        for (i, (x, y)) in route.iter().enumerate() {
            let _ = write!(d, "{}{x},{y} ", if i == 0 { "M" } else { "L" });
        }
        let _ = write!(d, "L{},{}", LAPTOP.0 - 4.0, LAPTOP.1 - 25.0);
        self.path(&d, "#0d0e1a", 9.0);
        self.path(&d, if highlight { YELLOW } else { "#8a8fa8" }, 5.0);
        let (lx, ly) = LAPTOP;
        self.rect(lx - 4.0, ly - 52.0, 82.0, 54.0, 5.0, "#3a3f5c", "#8a8fa8");
        self.rect(lx + 2.0, ly - 46.0, 70.0, 40.0, 2.0, "#5a8dee", "#5a8dee");
        self.path(&format!("M{},{} L{},{}", lx - 12.0, ly + 6.0, lx + 86.0, ly + 6.0), "#8a8fa8", 5.0);
        self.text(lx + 37.0, ly + 26.0, 11.0, "#c8cbe0", "middle", "this computer");
    }
    fn finish(mut self, title: &str) -> String {
        self.text(16.0, 26.0, 15.0, "#e8eaf6", "start", title);
        self.0.push_str("</svg>");
        self.0
    }
}

/// The picture for `board`, with `highlight` picked out.
#[must_use]
pub fn board_svg(board: Board, highlight: Highlight) -> String {
    let mut s = Svg::new();
    let hl = highlight;
    match board {
        Board::Esp32 => {
            // ESP32-DevKitC: module (antenna) at the top, Micro-USB at the bottom, EN on its left, BOOT on its right.
            let (x, y, w, h) = (150.0, 40.0, 110.0, 230.0);
            s.rect(x, y, w, h, 6.0, "#1d2f6b", "#3a4c8f");
            s.rect(x + 12.0, y + 8.0, w - 24.0, 92.0, 3.0, "#b9bcc4", "#8d9099");
            s.path(&format!("M{},{} h70 v8 h-62 v8 h62 v8 h-62", x + 20.0, y + 14.0), "#7d8089", 2.0);
            s.pins(x + 8.0, y + 20.0, 19, 0.0, 10.5);
            s.pins(x + w - 8.0, y + 20.0, 19, 0.0, 10.5);
            s.circle(x + 30.0, y + 120.0, 3.5, "#ff3b3b");
            s.rect(x + 38.0, y + h - 14.0, 34.0, 18.0, 3.0, "#c7c9cf", "#8d9099");
            s.button(x + 20.0, y + h - 22.0, "EN", "#d8d8d8", true);
            s.button(x + w - 20.0, y + h - 22.0, "BOOT", "#d8d8d8", true);
            port_marks(&mut s, hl, (x + 38.0, y + h - 14.0, 34.0, 18.0), Some((x + w - 29.0, y + h - 31.0)), Some((x + 11.0, y + h - 31.0)), None);
            s.cable(&route(x + 55.0, y + h + 4.0, 22.0), hl == Highlight::Port);
        }
        Board::Esp32S3 | Board::Esp32C6 | Board::Esp32C5 => {
            // Espressif's DevKitC boards with two ports at the end (antenna end at the top):
            // UART on the left, USB (built-in) on the right. On the S3, BOOT sits by UART and
            // RESET by USB; on the C6 and C5 it's the other way round.
            let (x, y, w, h) = (150.0, 40.0, 110.0, 230.0);
            s.rect(x, y, w, h, 6.0, "#1a1a1a", "#444");
            s.rect(x + 14.0, y + 8.0, w - 28.0, 86.0, 3.0, "#b9bcc4", "#8d9099");
            s.pins(x + 8.0, y + 18.0, 20, 0.0, 10.0);
            s.pins(x + w - 8.0, y + 18.0, 20, 0.0, 10.0);
            s.circle(x + w / 2.0, y + 130.0, 5.0, "#46e08a");
            let (uart, usb) = ((x + 16.0, y + h - 12.0, 30.0, 14.0), (x + w - 46.0, y + h - 12.0, 30.0, 14.0));
            s.rect(uart.0, uart.1, uart.2, uart.3, 5.0, "#c7c9cf", "#8d9099");
            s.rect(usb.0, usb.1, usb.2, usb.3, 5.0, "#c7c9cf", "#8d9099");
            s.text(x + 31.0, y + h - 18.0, 10.0, "#e8e8e8", "middle", "UART");
            s.text(x + w - 31.0, y + h - 18.0, 10.0, "#e8e8e8", "middle", "USB");
            let (left, right) = ((x + 31.0, y + h - 52.0), (x + w - 31.0, y + h - 52.0));
            let (boot, reset) = if board == Board::Esp32S3 { (left, right) } else { (right, left) };
            s.button(boot.0, boot.1, "BOOT", "#d8d8d8", true);
            s.button(reset.0, reset.1, "RST", "#d8d8d8", true);
            port_marks(&mut s, hl, uart, Some((boot.0 - 9.0, boot.1 - 9.0)), Some((reset.0 - 9.0, reset.1 - 9.0)), None);
            s.cable(&route(x + 31.0, y + h + 2.0, 22.0), hl == Highlight::Port);
        }
        Board::Esp32C3 => {
            // ESP32-C3-DevKitM-1: one Micro-USB at the end, BOOT on the left, RESET on the right.
            let (x, y, w, h) = (165.0, 70.0, 90.0, 150.0);
            s.rect(x, y, w, h, 6.0, "#1a1a1a", "#444");
            s.rect(x + 14.0, y + 10.0, w - 28.0, 50.0, 3.0, "#b9bcc4", "#8d9099");
            s.pins(x + 8.0, y + 16.0, 12, 0.0, 10.0);
            s.pins(x + w - 8.0, y + 16.0, 12, 0.0, 10.0);
            let port = (x + w / 2.0 - 13.0, y + h - 10.0, 26.0, 12.0);
            s.rect(port.0, port.1, port.2, port.3, 3.0, "#c7c9cf", "#8d9099");
            s.button(x + 24.0, y + h - 32.0, "BOOT", "#d8d8d8", true);
            s.button(x + w - 24.0, y + h - 32.0, "RST", "#d8d8d8", true);
            port_marks(&mut s, hl, port, Some((x + 15.0, y + h - 41.0)), Some((x + w - 33.0, y + h - 41.0)), None);
            s.cable(&route(x + w / 2.0, y + h + 2.0, 24.0), hl == Highlight::Port);
        }
        Board::Pico | Board::Pico2 => {
            // USB at the top end, BOOTSEL just below it.
            let (x, y, w, h) = (170.0, 70.0, 84.0, 210.0);
            s.rect(x, y, w, h, 4.0, "#1f7a3a", "#2fa352");
            s.pins(x + 7.0, y + 14.0, 20, 0.0, 10.0);
            s.pins(x + w - 7.0, y + 14.0, 20, 0.0, 10.0);
            s.rect(x + 27.0, y + 110.0, 30.0, 30.0, 2.0, "#222", "#444");
            s.rect(x + w / 2.0 - 14.0, y - 6.0, 28.0, 16.0, 2.0, "#c7c9cf", "#8d9099");
            s.rect(x + 26.0, y + 40.0, 16.0, 16.0, 2.0, "#ddd", "#aaa");
            s.text(x + 34.0, y + 72.0, 10.0, "#e8e8e8", "middle", "BOOTSEL");
            s.circle(x + w - 22.0, y + 30.0, 3.5, "#46e08a");
            port_marks(&mut s, hl, (x + w / 2.0 - 14.0, y - 6.0, 28.0, 16.0), None, None, Some((x + 26.0, y + 40.0, 16.0, 16.0)));
            s.cable(&route(x + w / 2.0, y - 6.0, -22.0), hl == Highlight::Port);
        }
        Board::Uno => {
            // Wide board, USB-B and power jack on the left edge.
            let (x, y, w, h) = (46.0, 66.0, 250.0, 170.0);
            s.rect(x, y, w, h, 8.0, "#0f5f8a", "#2a87b8");
            s.rect(x - 14.0, y + 18.0, 46.0, 40.0, 3.0, "#c7c9cf", "#8d9099");
            s.text(x + 9.0, y + 72.0, 10.0, "#e8e8e8", "middle", "USB");
            s.rect(x - 14.0, y + 120.0, 40.0, 34.0, 3.0, "#222", "#444");
            s.text(x + 6.0, y + 168.0, 10.0, "#e8e8e8", "middle", "power");
            s.pins(x + 90.0, y + 12.0, 18, 8.5, 0.0);
            s.pins(x + 110.0, y + h - 12.0, 14, 8.5, 0.0);
            s.rect(x + 110.0, y + 95.0, 110.0, 26.0, 2.0, "#222", "#444");
            s.button(x + 62.0, y + 30.0, "RESET", "#d33", false);
            s.circle(x + 200.0, y + 45.0, 3.5, "#46e08a");
            s.text(x + 200.0, y + 60.0, 9.0, "#e8e8e8", "middle", "ON");
            let reset = matches!(hl, Highlight::Reset);
            if reset {
                s.mark(x + 53.0, y + 21.0, 18.0, 18.0, "press RESET", x + 170.0, y - 14.0);
            }
            if hl == Highlight::Port {
                s.mark(x - 14.0, y + 18.0, 46.0, 40.0, "plug in here", x + 150.0, y - 14.0);
            }
            // Cable leaves the left, goes under the board to the computer.
            s.cable(&[(x - 14.0, y + 38.0), (x - 28.0, y + 38.0), (x - 28.0, y + h + 22.0), (TURN_X, y + h + 22.0), (TURN_X, LAPTOP.1 - 25.0)], hl == Highlight::Port);
        }
        Board::FlipperZero => {
            // Screen on the left, round D-pad and BACK button on the right,
            // USB-C in the right-hand end next to BACK.
            let (x, y, w, h) = (40.0, 90.0, 250.0, 120.0);
            s.0.push_str(&format!(r##"<path d="M{},{} h{} l20,30 v{} l-20,30 h-{} l-30,-30 v-{} z" fill="#eeeeee" stroke="#bbbbbb" stroke-width="2"/>"##, x + 30.0, y, w - 50.0, h - 60.0, w - 50.0, h - 60.0));
            s.rect(x + 40.0, y + 22.0, 100.0, 62.0, 6.0, "#333", "#222");
            s.rect(x + 47.0, y + 29.0, 86.0, 48.0, 3.0, "#f59a3a", "#c97a2a");
            s.circle(x + 180.0, y + 52.0, 28.0, "#f26b1d");
            s.circle(x + 180.0, y + 52.0, 10.0, "#ff8a3d");
            s.circle(x + 222.0, y + 82.0, 10.0, "#f26b1d");
            s.text(x + 222.0, y + 104.0, 9.0, "#555", "middle", "BACK");
            s.text(x + 90.0, y + 104.0, 13.0, "#f26b1d", "middle", "FLIPPER");
            let port = (x + w - 2.0, y + 44.0, 10.0, 24.0);
            s.rect(port.0, port.1, port.2, port.3, 3.0, "#c7c9cf", "#8d9099");
            if hl == Highlight::Port {
                s.mark(port.0, port.1, port.2, port.3, "plug in here", x + 210.0, y - 40.0);
            }
            s.cable(&[(port.0 + 10.0, y + 56.0), (TURN_X, y + 56.0), (TURN_X, LAPTOP.1 - 25.0)], hl == Highlight::Port);
        }
    }
    s.finish(board.name())
}

/// A cable route: out of the port in a direction, across to the turn, then to the laptop.
fn route(x: f32, y: f32, dy: f32) -> Vec<(f32, f32)> {
    vec![(x, y), (x, y + dy), (TURN_X, y + dy), (TURN_X, LAPTOP.1 - 25.0)]
}

/// Where a button's caption goes: on the same side of the picture as the button.
fn side(x: f32) -> f32 {
    if x < 205.0 { 70.0 } else { 380.0 }
}

/// The yellow marks for the ESP32 and Pico layouts.
fn port_marks(
    s: &mut Svg,
    hl: Highlight,
    port: (f32, f32, f32, f32),
    boot: Option<(f32, f32)>,
    reset: Option<(f32, f32)>,
    bootsel: Option<(f32, f32, f32, f32)>,
) {
    match hl {
        Highlight::Port => s.mark(port.0, port.1, port.2, port.3, "plug in here", 80.0, port.1 + 10.0),
        Highlight::Boot => {
            if let Some((x, y)) = boot {
                s.mark(x, y, 18.0, 18.0, "hold BOOT", side(x), (y - 30.0).min(150.0));
            }
        }
        Highlight::Reset => {
            if let Some((x, y)) = reset {
                s.mark(x, y, 18.0, 18.0, "tap RESET", side(x), (y - 30.0).min(150.0));
            }
        }
        Highlight::BootAndReset => {
            if let Some((x, y)) = boot {
                s.mark(x, y, 18.0, 18.0, "1. hold BOOT", side(x), (y - 30.0).min(150.0));
            }
            if let Some((x, y)) = reset {
                s.mark(x, y, 18.0, 18.0, "2. tap RESET", side(x), (y - 30.0).min(150.0));
            }
        }
        Highlight::Bootsel => {
            if let Some((x, y, w, h)) = bootsel {
                s.mark(x, y, w, h, "hold BOOTSEL", 80.0, y + 20.0);
            }
        }
        Highlight::None => {}
    }
}

/// The 40-pin header drawn with its top-left corner (pin 2) at `x, y`: pin 1 is at the bottom
/// left, odd numbers along the bottom row, the end nearest the SD card.
fn header40(s: &mut Svg, x: f32, y: f32, dx: f32) {
    s.rect(x - 8.0, y - 8.0, dx * 19.0 + 16.0, dx + 16.0, 3.0, "#111", "#555");
    for i in 0..20u8 {
        let px = x + dx * f32::from(i);
        s.circle(px, y, 3.5, "#c9a227");
        s.circle(px, y + dx, 3.5, "#c9a227");
    }
}

/// Which port of the helper goes to the other computer, and where its power comes from.
#[must_use]
pub fn pi_helper_svg(m: &crate::pihelper::Model) -> String {
    let mut s = Svg::new();
    let other = |s: &mut Svg, x: f32, y: f32| {
        s.rect(x, y, 84.0, 52.0, 5.0, "#3a3f5c", "#8a8fa8");
        s.rect(x + 6.0, y + 6.0, 72.0, 36.0, 2.0, "#8d5ade", "#8d5ade");
        s.text(x + 42.0, y + 68.0, 11.0, "#c8cbe0", "middle", "other computer");
    };
    if m.name.starts_with("Pi Zero") {
        s.rect(90.0, 90.0, 260.0, 120.0, 10.0, "#1d6b3a", "#3a8f5c");
        header40(&mut s, 125.0, 102.0, 10.0);
        s.text(125.0, 132.0, 10.0, "#e8e8e8", "start", "pin 1");
        s.rect(84.0, 130.0, 24.0, 40.0, 2.0, "#c7c9cf", "#8d9099");
        s.text(112.0, 155.0, 10.0, "#e8e8e8", "start", "SD card");
        s.rect(124.0, 200.0, 36.0, 16.0, 2.0, "#c7c9cf", "#8d9099");
        s.text(142.0, 195.0, 10.0, "#e8e8e8", "middle", "video");
        for (x, label) in [(240.0, "USB"), (295.0, "PWR")] {
            s.rect(x, 200.0, 30.0, 16.0, 4.0, "#c7c9cf", "#8d9099");
            s.text(x + 15.0, 195.0, 11.0, "#e8e8e8", "middle", label);
        }
        s.path("M255,216 L255,272 L352,272", YELLOW, 5.0);
        s.mark(240.0, 200.0, 30.0, 16.0, "to the other computer", 150.0, 272.0);
        s.path("M310,216 L310,232 L400,232 L400,150", "#8a8fa8", 4.0);
        s.text(400.0, 140.0, 11.0, "#c8cbe0", "middle", "charger (best)");
        other(&mut s, 356.0, 244.0);
    } else if m.name.starts_with("Compute") {
        s.rect(60.0, 70.0, 290.0, 170.0, 8.0, "#1d6b3a", "#3a8f5c");
        header40(&mut s, 130.0, 86.0, 10.0);
        s.text(130.0, 116.0, 10.0, "#e8e8e8", "start", "pin 1 (check the print on your board)");
        s.rect(130.0, 130.0, 150.0, 70.0, 4.0, "#262626", "#666");
        s.text(205.0, 170.0, 12.0, "#ccc", "middle", "CM4 Lite + SD");
        s.rect(200.0, 232.0, 30.0, 14.0, 3.0, "#c7c9cf", "#8d9099");
        s.rect(48.0, 120.0, 24.0, 24.0, 3.0, "#222", "#777");
        s.text(76.0, 136.0, 10.0, "#e8e8e8", "start", "power");
        s.path("M215,246 L215,268 L352,262", YELLOW, 5.0);
        s.mark(200.0, 232.0, 30.0, 14.0, "micro-USB, to the other computer", 130.0, 290.0);
        other(&mut s, 356.0, 220.0);
    } else {
        s.rect(60.0, 60.0, 300.0, 180.0, 10.0, "#1d6b3a", "#3a8f5c");
        header40(&mut s, 95.0, 76.0, 10.0);
        s.text(95.0, 106.0, 10.0, "#e8e8e8", "start", "pin 1");
        // The Pi 4 has its network socket at the top; the Pi 5 at the bottom.
        let (lan, usb) = if m.name == "Pi 5" { (190.0, [72.0, 131.0]) } else { (72.0, [131.0, 190.0]) };
        s.rect(318.0, lan, 50.0, 44.0, 3.0, "#c7c9cf", "#8d9099");
        s.text(343.0, lan + 26.0, 10.0, "#14162a", "middle", "network");
        for y in usb {
            s.rect(318.0, y, 50.0, 44.0, 3.0, "#8d9099", "#666");
            s.text(343.0, y + 26.0, 10.0, "#14162a", "middle", "USB");
        }
        s.rect(92.0, 232.0, 30.0, 14.0, 4.0, "#c7c9cf", "#8d9099");
        s.path("M107,246 L107,296 L352,262", YELLOW, 5.0);
        s.mark(92.0, 232.0, 30.0, 14.0, "USB-C, to the other computer", 200.0, 272.0);
        other(&mut s, 356.0, 246.0);
    }
    s.finish(&format!("{}: where the cable goes", m.name))
}

/// The start button's wiring: between header pin 11 and pin 9, two neighbours on the row of
/// odd numbers.
#[must_use]
pub fn pi_button_svg() -> String {
    let (signal, ground, gpio) = crate::pihelper::BUTTON_PINS;
    let mut s = Svg::new();
    let (x, y, dx) = (40.0, 90.0, 20.0);
    header40(&mut s, x, y, dx);
    s.text(x - 16.0, y + dx + 4.0, 11.0, "#e8e8e8", "end", "1");
    s.text(x - 16.0, y + 4.0, 11.0, "#e8e8e8", "end", "2");
    s.text(x - 8.0, y - 18.0, 11.0, "#c8cbe0", "start", "SD card end");
    // Pin n (odd) sits in column (n - 1) / 2 of the bottom row.
    let at = |pin: u8| x + dx * f32::from((pin - 1) / 2);
    for (pin, colour, label_x) in [(ground, "#8a8fa8", 72.0), (signal, YELLOW, 230.0)] {
        let px = at(pin);
        s.circle(px, y + dx, 7.0, colour);
        let end = if pin == ground { 200.0 } else { 260.0 };
        s.path(&format!("M{px},{} L{px},180 L{end},215", y + dx), colour, 4.0);
        let what = if pin == ground { format!("pin {pin} (ground)") } else { format!("pin {pin} (GPIO{gpio})") };
        s.text(label_x, 170.0, 12.0, colour, "middle", &what);
    }
    s.rect(185.0, 215.0, 90.0, 50.0, 8.0, "#2a2a2a", "#777");
    s.circle(230.0, 240.0, 18.0, "#e0453a");
    s.text(230.0, 285.0, 13.0, "#e8e8e8", "middle", "push button (any that springs back)");
    s.text(230.0, 305.0, 12.0, "#c8cbe0", "middle", "Wire it with the Pi unplugged. No resistor needed.");
    s.finish("Start button: two wires")
}


/// Pictures for the BIOS guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiosPicture {
    /// The CH341A's socket from above, holes numbered, with the multimeter probes on hole 4 (black) and `hole` (red).
    Meter { hole: u8 },
    /// An 8-pin chip from above: the dot marks pin 1, where the clip's red wire goes.
    ChipAndClip,
    /// The clip's ribbon going into the socket: pin 1 (red wire) as the print on the board shows.
    Socket,
}

/// Where hole/pin `n` (1-8) of an 8-pin part sits: 1-4 down the left, 5-8 back up the right.
fn dip_xy(n: u8, x0: f64, y0: f64, dx: f64, dy: f64) -> (f64, f64) {
    if n <= 4 { (x0, y0 + f64::from(n - 1) * dy) } else { (x0 + dx, y0 + f64::from(8 - n) * dy) }
}

#[must_use]
pub fn bios_svg(p: BiosPicture) -> String {
    let mut s = String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" width="560" height="320" viewBox="0 0 560 320" font-family="sans-serif">"##);
    s.push_str(r##"<rect width="560" height="320" fill="#1e1e1e"/>"##);
    let text = |s: &mut String, x: f64, y: f64, size: u32, fill: &str, t: &str| {
        s.push_str(&format!(r##"<text x="{x}" y="{y}" font-size="{size}" fill="{fill}" text-anchor="middle">{t}</text>"##));
    };
    match p {
        BiosPicture::Meter { hole } => {
            // Programmer board with the socket's "25" area.
            s.push_str(r##"<rect x="40" y="60" width="480" height="200" rx="10" fill="#141414" stroke="#444"/>"##);
            s.push_str(r##"<rect x="10" y="130" width="50" height="60" rx="4" fill="#9a9a9a"/>"##);
            text(&mut s, 35.0, 215.0, 13, "#bbb", "USB");
            s.push_str(r##"<rect x="200" y="80" width="200" height="160" rx="6" fill="#2a6f3a" stroke="#5c5"/>"##);
            text(&mut s, 300.0, 100.0, 14, "#dfd", "socket: \u{201c}25\u{201d} area");
            for n in 1..=8u8 {
                let (x, y) = dip_xy(n, 250.0, 125.0, 100.0, 30.0);
                let (fill, r) = if n == hole { ("#ff4d4d", 10.0) } else if n == 4 { ("#222", 10.0) } else { ("#0d0d0d", 7.0) };
                s.push_str(&format!(r##"<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}" stroke="#ccc"/>"##));
                let lx = if n <= 4 { x - 22.0 } else { x + 22.0 };
                text(&mut s, lx, y + 5.0, 14, "#fff", &n.to_string());
            }
            let (hx, hy) = dip_xy(hole, 250.0, 125.0, 100.0, 30.0);
            let (gx, gy) = dip_xy(4, 250.0, 125.0, 100.0, 30.0);
            s.push_str(&format!(r##"<path d="M{hx},{hy} C{},{} 500,20 540,20" stroke="#ff4d4d" stroke-width="4" fill="none"/>"##, hx + 60.0, hy - 80.0));
            s.push_str(&format!(r##"<path d="M{gx},{gy} C{},{} 500,310 540,300" stroke="#bbb" stroke-width="4" fill="none"/>"##, gx - 60.0, gy + 80.0));
            text(&mut s, 120.0, 30.0, 14, "#ff8080", &format!("red probe: hole {hole}"));
            text(&mut s, 130.0, 300.0, 14, "#ddd", "black probe: hole 4 (GND)");
            text(&mut s, 330.0, 52.0, 13, "#aaa", "Plugged into USB, nothing in the socket, meter on DC volts");
        }
        BiosPicture::ChipAndClip => {
            s.push_str(r##"<rect x="200" y="90" width="160" height="140" rx="6" fill="#262626" stroke="#666"/>"##);
            s.push_str(r##"<circle cx="222" cy="112" r="8" fill="#aaa"/>"##);
            text(&mut s, 280.0, 165.0, 15, "#ccc", "25Q64 ...");
            for n in 1..=8u8 {
                let (x, y) = dip_xy(n, 185.0, 110.0, 190.0, 33.0);
                s.push_str(&format!(r##"<rect x="{}" y="{}" width="30" height="12" fill="#c9c9c9"/>"##, x - 15.0, y - 6.0));
                let (lx, ly) = if n == 1 { (x - 30.0, y + 22.0) } else if n <= 4 { (x - 30.0, y + 5.0) } else { (x + 30.0, y + 5.0) };
                text(&mut s, lx, ly, 14, "#fff", &n.to_string());
            }
            s.push_str(r##"<path d="M168,104 C100,90 70,60 20,40" stroke="#ff3b3b" stroke-width="6" fill="none"/>"##);
            text(&mut s, 130.0, 40.0, 15, "#ff8080", "red wire = pin 1, on the dot");
            text(&mut s, 280.0, 280.0, 15, "#eee", "Find the dot (or notch). That corner is pin 1.");
            text(&mut s, 280.0, 302.0, 13, "#aaa", "Squeeze the clip, put it square on the chip, release. Every tooth on a leg.");
        }
        BiosPicture::Socket => {
            s.push_str(r##"<rect x="60" y="60" width="440" height="180" rx="10" fill="#141414" stroke="#444"/>"##);
            s.push_str(r##"<rect x="200" y="80" width="200" height="140" rx="6" fill="#2a6f3a" stroke="#5c5"/>"##);
            s.push_str(r##"<rect x="405" y="90" width="18" height="110" rx="4" fill="#777"/>"##);
            text(&mut s, 455.0, 150.0, 13, "#ccc", "lever");
            s.push_str(r##"<rect x="240" y="110" width="120" height="90" rx="4" fill="#333" stroke="#999"/>"##);
            s.push_str(r##"<circle cx="252" cy="122" r="6" fill="#ff3b3b"/>"##);
            text(&mut s, 300.0, 165.0, 13, "#ddd", "clip's adapter");
            s.push_str(r##"<path d="M252,122 C220,60 120,40 40,40" stroke="#ff3b3b" stroke-width="6" fill="none"/>"##);
            text(&mut s, 120.0, 30.0, 14, "#ff8080", "red wire = pin 1");
            text(&mut s, 280.0, 272.0, 15, "#eee", "Into the \u{201c}25\u{201d} area, pin 1 where the print on your board shows it.");
            text(&mut s, 280.0, 295.0, 13, "#aaa", "Close the lever. The programmer stays unplugged from USB until the clip is on.");
        }
    }
    s.push_str("</svg>");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_board_and_highlight_makes_a_complete_picture() {
        for b in Board::ALL {
            for h in [Highlight::None, Highlight::Port, Highlight::Boot, Highlight::Reset, Highlight::BootAndReset, Highlight::Bootsel] {
                let svg = board_svg(b, h);
                assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"), "{b:?} {h:?}");
                assert_eq!(svg.matches("<svg").count(), 1);
                assert!(!svg.contains("NaN"), "{b:?} {h:?}");
            }
            assert!(board_svg(b, Highlight::Port).contains("plug in here"), "{b:?} shows the port");
        }
        assert!(board_svg(Board::Esp32S3, Highlight::BootAndReset).contains("hold BOOT"));
        assert!(board_svg(Board::Pico, Highlight::Bootsel).contains("BOOTSEL"));
        assert!(board_svg(Board::Uno, Highlight::Reset).contains("press RESET"));
    }

    #[test]
    fn pi_pictures_are_complete() {
        for m in crate::pihelper::MODELS {
            let svg = pi_helper_svg(m);
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>") && svg.contains("to the other computer"), "{}", m.name);
        }
        let b = pi_button_svg();
        assert!(b.contains("pin 9 (ground)") && b.contains("pin 11 (GPIO17)") && b.ends_with("</svg>"));
    }

    #[test]
    fn titles_are_escaped() {
        assert!(!board_svg(Board::Uno, Highlight::None).contains("& "), "ampersands must be escaped");
    }
}
