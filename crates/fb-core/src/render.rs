//! Draws the room view into a plain pixel buffer, with no GPU and no GUI toolkit, so the desktop
//! window and the Raspberry Pi's small screen show exactly the same picture from the same code.

use crate::locate::DeviceKind;
use crate::room::{self, camera, clip_near, Camera, Door, Room, View, V3};

/// An RGBA picture, 0xAARRGGBB per pixel.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

pub type Rgb = [f32; 3];

fn pack(c: Rgb) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    0xFF00_0000 | (ch(c[0]) << 16) | (ch(c[1]) << 8) | ch(c[2])
}

fn blend(dst: u32, c: Rgb, a: f32) -> u32 {
    if a >= 0.999 {
        return pack(c);
    }
    #[allow(clippy::cast_precision_loss)]
    let get = |shift: u32| ((dst >> shift) & 0xFF) as f32 / 255.0;
    let mix = |d: f32, s: f32| d * (1.0 - a) + s * a;
    pack([mix(get(16), c[0]), mix(get(8), c[1]), mix(get(0), c[2])])
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![0xFF00_0000; w * h] }
    }

    pub fn clear(&mut self, c: Rgb) {
        let p = pack(c);
        self.px.fill(p);
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, clippy::cast_possible_wrap)]
    pub fn fill_poly(&mut self, pts: &[(f32, f32)], c: Rgb, a: f32) {
        if pts.len() < 3 || pts.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
            return;
        }
        let ymin = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).max(0.0);
        let ymax = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).min(self.h as f32 - 1.0);
        if ymin > ymax {
            return;
        }
        let mut xs: Vec<f32> = Vec::with_capacity(8);
        for y in (ymin.floor() as i64)..=(ymax.ceil() as i64) {
            if y < 0 || y >= self.h as i64 {
                continue;
            }
            let sy = y as f32 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let (a0, b0) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a0.1 <= sy && b0.1 > sy) || (b0.1 <= sy && a0.1 > sy) {
                    xs.push(a0.0 + (sy - a0.1) / (b0.1 - a0.1) * (b0.0 - a0.0));
                }
            }
            xs.sort_by(f32::total_cmp);
            for pair in xs.as_chunks::<2>().0 {
                let x0 = (pair[0] + 0.5).max(0.0) as usize;
                let x1 = ((pair[1] + 0.5).max(0.0) as usize).min(self.w);
                let row = y as usize * self.w;
                for x in x0..x1 {
                    self.px[row + x] = blend(self.px[row + x], c, a);
                }
            }
        }
    }

    /// A line of the given width (pixels).
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgb) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-3 || !len.is_finite() {
            return;
        }
        let (nx, ny) = (-dy / len * width / 2.0, dx / len * width / 2.0);
        self.fill_poly(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], c, 1.0);
    }

    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, a: f32) {
        let n = 24;
        #[allow(clippy::cast_precision_loss)]
        let pts: Vec<(f32, f32)> = (0..n).map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            (cx + r * t.cos(), cy + r * t.sin())
        }).collect();
        self.fill_poly(&pts, c, a);
    }

    /// Text in the 8x8 font, scaled by a whole number. Non-ASCII characters show as '?'.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)]
    pub fn text(&mut self, x: f32, y: f32, s: &str, scale: usize, c: Rgb) {
        let p = pack(c);
        let scale = scale.max(1);
        for (i, ch) in s.chars().enumerate() {
            let code = if ch.is_ascii() && !ch.is_ascii_control() { ch as usize } else { b'?' as usize };
            let glyph = font8x8::legacy::BASIC_LEGACY[code];
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) == 0 {
                        continue;
                    }
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = x as i64 + ((i * 8 + col) * scale + sx) as i64;
                            let py = y as i64 + (row * scale + sy) as i64;
                            if px >= 0 && py >= 0 && (px as usize) < self.w && (py as usize) < self.h {
                                self.px[py as usize * self.w + px as usize] = p;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Width of `s` in pixels at `scale`.
    pub fn text_width(s: &str, scale: usize) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let w = (s.chars().count() * 8 * scale.max(1)) as f32;
        w
    }
}

/// What's live in the room right now.
#[derive(Debug, Clone, Default)]
pub struct Live {
    /// Everyone sensed, with where they probably are and their readings.
    pub people: Vec<PersonView>,
    pub motion: f32,
    /// Located devices: position, uncertainty, kind, label.
    pub devices: Vec<(f32, f32, f32, DeviceKind, String)>,
    /// Node ids heard from recently (others are drawn dimmed).
    pub live_nodes: Vec<u8>,
    /// Shown in the corner: "DEMO", "No sensors" and the like.
    pub banner: Option<String>,
    /// Rescue search results by node: a coloured ring round each sensor.
    pub checks: Vec<(u8, crate::vitals::Check)>,
    /// Current warnings, newest first.
    pub alerts: Vec<String>,
    /// Where people probably are, from the radio paths (when a router is on the plan).
    pub heat: Option<crate::tomography::Heat>,
    /// Steady hides the body figures and shows just the spot.
    pub detail: crate::tomography::Detail,
    /// Which person is you: the others are labelled with how far away they are, in feet.
    pub me: Option<u32>,
    /// Outdoors: where people repeatedly stop.
    pub places: Vec<crate::learn::Place>,
    /// Outdoors: ground people have walked over (x, z, 0..1 how much).
    pub worn: Vec<(f32, f32, f32)>,
}

