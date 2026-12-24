//! What touching the screen does, and what's drawn over the room: the privacy screen, the help,
//! and the small label saying which view this is.

use crate::touch::Gesture;
use fb_core::render::{Canvas, Rgb};
use fb_core::room::{self, Preset, Room, View};

const DARK: Rgb = [0.02, 0.02, 0.05];
const PAPER: Rgb = [0.90, 0.92, 0.96];
const DIM: Rgb = [0.55, 0.60, 0.75];
const ACCENT: Rgb = [0.0, 0.80, 1.0];
const BUTTON: Rgb = [0.05, 0.30, 0.55];

/// What a tap means, by where it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    TurnLeft,
    TurnRight,
    /// Flat plan, 3D, walk-through, and round again.
    NextView,
    Nothing,
}

/// The top fifth changes the view; the left and right edges (below it) turn it.
pub fn tap_action(x: f32, y: f32, w: f32, h: f32) -> Action {
    if y < h * 0.2 {
        Action::NextView
    } else if x < w * 0.18 {
        Action::TurnLeft
    } else if x > w * 0.82 {
        Action::TurnRight
    } else {
        Action::Nothing
    }
}

/// The "I agree" button on the privacy screen: left, top, right, bottom.
pub fn agree_button(w: f32, h: f32) -> (f32, f32, f32, f32) {
    (w / 2.0 - 100.0, h - 58.0, w / 2.0 + 100.0, h - 10.0)
}

pub struct Ui {
    pub view: View,
    /// The last orbit view, to return to from plan or walk.
    orbit: View,
    pub help: bool,
    /// Set once the privacy screen has been agreed to. Nothing is sensed before that.
    pub agreed: bool,
}

impl Ui {
    pub fn new(room: &Room, agreed: bool) -> Ui {
        let orbit = room::preset(room, Preset::Corner);
        Ui { view: orbit, orbit, help: false, agreed }
    }

    pub fn view_name(&self) -> &'static str {
        match self.view {
            View::Plan => "FLAT",
            View::Orbit { .. } => "3D",
            View::Walk { .. } => "WALK",
        }
    }

    pub fn handle(&mut self, g: Gesture, room: &Room, w: f32, h: f32) {
        if !self.agreed {
            if let Gesture::Tap { x, y } = g {
                let (l, t, r, b) = agree_button(w, h);
                self.agreed = x >= l && x <= r && y >= t && y <= b;
            }
            return;
        }
        if self.help {
            if matches!(g, Gesture::Tap { .. }) {
                self.help = false;
            }
            return;
        }
        match g {
            Gesture::LongPress => self.help = true,
            Gesture::DragStart => {}
            Gesture::Tap { x, y } => match tap_action(x, y, w, h) {
                Action::TurnLeft => self.turn(-1.0),
                Action::TurnRight => self.turn(1.0),
                Action::NextView => {
                    self.view = match self.view {
                        View::Plan => self.orbit,
                        View::Orbit { .. } => room::walk_start(room),
                        View::Walk { .. } => View::Plan,
                    };
                }
                Action::Nothing => {}
            },
            Gesture::Drag { dx, dy } => match self.view {
                View::Plan => {}
                View::Orbit { .. } => {
                    self.view = self.view.turn(-dx * 0.01, dy * 0.01);
                    self.orbit = self.view;
                }
                // Sideways looks around; up and down walks forward and back.
                View::Walk { .. } => self.view = self.view.turn(dx * 0.008, 0.0).step(room, (-dy * 0.012).clamp(-0.3, 0.3), 0.0),
            },
        }
    }

    fn turn(&mut self, way: f32) {
        use std::f32::consts::FRAC_PI_4;
        match self.view {
            View::Walk { .. } => self.view = self.view.turn(way * FRAC_PI_4 / 2.0, 0.0),
            // A flat plan can't be turned: show the room from the side instead.
            View::Plan | View::Orbit { .. } => {
                self.orbit = self.orbit.turn(way * FRAC_PI_4, 0.0);
                self.view = self.orbit;
            }
        }
    }
}

fn rect(cv: &mut Canvas, l: f32, t: f32, r: f32, b: f32, c: Rgb, a: f32) {
    cv.fill_poly(&[(l, t), (r, t), (r, b), (l, b)], c, a);
}