/// One person on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PersonView {
    /// Stays with the person while they're tracked: shown as P1, P2...
    pub id: u32,
    pub at: room::Estimate,
    /// 0 when not picked up.
    pub breathing_bpm: f32,
    pub heart_bpm: f32,
}

impl PersonView {
    /// "P1  15/min  hr 72" (what's known).
    pub fn label(&self) -> String {
        let mut s = format!("P{}", self.id);
        if self.breathing_bpm > 0.0 {
            s.push_str(&format!("  {:.0}/min", self.breathing_bpm));
        }
        if self.heart_bpm > 0.0 {
            s.push_str(&format!("  hr {:.0}", self.heart_bpm));
        }
        s
    }
}

// Colours after RuView's own 3D view: deep navy space, a dark floor with a faint blue grid,
// see-through walls with glowing edges, glowing blue sensors and a blue-to-red heat map.
const SKY_IN: Rgb = [0.035, 0.035, 0.085];
const SKY_IN_LOW: Rgb = [0.06, 0.06, 0.14];
const SKY_OUT: Rgb = [0.03, 0.05, 0.10];
const SKY_OUT_LOW: Rgb = [0.07, 0.11, 0.18];
const FLOOR_IN: Rgb = [0.045, 0.045, 0.095];
const FLOOR_OUT: Rgb = [0.09, 0.19, 0.08];
/// Patches of the outdoor ground: thicker grass, thinner grass and bare earth.
const GROUND_PATCHES: [Rgb; 3] = [[0.12, 0.25, 0.10], [0.07, 0.15, 0.07], [0.24, 0.18, 0.10]];
const WORN: Rgb = [0.34, 0.26, 0.15];
const PLACE: Rgb = [0.85, 0.68, 0.40];
const GRID: Rgb = [0.14, 0.14, 0.32];
const GRID_CENTRE: Rgb = [0.15, 0.25, 0.75];
const WALL: Rgb = [0.07, 0.13, 0.30];
const WALL_EDGE: Rgb = [0.25, 0.35, 0.55];
/// Tint mixed into furniture so it sits in the same night-blue world.
const TINT: Rgb = [0.08, 0.12, 0.28];
const PERSON: Rgb = [0.0, 0.80, 1.0];
/// Each person gets their own colour so labels and figures match up.
const PERSON_COLOURS: [Rgb; 8] = [
    PERSON, [1.0, 0.60, 0.10], [0.35, 1.0, 0.55], [1.0, 0.40, 0.75], [0.70, 0.50, 1.0], [1.0, 0.90, 0.30], [0.30, 0.55, 1.0], [1.0, 0.45, 0.40],
];
const ALERT: Rgb = [0.75, 0.15, 0.15];
const NODE: Rgb = [0.0, 0.55, 1.0];
const NODE_DIM: Rgb = [0.25, 0.30, 0.42];
const LINK: Rgb = [0.0, 0.45, 1.0];
const DEVICE: Rgb = [0.95, 0.80, 0.20];
/// Light text on the dark background.
const PAPER: Rgb = [0.90, 0.92, 0.96];
/// Dark background of the flat plan.
const PLAN_BG: Rgb = [0.035, 0.035, 0.085];

/// Depth, screen points, colour, opacity, outline colour (for furniture edges).
type ScreenPoly = (f32, Vec<(f32, f32)>, Rgb, f32, Option<Rgb>);

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

fn lighten(c: Rgb, k: f32) -> Rgb {
    mix(c, [1.0, 1.0, 1.0], k)
}

/// Heat colours as RuView: blue (low) through green to red (high).
pub fn heat_colour(v: f32) -> Rgb {
    hsl(0.6 - v.clamp(0.0, 1.0) * 0.6, 1.0, 0.3 + v.clamp(0.0, 1.0) * 0.3)
}

fn hsl(h: f32, s: f32, l: f32) -> Rgb {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)]
}

impl Canvas {
    /// Top-to-bottom colour fade for the background.
    #[allow(clippy::cast_precision_loss)]
    pub fn gradient(&mut self, top: Rgb, bottom: Rgb) {
        for y in 0..self.h {
            let p = pack(mix(top, bottom, y as f32 / self.h.max(1) as f32));
            self.px[y * self.w..(y + 1) * self.w].fill(p);
        }
    }

    /// A see-through line.
    pub fn line_a(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgb, alpha: f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-3 || !len.is_finite() {
            return;
        }
        let (nx, ny) = (-dy / len * width / 2.0, dx / len * width / 2.0);
        self.fill_poly(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], c, alpha);
    }

    /// A glowing dot: soft halo rings, then a solid centre.
    pub fn glow(&mut self, x: f32, y: f32, r: f32, c: Rgb) {
        self.disc(x, y, r * 3.0, c, 0.06);
        self.disc(x, y, r * 2.0, c, 0.12);
        self.disc(x, y, r * 1.4, c, 0.25);
        self.disc(x, y, r, c, 1.0);
    }

    /// Text on a dark rounded-off strip so it reads over anything.
    pub fn tag(&mut self, x: f32, y: f32, s: &str, c: Rgb) {
        let w = Canvas::text_width(s, 1);
        self.fill_poly(&[(x - 3.0, y - 3.0), (x + w + 3.0, y - 3.0), (x + w + 3.0, y + 11.0), (x - 3.0, y + 11.0)], PLAN_BG, 0.75);
        self.text(x, y, s, 1, c);
    }
}

/// A 3D line segment to the screen, cut at the near plane. None if it's behind you.
fn segment(cam: &Camera, a: V3, b: V3) -> Option<((f32, f32), (f32, f32))> {
    let (mut ca, mut cb) = (cam.to_cam(a), cam.to_cam(b));
    if cam.focal.is_some() {
        if ca.z < room::NEAR && cb.z < room::NEAR {
            return None;
        }
        let cut = |p: V3, q: V3| {
            let t = (room::NEAR - p.z) / (q.z - p.z);
            p.plus(q.minus(p).scale(t))
        };
        if ca.z < room::NEAR {
            ca = cut(ca, cb);
        } else if cb.z < room::NEAR {
            cb = cut(cb, ca);
        }
    }
    Some((cam.to_screen(ca), cam.to_screen(cb)))
}

/// A world-space size (metres) at a point, in pixels.
fn pixels(cam: &Camera, at: V3, metres: f32) -> f32 {
    match cam.focal {
        Some(f) => metres * f / cam.to_cam(at).z.max(room::NEAR),
        None => metres * cam.scale,
    }
}

/// One space of the picture: its plan and what's live in it, placed `at` (x, z) metres.
pub struct Scene<'a> {
    pub room: &'a Room,
    pub live: &'a Live,
    pub at: (f32, f32),
    pub doors: &'a [Door],
    /// Written over the space when several are drawn.
    pub name: Option<&'a str>,
}

/// Draws the whole view: room, people, devices, sensor nodes.
pub fn draw(cv: &mut Canvas, room: &Room, view: View, live: &Live, t: f32) {
    draw_spaces(cv, room, view, &[Scene { room, live, at: (0.0, 0.0), doors: &[], name: None }], t);
}

/// Draws one or more spaces side by side. `frame` is what the camera looks at: the space itself,
/// or a box round all of them.
#[allow(clippy::cast_precision_loss)]
pub fn draw_spaces(cv: &mut Canvas, frame: &Room, view: View, scenes: &[Scene], t: f32) {
    let base = camera(frame, view, cv.w as f32, cv.h as f32);
    let plan = matches!(view, View::Plan);
    let (sky, sky_low) = if plan { (PLAN_BG, PLAN_BG) } else if frame.outdoor { (SKY_OUT, SKY_OUT_LOW) } else { (SKY_IN, SKY_IN_LOW) };
    cv.gradient(sky, sky_low);
    // Moving the camera the other way places each space where it belongs.
    let shifted = |s: &Scene| {
        let mut c = base;
        c.eye = c.eye.minus(V3::new(s.at.0, 0.0, s.at.1));
        c
    };
    // All the floors first, then each space's contents from the farthest to the nearest.
    for s in scenes {
        draw_floor(cv, s, &shifted(s), plan);
    }
    let mut order: Vec<&Scene> = scenes.iter().collect();
    // (How far the eye is from the space's floor; the one you're standing in comes last.)
    let far = |s: &Scene| {
        let e = shifted(s).eye;
        (e.x - e.x.clamp(0.0, s.room.width)).hypot(e.z - e.z.clamp(0.0, s.room.depth))
    };
    order.sort_by(|a, b| far(b).total_cmp(&far(a)));
    for s in order {
        draw_contents(cv, s, &shifted(s), plan, mix(sky, sky_low, 0.5), t);
    }
    let size = frame.width.max(frame.depth);
    let step = grid_step(size);
    let label = if step < 1.0 { "grid 0.5 m".to_string() } else { format!("grid {step:.0} m") };
    cv.tag(10.0, cv.h as f32 - 16.0, &label, lighten(GRID, 0.5));

    // Warnings, bottom right, newest at the bottom.
    for (k, a) in scenes.iter().flat_map(|s| &s.live.alerts).take(4).enumerate() {
        let w = Canvas::text_width(a, 1) + 10.0;
        let y = cv.h as f32 - 30.0 - k as f32 * 16.0;
        let x = cv.w as f32 - w - 6.0;
        cv.fill_poly(&[(x, y - 3.0), (x + w, y - 3.0), (x + w, y + 11.0), (x, y + 11.0)], ALERT, 0.85);
        cv.text(x + 5.0, y, a, 1, PAPER);
    }
    if let Some(b) = scenes.iter().find_map(|s| s.live.banner.as_ref()) {
        let w = Canvas::text_width(b, 2) + 12.0;
        cv.fill_poly(&[(6.0, 6.0), (6.0 + w, 6.0), (6.0 + w, 30.0), (6.0, 30.0)], PLAN_BG, 0.75);
        cv.text(12.0, 10.0, b, 2, PAPER);
    }
}