/// Words into lines of at most `max` characters.
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= max => {
                line.push(' ');
                line.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

/// Draws paragraphs in the big font from `y` down.
fn paragraphs(cv: &mut Canvas, mut y: f32, items: &[(&str, Rgb)]) {
    let max = cv.w.saturating_sub(16) / 16;
    for (text, colour) in items {
        for line in wrap(text, max.max(8)) {
            cv.text(8.0, y, &line, 2, *colour);
            y += 19.0;
        }
        y += 5.0;
    }
}

#[allow(clippy::cast_precision_loss)]
pub fn draw_privacy(cv: &mut Canvas, have_touch: bool) {
    cv.clear(DARK);
    paragraphs(
        cv,
        8.0,
        &[
            ("This senses people through walls. That is personal information.", PAPER),
            ("Only use it in your own space, with everyone's agreement.", ACCENT),
            ("Never use it to watch or check up on anyone. That can be a crime.", PAPER),
            ("Estimates, not proof. Not a rescue device.", DIM),
        ],
    );
    let (w, h) = (cv.w as f32, cv.h as f32);
    if have_touch {
        let (l, t, r, b) = agree_button(w, h);
        rect(cv, l, t, r, b, BUTTON, 1.0);
        cv.text(w / 2.0 - Canvas::text_width("I agree", 3) / 2.0, t + 12.0, "I agree", 3, PAPER);
    } else {
        cv.text(8.0, h - 30.0, "No touch panel found: see README", 1, DIM);
        cv.text(8.0, h - 16.0, "(privacy_accepted in the settings)", 1, DIM);
    }
}

pub fn draw_help(cv: &mut Canvas) {
    cv.clear(DARK);
    paragraphs(
        cv,
        8.0,
        &[
            ("Tap the top: flat, 3D, walk", ACCENT),
            ("Tap left or right edge: turn", PAPER),
            ("3D: drag to look around", PAPER),
            ("Walk: drag up/down to move, sideways to look", PAPER),
            ("A line from a sensor shows where it points", PAPER),
            ("Own space only, with everyone's agreement. Not a rescue device.", DIM),
            ("Tap to close", ACCENT),
        ],
    );
}

/// The view's name at the bottom, and a ring where the finger is (which also shows whether the
/// touch settings are right).
#[allow(clippy::cast_precision_loss)]
pub fn draw_chrome(cv: &mut Canvas, view_name: &str, finger: Option<(f32, f32)>) {
    let label = format!("{view_name}  hold: help");
    let w = Canvas::text_width(&label, 1);
    cv.tag(cv.w as f32 / 2.0 - w / 2.0, cv.h as f32 - 14.0, &label, DIM);
    if let Some((x, y)) = finger {
        cv.disc(x, y, 12.0, ACCENT, 0.25);
        cv.disc(x, y, 3.0, ACCENT, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        Room { width: 6.0, depth: 5.0, ..Room::default() }
    }

    fn tap(x: f32, y: f32) -> Gesture {
        Gesture::Tap { x, y }
    }

    #[test]
    fn screen_zones_map_to_actions() {
        assert_eq!(tap_action(240.0, 10.0, 480.0, 320.0), Action::NextView);
        assert_eq!(tap_action(5.0, 10.0, 480.0, 320.0), Action::NextView, "the top wins in the corners");
        assert_eq!(tap_action(20.0, 160.0, 480.0, 320.0), Action::TurnLeft);
        assert_eq!(tap_action(460.0, 160.0, 480.0, 320.0), Action::TurnRight);
        assert_eq!(tap_action(240.0, 160.0, 480.0, 320.0), Action::Nothing);
    }

    #[test]
    fn nothing_happens_until_agreed() {
        let r = room();
        let mut ui = Ui::new(&r, false);
        ui.handle(Gesture::LongPress, &r, 480.0, 320.0);
        ui.handle(tap(240.0, 10.0), &r, 480.0, 320.0);
        assert!(!ui.agreed && !ui.help && ui.view_name() == "3D");
        ui.handle(tap(240.0, 290.0), &r, 480.0, 320.0);
        assert!(ui.agreed);
    }

    #[test]
    fn taps_cycle_views_turn_and_close_help() {
        let r = room();
        let mut ui = Ui::new(&r, true);
        let start = ui.view;
        ui.handle(tap(10.0, 160.0), &r, 480.0, 320.0);
        assert_ne!(ui.view, start);
        ui.handle(tap(470.0, 160.0), &r, 480.0, 320.0);
        ui.handle(Gesture::Drag { dx: 30.0, dy: 0.0 }, &r, 480.0, 320.0);
        let orbit = ui.view;
        for want in ["WALK", "FLAT", "3D"] {
            ui.handle(tap(240.0, 10.0), &r, 480.0, 320.0);
            assert_eq!(ui.view_name(), want);
        }
        assert_eq!(ui.view, orbit, "3D comes back as it was left");
        ui.handle(Gesture::LongPress, &r, 480.0, 320.0);
        assert!(ui.help);
        ui.handle(tap(240.0, 10.0), &r, 480.0, 320.0);
        assert!(!ui.help && ui.view_name() == "3D", "the closing tap does nothing else");
    }

    #[test]
    fn dragging_walks_and_looks() {
        let r = room();
        let mut ui = Ui::new(&r, true);
        ui.handle(tap(240.0, 10.0), &r, 480.0, 320.0);
        let View::Walk { z, yaw, .. } = ui.view else { panic!("walk") };
        ui.handle(Gesture::Drag { dx: 0.0, dy: -20.0 }, &r, 480.0, 320.0);
        let View::Walk { z: z2, .. } = ui.view else { panic!("walk") };
        assert!(z2 > z);
        ui.handle(Gesture::Drag { dx: 20.0, dy: 0.0 }, &r, 480.0, 320.0);
        let View::Walk { yaw: yaw2, .. } = ui.view else { panic!("walk") };
        assert!(yaw2 > yaw);
    }

    #[test]
    fn screens_of_text_fit_and_draw() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        for (w, h) in [(480, 320), (320, 480)] {
            let mut cv = Canvas::new(w, h);
            draw_privacy(&mut cv, true);
            draw_help(&mut cv);
            draw_chrome(&mut cv, "3D", Some((10.0, 10.0)));
        }
    }
}