/// The floor or ground, then everything that lies on it.
fn draw_floor(cv: &mut Canvas, s: &Scene, cam: &Camera, plan: bool) {
    let (room, live) = (s.room, s.live);
    let below = cam.eye.y < 0.0;
    let (w, d) = (room.width, room.depth);
    let floor_colour = if room.outdoor { FLOOR_OUT } else { FLOOR_IN };
    flat_rect(cv, cam, (0.0, 0.0, w, d), 0.0, floor_colour, if below { 0.35 } else { 0.97 });
    if room.outdoor {
        draw_ground(cv, room, cam);
    }
    draw_grid(cv, room, cam);
    for (x, z, k) in &live.worn {
        let h = crate::learn::CELL / 2.0;
        if (0.0..=w).contains(x) && (0.0..=d).contains(z) {
            flat_rect(cv, cam, (x - h, z - h, x + h, z + h), 0.008, WORN, 0.25 + 0.55 * k);
        }
    }
    for p in &live.places {
        ground_ring(cv, cam, p.x, p.z, 0.6, PLACE, 0.18);
        ring_outline(cv, cam, p.x, p.z, 0.6, PLACE);
        if let Some((x, y)) = cam.project(V3::new(p.x, 0.0, p.z)) {
            let text = format!("stops here x{}", p.stops);
            cv.tag(x - Canvas::text_width(&text, 1) / 2.0, y + if plan { 8.0 } else { 4.0 }, &text, PLACE);
        }
    }
    draw_heat(cv, room, cam, live);
    for (i, p) in live.people.iter().enumerate() {
        let colour = PERSON_COLOURS[i % PERSON_COLOURS.len()];
        ground_ring(cv, cam, p.at.x, p.at.z, p.at.radius, colour, if live.detail == crate::tomography::Detail::Steady { 0.12 } else { 0.08 });
        ring_outline(cv, cam, p.at.x, p.at.z, p.at.radius, colour);
    }
    for n in &room.nodes {
        if let Some((_, check)) = live.checks.iter().find(|(id, _)| *id == n.id) {
            ground_ring(cv, cam, n.pos.x, n.pos.z, 0.45, check.colour(), 0.35);
            ring_outline(cv, cam, n.pos.x, n.pos.z, 0.45, check.colour());
        }
    }
}

/// A level rectangle (x0, z0, x1, z1) at height `y`.
fn flat_rect(cv: &mut Canvas, cam: &Camera, r: (f32, f32, f32, f32), y: f32, c: Rgb, a: f32) {
    let pts = [V3::new(r.0, y, r.1), V3::new(r.2, y, r.1), V3::new(r.2, y, r.3), V3::new(r.0, y, r.3)].map(|p| cam.to_cam(p));
    let pts = if cam.focal.is_some() { clip_near(&pts) } else { pts.to_vec() };
    if pts.len() >= 3 {
        cv.fill_poly(&pts.iter().map(|p| cam.to_screen(*p)).collect::<Vec<_>>(), c, a);
    }
}

/// Grass and earth: patches in a fixed, irregular pattern (decoration, not anything sensed).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_ground(cv: &mut Canvas, room: &Room, cam: &Camera) {
    let cell = (room.width.max(room.depth) / 24.0).max(0.75);
    let (cols, rows) = ((room.width / cell).ceil() as u32, (room.depth / cell).ceil() as u32);
    for r in 0..rows {
        for c in 0..cols {
            let mut h = c.wrapping_mul(0x9E37_79B1) ^ r.wrapping_mul(0x85EB_CA6B);
            h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
            h ^= h >> 13;
            let Some(colour) = GROUND_PATCHES.get((h % 6) as usize) else { continue };
            let jitter = |shift: u32| ((h >> shift) & 0xFF) as f32 / 255.0;
            let x = (c as f32 + jitter(8) * 0.5) * cell;
            let z = (r as f32 + jitter(16) * 0.5) * cell;
            let size = cell * (0.4 + jitter(24) * 0.6);
            if x >= room.width || z >= room.depth {
                continue;
            }
            flat_rect(cv, cam, (x, z, (x + size).min(room.width), (z + size).min(room.depth)), 0.002, *colour, 0.8);
        }
    }
}

/// Furniture and walls, sensors, devices and people.
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn draw_contents(cv: &mut Canvas, s: &Scene, cam: &Camera, plan: bool, fog_colour: Rgb, t: f32) {
    let (room, live) = (s.room, s.live);
    let cam = *cam;
    // From above, a tree is its round crown and trunk rather than a box.
    let faces = if plan {
        let mut bare = room.clone();
        bare.items.retain(|i| i.kind != room::Kind::Tree);
        room::faces_with_doors(&bare, s.doors)
    } else {
        room::faces_with_doors(room, s.doors)
    };
    // Distance fog in 3D, as RuView's scene has: far things fade into the night.
    let fog = |c: Rgb, depth: f32| if cam.focal.is_some() { mix(c, fog_colour, 1.0 - (-(depth * 0.03).powi(2)).exp()) } else { c };

    // 2. Furniture and walls, far to near.
    let centre = V3::new(room.width / 2.0, room.height / 2.0, room.depth / 2.0);
    let mut polys: Vec<ScreenPoly> = Vec::new();
    for f in faces.iter().skip(1) {
        if f.room_wall && plan {
            continue;
        }
        let c: Vec<V3> = f.pts.iter().map(|p| cam.to_cam(*p)).collect();
        let c = if cam.focal.is_some() { clip_near(&c) } else { c };
        if c.len() < 3 {
            continue;
        }
        let depth = c.iter().map(|p| p.z).sum::<f32>() / c.len() as f32;
        let screen = c.iter().map(|p| cam.to_screen(*p)).collect();
        if f.room_wall {
            // See-through glass walls; the one between you and the room is fainter still.
            let mid = f.pts.iter().fold(V3::default(), |a, p| a.plus(*p)).scale(0.25);
            let facing = mid.minus(centre).dot(cam.eye.minus(centre)) > 0.0;
            polys.push((depth, screen, WALL, if facing { 0.05 } else { 0.14 }, None));
        } else {
            let col = fog(mix(f.colour, TINT, if room.outdoor { 0.1 } else { 0.35 }), depth);
            polys.push((depth, screen, col, 0.93, Some(lighten(col, 0.35))));
        }
    }
    polys.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, pts, c, a, edge) in &polys {
        cv.fill_poly(pts, *c, *a);
        if let Some(e) = edge {
            for i in 0..pts.len() {
                cv.line_a(pts[i], pts[(i + 1) % pts.len()], 1.0, *e, 0.35);
            }
        }
    }
    // Glowing room edges (floor outline in the plan), broken at doorways.
    if !room.outdoor {
        let (w, d, h) = (room.width, room.depth, if plan { 0.0 } else { room.height });
        let v = V3::new;
        let mut edges = Vec::new();
        for side in 0..4u8 {
            for (p, q) in room::wall_pieces(s.doors, side, if side < 2 { d } else { w }) {
                let point = |along: f32, y: f32| match side {
                    0 => v(0.0, y, along),
                    1 => v(w, y, along),
                    2 => v(along, y, 0.0),
                    _ => v(along, y, d),
                };
                edges.push((point(p, 0.0), point(q, 0.0)));
                if !plan {
                    // The posts: the room's corners and the sides of each doorway.
                    edges.push((point(p, 0.0), point(p, h)));
                    edges.push((point(q, 0.0), point(q, h)));
                }
            }
        }
        if !plan {
            edges.extend([(v(0.0, h, 0.0), v(w, h, 0.0)), (v(w, h, 0.0), v(w, h, d)), (v(w, h, d), v(0.0, h, d)), (v(0.0, h, d), v(0.0, h, 0.0))]);
        }
        for (a, b) in edges {
            if let Some((p, q)) = segment(&cam, a, b) {
                cv.line_a(p, q, 3.0, WALL_EDGE, 0.25);
                cv.line_a(p, q, 1.2, lighten(WALL_EDGE, 0.3), 0.8);
            }
        }
    }
    if plan {
        for it in room.items.iter().filter(|i| i.kind == room::Kind::Tree) {
            if let Some((x, y)) = cam.project(V3::new(it.x, 0.0, it.z)) {
                let r = it.w.min(it.d) / 2.0 * cam.scale;
                cv.disc(x, y, r, it.kind.colour(), 0.75);
                cv.disc(x, y, room::trunk_radius(it) * cam.scale, [0.42, 0.30, 0.20], 1.0);
            }
        }
        for it in room.items.iter().filter(|i| i.kind != room::Kind::Router) {
            if let Some((x, y)) = cam.project(V3::new(it.x, 0.0, it.z)) {
                let name = it.kind.name();
                cv.tag(x - Canvas::text_width(name, 1) / 2.0, y - 4.0, name, lighten(it.kind.colour(), 0.4));
            }
        }
    }

    // 3. Radio paths from the router to each sensor, with a pulse running along each.
    if let Some(router) = room.items.iter().find(|i| i.kind == room::Kind::Router) {
        let r = V3::new(router.x, if plan { 0.0 } else { router.kind.base() + router.h }, router.z);
        for n in &room.nodes {
            let alive = live.live_nodes.contains(&n.id);
            let to = V3::new(n.pos.x, if plan { 0.0 } else { n.pos.y }, n.pos.z);
            if let Some((p, q)) = segment(&cam, r, to) {
                cv.line_a(p, q, 4.0, LINK, if alive { 0.10 } else { 0.04 });
                cv.line_a(p, q, 1.2, LINK, if alive { 0.55 } else { 0.18 });
            }
            if alive {
                let k = (t * 0.6 + f32::from(n.id) * 0.37).fract();
                if let Some((x, y)) = cam.project(r.plus(to.minus(r).scale(k))) {
                    cv.glow(x, y, 2.5, lighten(LINK, 0.3));
                }
            }
        }
        if let Some((x, y)) = cam.project(r) {
            cv.glow(x, y, 6.0, NODE);
            cv.tag(x + 10.0, y - 14.0, "router", lighten(NODE, 0.4));
        }
    }

    // 4. Sensors: glowing markers with the way they face.
    for n in &room.nodes {
        let alive = live.live_nodes.contains(&n.id);
        let c = if alive { NODE } else { NODE_DIM };
        let base = V3::new(n.pos.x, if plan { 0.0 } else { n.pos.y }, n.pos.z);
        let (s, co) = n.heading.to_radians().sin_cos();
        let tip = base.plus(V3::new(s * 0.6, 0.0, co * 0.6));
        if let Some((a, b)) = segment(&cam, base, tip) {
            cv.line_a(a, b, 5.0, c, 0.2);
            cv.line_a(a, b, 2.0, lighten(c, 0.3), 1.0);
        }
        if let Some(a) = cam.project(base) {
            cv.glow(a.0, a.1, 6.0, c);
            cv.tag(a.0 + 10.0, a.1 - 14.0, &format!("N{}", n.id), lighten(c, 0.4));
        }
    }

    // 5. Devices: a marker with its kind.
    for (x, z, r, kind, label) in &live.devices {
        ground_ring(cv, &cam, *x, *z, *r, DEVICE, 0.12);
        if let Some((sx, sy)) = cam.project(V3::new(*x, if plan { 0.0 } else { 1.0 }, *z)) {
            cv.glow(sx, sy, 9.0, DEVICE);
            cv.text(sx - 8.0, sy - 4.0, kind.tag(), 1, [0.08, 0.08, 0.1]);
            cv.tag(sx + 14.0, sy - 4.0, label, DEVICE);
        }
    }

    // 6. People.
    for (i, p) in live.people.iter().enumerate() {
        let colour = PERSON_COLOURS[i % PERSON_COLOURS.len()];
        let feet = V3::new(p.at.x, 0.0, p.at.z);
        let steady = live.detail == crate::tomography::Detail::Steady;
        let label_at = if plan || steady {
            // Just the spot: where they most likely are, and how sure.
            let at = V3::new(p.at.x, if plan { 0.0 } else { 1.0 }, p.at.z);
            let spot = cam.project(at);
            if let Some((x, y)) = spot {
                cv.glow(x, y, 8.0, colour);
            }
            if !plan {
                if let Some((a, b)) = segment(&cam, feet, at) {
                    cv.line_a(a, b, 2.0, colour, 0.6);
                }
            }
            spot.map(|(x, y)| (x, y - 26.0))
        } else {
            draw_body(cv, &cam, feet, colour, live.motion, p, t);
            cam.project(feet.plus(V3::new(0.0, 2.0, 0.0)))
        };
        if let Some((x, y)) = label_at {
            let mut text = p.label();
            if let Some(me) = live.me.and_then(|id| live.people.iter().find(|q| q.id == id)) {
                if me.id == p.id {
                    text.push_str("  (you)");
                } else {
                    text.push_str(&format!("  {}", crate::learn::feet_text(&me.at, &p.at)));
                }
            }
            if steady || plan {
                text.push_str(&format!("  \u{b1}{:.1} m", p.at.radius));
            }
            let w = Canvas::text_width(&text.replace('\u{b1}', "+"), 1);
            cv.tag(x - w / 2.0, y, &text.replace('\u{b1}', "+-"), colour);
        }
    }

    if let Some(name) = s.name {
        if let Some((x, y)) = cam.project(V3::new(room.width / 2.0, if plan { 0.0 } else { room.height.min(3.0) }, if plan { 0.25 } else { room.depth / 2.0 })) {
            cv.tag(x - Canvas::text_width(name, 1) / 2.0, y, name, PAPER);
        }
    }
}

/// A body as RuView draws it: thick glowing limbs, a filled torso, round joints and head.
/// (The pose itself is an animation of the signal levels, not a measured pose.)
fn draw_body(cv: &mut Canvas, cam: &Camera, feet: V3, colour: Rgb, motion: f32, p: &PersonView, t: f32) {
    #[allow(clippy::cast_precision_loss)]
    let pose = crate::ruview::avatar(motion, p.breathing_bpm, t + p.id as f32 * 1.7);
    let world: Vec<V3> = pose.iter().map(|j| feet.plus(V3::new(j[0], j[1], j[2]))).collect();
    let pts: Vec<Option<(f32, f32)>> = world.iter().map(|w| cam.project(*w)).collect();
    // Torso: shoulders and hips.
    if let (Some(a), Some(b), Some(c), Some(d)) = (pts[5], pts[6], pts[12], pts[11]) {
        cv.fill_poly(&[a, b, c, d], colour, 0.35);
    }
    let thickness = |a: usize, b: usize| match (a, b) {
        (5, 6) | (11, 12) | (5, 11) | (6, 12) => 0.06,
        (11, 13) | (12, 14) => 0.045,
        (13, 15) | (14, 16) => 0.035,
        (5, 7) | (6, 8) => 0.032,
        _ => 0.026,
    };
    for (a, b) in crate::ruview::BONES {
        if a <= 4 && b <= 4 {
            continue; // the face is drawn as one round head
        }
        if let Some((pa, pb)) = segment(cam, world[a], world[b]) {
            let w = pixels(cam, world[a], thickness(a, b) * 2.0).clamp(1.5, 40.0);
            cv.line_a(pa, pb, w * 2.2, colour, 0.15);
            cv.line_a(pa, pb, w, colour, 1.0);
        }
    }
    // Neck.
    let mid = world[5].plus(world[6]).scale(0.5);
    if let Some((a, b)) = segment(cam, world[0], mid) {
        cv.line_a(a, b, pixels(cam, mid, 0.05).clamp(1.5, 30.0), colour, 1.0);
    }
    for j in [5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16] {
        if let Some((x, y)) = pts[j] {
            cv.disc(x, y, pixels(cam, world[j], 0.04).clamp(1.5, 20.0), lighten(colour, 0.4), 1.0);
        }
    }
    if let Some((x, y)) = pts[0] {
        let r = pixels(cam, world[0], 0.11).clamp(3.0, 60.0);
        cv.disc(x, y, r * 1.5, colour, 0.15);
        cv.disc(x, y, r, colour, 1.0);
    }
}

/// The likely-position heat map on the floor: from the radio paths if there's a router on the
/// plan, otherwise a soft glow round each person's estimate (as RuView's demo heat map).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_heat(cv: &mut Canvas, room: &Room, cam: &Camera, live: &Live) {
    let owned;
    let heat = if let Some(h) = &live.heat {
        h
    } else {
        if live.people.is_empty() {
            return;
        }
        let mut cell = 0.25f32;
        while (room.width / cell) * (room.depth / cell) > 4000.0 {
            cell *= 1.5;
        }
        let cols = ((room.width / cell).ceil() as usize).max(1);
        let rows = ((room.depth / cell).ceil() as usize).max(1);
        let mut v = vec![0.0f32; cols * rows];
        for r in 0..rows {
            for c in 0..cols {
                let (x, z) = ((c as f32 + 0.5) * cell, (r as f32 + 0.5) * cell);
                v[r * cols + c] = live.people.iter().map(|p| {
                    let s = (p.at.radius / 1.5).max(0.2);
                    (-((x - p.at.x).powi(2) + (z - p.at.z).powi(2)) / (2.0 * s * s)).exp()
                }).fold(0.0, f32::max);
            }
        }
        owned = crate::tomography::Heat { cell, cols, rows, v };
        &owned
    };
    for r in 0..heat.rows {
        for c in 0..heat.cols {
            let v = heat.at(c, r);
            if v < 0.15 {
                continue;
            }
            let (x0, z0) = (c as f32 * heat.cell, r as f32 * heat.cell);
            let (x1, z1) = ((x0 + heat.cell).min(room.width), (z0 + heat.cell).min(room.depth));
            let quad: Vec<V3> = [V3::new(x0, 0.01, z0), V3::new(x1, 0.01, z0), V3::new(x1, 0.01, z1), V3::new(x0, 0.01, z1)].iter().map(|p| cam.to_cam(*p)).collect();
            let quad = if cam.focal.is_some() { clip_near(&quad) } else { quad };
            if quad.len() >= 3 {
                cv.fill_poly(&quad.iter().map(|p| cam.to_screen(*p)).collect::<Vec<_>>(), heat_colour(v), v * 0.45);
            }
        }
    }
}

fn ground_ring(cv: &mut Canvas, cam: &Camera, x: f32, z: f32, r: f32, c: Rgb, a: f32) {
    let pts = circle(cam, x, z, r);
    let pts = if cam.focal.is_some() { clip_near(&pts) } else { pts };
    let screen: Vec<(f32, f32)> = pts.iter().map(|p| cam.to_screen(*p)).collect();
    cv.fill_poly(&screen, c, a);
}

fn ring_outline(cv: &mut Canvas, cam: &Camera, x: f32, z: f32, r: f32, c: Rgb) {
    let n = 32;
    for i in 0..n {
        #[allow(clippy::cast_precision_loss)]
        let (a, b) = (i as f32 / n as f32 * std::f32::consts::TAU, (i + 1) as f32 / n as f32 * std::f32::consts::TAU);
        let p = V3::new(x + r * a.cos(), 0.012, z + r * a.sin());
        let q = V3::new(x + r * b.cos(), 0.012, z + r * b.sin());
        if let Some((s, e)) = segment(cam, p, q) {
            cv.line_a(s, e, 1.5, c, 0.7);
        }
    }
}

/// Camera-space points round a circle on the floor.
fn circle(cam: &Camera, x: f32, z: f32, r: f32) -> Vec<V3> {
    let n = 28;
    (0..n)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            cam.to_cam(V3::new(x + r * t.cos(), 0.01, z + r * t.sin()))
        })
        .collect()
}

fn grid_step(size: f32) -> f32 {
    if size > 60.0 { 10.0 } else if size > 15.0 { 2.0 } else { 0.5 }
}

/// The floor grid: every half metre indoors (as RuView), wider outdoors, with brighter centre lines.
#[allow(clippy::cast_precision_loss)]
fn draw_grid(cv: &mut Canvas, room: &Room, cam: &Camera) {
    let size = room.width.max(room.depth);
    let step = grid_step(size);
    // Outdoors the grid is only a faint guide to size.
    let alpha = if room.outdoor { 0.15 } else { 0.5 };
    let mut lines = Vec::new();
    let mut x = 0.0;
    while x <= room.width + 1e-3 {
        lines.push((V3::new(x, 0.005, 0.0), V3::new(x, 0.005, room.depth), GRID, alpha));
        x += step;
    }
    let mut z = 0.0;
    while z <= room.depth + 1e-3 {
        lines.push((V3::new(0.0, 0.005, z), V3::new(room.width, 0.005, z), GRID, alpha));
        z += step;
    }
    if !room.outdoor {
        lines.push((V3::new(room.width / 2.0, 0.006, 0.0), V3::new(room.width / 2.0, 0.006, room.depth), GRID_CENTRE, 0.35));
        lines.push((V3::new(0.0, 0.006, room.depth / 2.0), V3::new(room.width, 0.006, room.depth / 2.0), GRID_CENTRE, 0.35));
    }
    for (a, b, c, alpha) in lines {
        if let Some((p, q)) = segment(cam, a, b) {
            cv.line_a(p, q, 1.0, c, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{Item, Kind, Node, Preset};

    fn count(cv: &Canvas, c: Rgb) -> usize {
        let p = pack(c);
        cv.px.iter().filter(|x| **x == p).count()
    }

    #[test]
    fn polygons_fill_the_right_area() {
        let mut cv = Canvas::new(100, 100);
        cv.fill_poly(&[(10.0, 10.0), (60.0, 10.0), (60.0, 30.0), (10.0, 30.0)], [1.0, 0.0, 0.0], 1.0);
        assert_eq!(count(&cv, [1.0, 0.0, 0.0]), 50 * 20);
        // Off-screen and broken input don't panic or draw.
        cv.fill_poly(&[(-500.0, -500.0), (-400.0, -500.0), (-400.0, -400.0)], [0.0, 1.0, 0.0], 1.0);
        cv.fill_poly(&[(f32::NAN, 0.0), (5.0, 5.0), (0.0, 5.0)], [0.0, 1.0, 0.0], 1.0);
        cv.fill_poly(&[(-1e9, -1e9), (1e9, -1e9), (1e9, 1e9), (-1e9, 1e9)], [0.0, 0.0, 1.0], 1.0);
        assert_eq!(count(&cv, [0.0, 0.0, 1.0]), 100 * 100, "a huge polygon just fills the screen");
    }

    #[test]
    fn text_draws_inside_the_canvas_only() {
        let mut cv = Canvas::new(40, 20);
        cv.text(2.0, 2.0, "Hi", 1, [1.0, 1.0, 1.0]);
        assert!(count(&cv, [1.0, 1.0, 1.0]) > 10);
        cv.text(35.0, 15.0, "long text off the edge \u{e9}\u{1f600}", 3, [1.0, 1.0, 1.0]);
        cv.text(-100.0, -100.0, "x", 1, [1.0, 1.0, 1.0]);
    }

    fn scene() -> (Room, Live) {
        let mut r = Room::default();
        r.items.push(Item::new(Kind::Bed, 1.0, 1.2));
        r.items.push(Item::new(Kind::Lamp, 4.0, 0.4));
        r.nodes.push(Node { id: 1, pos: V3::new(0.2, 1.0, 0.2), heading: 45.0 });
        let live = Live {
            people: vec![PersonView { id: 1, at: room::Estimate { x: 3.0, z: 2.5, radius: 1.0, nodes: 3 }, breathing_bpm: 15.0, heart_bpm: 70.0 }],
            motion: 0.8,
            devices: vec![(2.0, 3.0, 1.0, DeviceKind::Phone, "Phone".into())],
            live_nodes: vec![1],
            banner: Some("DEMO".into()),
            ..Live::default()
        };
        (r, live)
    }

    #[test]
    fn every_view_draws_the_person_and_devices_at_screen_sizes() {
        let (r, live) = scene();
        let mut views: Vec<View> = Preset::ALL.iter().map(|p| room::preset(&r, *p)).collect();
        views.push(View::Plan);
        views.push(room::walk_start(&r));
        for (w, h) in [(480, 320), (900, 600), (1, 1)] {
            for v in &views {
                let mut cv = Canvas::new(w, h);
                draw(&mut cv, &r, *v, &live, 1.0);
                if w > 1 && !matches!(v, View::Walk { .. }) {
                    assert!(count(&cv, PERSON) > 20, "person visible in {v:?} at {w}x{h}");
                    assert!(count(&cv, DEVICE) > 20, "device visible in {v:?}");
                }
            }
        }
    }

    #[test]
    fn woods_draw_with_sky_and_no_walls() {
        let mut w = Room { width: 40.0, depth: 30.0, height: 15.0, outdoor: true, ..Room::default() };
        for i in 0..12u8 {
            w.items.push(Item::new(Kind::Tree, 3.0 + f32::from(i) * 3.0, 5.0 + f32::from(i % 4) * 6.0));
        }
        w.tidy();
        let mut cv = Canvas::new(480, 320);
        draw(&mut cv, &w, room::preset(&w, Preset::Corner), &Live::default(), 0.0);
        assert_eq!(cv.px[0], pack(SKY_OUT), "sky at the top");
    }

    #[test]
    fn several_spaces_draw_side_by_side_with_their_own_people() {
        let (a, live) = scene();
        let empty = Live::default();
        let b = Room { width: 4.0, ..a.clone() };
        let frame = Room { width: a.width + b.width, depth: a.depth, ..Room::default() };
        let door = [Door { wall: 1, from: 1.0, to: 1.9 }];
        let scenes = [
            Scene { room: &a, live: &empty, at: (0.0, 0.0), doors: &door, name: Some("Home") },
            Scene { room: &b, live: &live, at: (a.width, 0.0), doors: &[], name: Some("Shed") },
        ];
        let mut cv = Canvas::new(900, 600);
        draw_spaces(&mut cv, &frame, View::Plan, &scenes, 0.0);
        let p = pack(PERSON);
        let xs: Vec<usize> = cv.px.iter().enumerate().filter(|(_, c)| **c == p).map(|(i, _)| i % cv.w).collect();
        assert!(!xs.is_empty() && xs.iter().all(|x| *x > 450), "the person is only in the right-hand space");
        assert_eq!(room::faces_with_doors(&a, &door).iter().filter(|f| f.room_wall).count(), 5);
    }
}
