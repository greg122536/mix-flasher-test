//! The room the live view draws: its size, furniture and sensor nodes, plus the camera views
//! (flat plan, 3D orbit with set directions, first-person walk) and where a person probably is.
//!
//! WiFi sensing can't see what a room looks like, so the layout comes from you (draw it on the plan),
//! and the app can suggest furniture from a walked-area map: places nobody ever walks after a few
//! days are probably furniture or walls. Positions are rough by nature.

use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl V3 {
    pub const fn new(x: f32, y: f32, z: f32) -> V3 {
        V3 { x, y, z }
    }
    pub fn minus(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn plus(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn scale(self, k: f32) -> V3 {
        V3::new(self.x * k, self.y * k, self.z * k)
    }
    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        V3::new(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-9 { self.scale(1.0 / l) } else { V3::new(0.0, 0.0, 1.0) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bed,
    Sofa,
    Desk,
    Table,
    Chair,
    Lamp,
    Cabinet,
    Tv,
    Wall,
    Door,
    Window,
    Box,
    Tree,
    Bush,
    Rock,
    /// The WiFi router the sensors listen to: one end of every radio path.
    Router,
    /// A pile of debris (for searches).
    Rubble,
    /// A kitchen or work counter along a wall.
    Counter,
    Dresser,
    /// A coffee or drinks corner.
    Coffee,
}

impl Kind {
    pub const ALL: [Kind; 20] = [
        Kind::Router, Kind::Bed, Kind::Sofa, Kind::Desk, Kind::Table, Kind::Chair, Kind::Lamp, Kind::Cabinet, Kind::Tv, Kind::Wall, Kind::Door, Kind::Window, Kind::Box, Kind::Tree, Kind::Bush, Kind::Rock, Kind::Rubble, Kind::Counter, Kind::Dresser, Kind::Coffee,
    ];
    /// Things that belong outdoors (offered first for outdoor areas).
    pub const OUTDOOR: [Kind; 6] = [Kind::Router, Kind::Tree, Kind::Bush, Kind::Rock, Kind::Rubble, Kind::Box];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Bed => "bed",
            Kind::Sofa => "sofa",
            Kind::Desk => "desk",
            Kind::Table => "table",
            Kind::Chair => "chair",
            Kind::Lamp => "lamp",
            Kind::Cabinet => "cabinet",
            Kind::Tv => "tv",
            Kind::Wall => "wall",
            Kind::Door => "door",
            Kind::Window => "window",
            Kind::Box => "box",
            Kind::Tree => "tree",
            Kind::Bush => "bush",
            Kind::Rock => "rock",
            Kind::Router => "router",
            Kind::Rubble => "rubble",
            Kind::Counter => "counter",
            Kind::Dresser => "dresser",
            Kind::Coffee => "coffee-area",
        }
    }
    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }
    /// Typical size (width, depth, height) in metres.
    pub fn default_size(self) -> (f32, f32, f32) {
        match self {
            Kind::Bed => (1.6, 2.0, 0.55),
            Kind::Sofa => (2.0, 0.9, 0.85),
            Kind::Desk => (1.4, 0.7, 0.75),
            Kind::Table => (1.2, 0.8, 0.75),
            Kind::Chair => (0.5, 0.5, 0.9),
            Kind::Lamp => (0.35, 0.35, 1.6),
            Kind::Cabinet => (0.9, 0.45, 1.8),
            Kind::Tv => (1.2, 0.3, 1.2),
            Kind::Wall => (3.0, 0.12, 2.5),
            Kind::Door => (0.9, 0.06, 2.05),
            Kind::Window => (1.2, 0.06, 1.2),
            Kind::Box => (0.5, 0.5, 0.5),
            // A tree's footprint is its canopy; the trunk is drawn thinner.
            Kind::Tree => (3.0, 3.0, 9.0),
            Kind::Bush => (1.2, 1.2, 1.0),
            Kind::Rock => (0.8, 0.7, 0.5),
            Kind::Router => (0.3, 0.2, 0.06),
            Kind::Rubble => (2.0, 1.6, 0.9),
            Kind::Counter => (2.4, 0.62, 0.91),
            Kind::Dresser => (1.2, 0.5, 0.8),
            Kind::Coffee => (0.9, 0.55, 0.92),
        }
    }
    /// Colour for drawing (r, g, b in 0..1).
    pub fn colour(self) -> [f32; 3] {
        match self {
            Kind::Bed => [0.55, 0.65, 0.85],
            Kind::Sofa => [0.62, 0.45, 0.38],
            Kind::Desk | Kind::Table => [0.70, 0.55, 0.35],
            Kind::Chair => [0.45, 0.45, 0.50],
            Kind::Lamp => [0.95, 0.85, 0.45],
            Kind::Cabinet => [0.60, 0.50, 0.40],
            Kind::Tv => [0.15, 0.15, 0.18],
            Kind::Wall => [0.50, 0.50, 0.53],
            Kind::Door => [0.55, 0.40, 0.28],
            Kind::Window => [0.65, 0.85, 0.95],
            Kind::Box => [0.70, 0.70, 0.70],
            Kind::Tree => [0.22, 0.48, 0.24],
            Kind::Bush => [0.30, 0.55, 0.28],
            Kind::Rock => [0.55, 0.55, 0.52],
            Kind::Router => [0.10, 0.55, 1.00],
            Kind::Rubble => [0.50, 0.46, 0.42],
            Kind::Counter => [0.78, 0.76, 0.70],
            Kind::Dresser => [0.58, 0.42, 0.30],
            Kind::Coffee => [0.45, 0.30, 0.20],
        }
    }
    /// Can you walk through it? Doors yes; windows sit on a wall and aren't in the way.
    pub fn blocks_walking(self) -> bool {
        !matches!(self, Kind::Door | Kind::Window | Kind::Router)
    }
    /// Height off the floor where it starts (windows sit on a sill).
    pub fn base(self) -> f32 {
        if self == Kind::Window { 0.9 } else { 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub kind: Kind,
    /// Centre on the floor.
    pub x: f32,
    pub z: f32,
    pub w: f32,
    pub d: f32,
    pub h: f32,
}

impl Item {
    pub fn new(kind: Kind, x: f32, z: f32) -> Item {
        let (w, d, h) = kind.default_size();
        Item { kind, x, z, w, d, h }
    }
    /// Turned a quarter: width and depth swap.
    pub fn rotated(self) -> Item {
        Item { w: self.d, d: self.w, ..self }
    }
    pub fn contains(&self, x: f32, z: f32, margin: f32) -> bool {
        (x - self.x).abs() <= self.w / 2.0 + margin && (z - self.z).abs() <= self.d / 2.0 + margin
    }
    /// The part you bump into: a tree's trunk, not its canopy.
    pub fn blocks(&self, x: f32, z: f32, margin: f32) -> bool {
        if !self.kind.blocks_walking() {
            return false;
        }
        if self.kind == Kind::Tree {
            let r = trunk_radius(self);
            return (x - self.x).hypot(z - self.z) <= r + margin;
        }
        self.contains(x, z, margin)
    }
}

/// Trunk radius of a tree: about a tenth of its canopy, at least 10 cm.
pub fn trunk_radius(it: &Item) -> f32 {
    (it.w.min(it.d) * 0.06).max(0.1)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    pub id: u8,
    pub pos: V3,
    /// Which way the node faces, in degrees clockwise from the room's +z ("north" on the plan).
    pub heading: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    /// Along x.
    pub width: f32,
    /// Along z.
    pub depth: f32,
    pub height: f32,
    pub items: Vec<Item>,
    pub nodes: Vec<Node>,
    /// An outdoor area (woods, a yard): no walls or ceiling, ground instead of a floor.
    pub outdoor: bool,
}

pub const MAX_ITEMS: usize = 400;

impl Default for Room {
    fn default() -> Room {
        Room { width: 4.5, depth: 3.8, height: 2.5, items: Vec::new(), nodes: Vec::new(), outdoor: false }
    }
}

fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { lo }
}

impl Room {
    /// Keeps everything inside sensible limits (after loading or editing).
    pub fn tidy(&mut self) {
        let (max_side, max_h) = if self.outdoor { (300.0, 40.0) } else { (40.0, 6.0) };
        self.width = clampf(self.width, 1.0, max_side);
        self.depth = clampf(self.depth, 1.0, max_side);
        self.height = clampf(self.height, 1.8, max_h);
        let (wd, dp, ht) = (self.width, self.depth, self.height);
        self.items.truncate(MAX_ITEMS);
        for it in &mut self.items {
            it.w = clampf(it.w, 0.05, wd);
            it.d = clampf(it.d, 0.05, dp);
            it.h = clampf(it.h, 0.02, ht);
            it.x = clampf(it.x, it.w / 2.0, wd - it.w / 2.0);
            it.z = clampf(it.z, it.d / 2.0, dp - it.d / 2.0);
        }
        self.nodes.truncate(64);
        for n in &mut self.nodes {
            n.pos = V3::new(clampf(n.pos.x, 0.0, wd), clampf(n.pos.y, 0.0, ht), clampf(n.pos.z, 0.0, dp));
            n.heading = if n.heading.is_finite() { n.heading.rem_euclid(360.0) } else { 0.0 };
        }
    }

    /// Plain text, one thing per line, so it can be read and edited by hand.
    pub fn to_text(&self) -> String {
        let mut s = format!("{} {} {} {}\n", if self.outdoor { "area" } else { "room" }, self.width, self.depth, self.height);
        for i in &self.items {
            let _ = writeln!(s, "item {} {} {} {} {} {}", i.kind.name(), i.x, i.z, i.w, i.d, i.h);
        }
        for n in &self.nodes {
            let _ = writeln!(s, "node {} {} {} {} {}", n.id, n.pos.x, n.pos.y, n.pos.z, n.heading);
        }
        s
    }

    /// Reads [`Room::to_text`]. Unknown or broken lines are skipped; values are kept in range.
    pub fn from_text(text: &str) -> Room {
        let mut r = Room::default();
        for line in text.lines().take(2000) {
            let f: Vec<&str> = line.split_whitespace().collect();
            let num = |i: usize| f.get(i).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
            match f.first().copied() {
                Some(kw @ ("room" | "area")) => {
                    if let (Some(w), Some(d), Some(h)) = (num(1), num(2), num(3)) {
                        (r.width, r.depth, r.height) = (w, d, h);
                        r.outdoor = kw == "area";
                    }
                }
                Some("item") if r.items.len() < MAX_ITEMS => {
                    if let (Some(k), Some(x), Some(z), Some(w), Some(d), Some(h)) = (f.get(1).and_then(|k| Kind::from_name(k)), num(2), num(3), num(4), num(5), num(6)) {
                        r.items.push(Item { kind: k, x, z, w, d, h });
                    }
                }
                Some("node") => {
                    if let (Some(id), Some(x), Some(y), Some(z)) = (f.get(1).and_then(|v| v.parse::<u8>().ok()), num(2), num(3), num(4)) {
                        if !r.nodes.iter().any(|n| n.id == id) {
                            r.nodes.push(Node { id, pos: V3::new(x, y, z), heading: num(5).unwrap_or(0.0) });
                        }
                    }
                }
                _ => {}
            }
        }
        r.tidy();
        r
    }

    /// True if a person could stand here (inside the walls, not inside furniture).
    pub fn walkable(&self, x: f32, z: f32, radius: f32) -> bool {
        x >= radius && z >= radius && x <= self.width - radius && z <= self.depth - radius && !self.items.iter().any(|i| i.blocks(x, z, radius))
    }

    /// The topmost item under a point on the plan, for picking it up and dragging it.
    pub fn item_at(&self, x: f32, z: f32) -> Option<usize> {
        self.items.iter().rposition(|i| i.contains(x, z, 0.0))
    }
}

// ---------------------------------------------------------------- views

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    /// Flat map from above.
    Plan,
    /// 3D, circling the room's centre. yaw/pitch in radians, distance in metres.
    Orbit { yaw: f32, pitch: f32, dist: f32 },
    /// First person: eye position, heading and look up/down.
    Walk { x: f32, z: f32, yaw: f32, pitch: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Top,
    Underneath,
    Front,
    Back,
    Left,
    Right,
    Corner,
}

impl Preset {
    pub const ALL: [Preset; 7] = [Preset::Corner, Preset::Top, Preset::Underneath, Preset::Front, Preset::Back, Preset::Left, Preset::Right];
    pub fn label(self) -> &'static str {
        match self {
            Preset::Top => "Top",
            Preset::Underneath => "Underneath",
            Preset::Front => "Front",
            Preset::Back => "Back",
            Preset::Left => "Left",
            Preset::Right => "Right",
            Preset::Corner => "Corner",
        }
    }
}

const PITCH_LIMIT: f32 = 1.55; // just under straight up/down

pub fn preset(room: &Room, p: Preset) -> View {
    use std::f32::consts::{FRAC_PI_2, PI};
    // Outdoors, stand far enough back to see over the trees.
    let tallest = if room.outdoor { room.items.iter().map(|i| i.h).fold(0.0, f32::max) } else { 0.0 };
    let dist = room.width.max(room.depth) * 1.15 + 1.5 + tallest;
    let (yaw, pitch) = match p {
        Preset::Top => (0.0, PITCH_LIMIT),
        Preset::Underneath => (0.0, -PITCH_LIMIT),
        Preset::Front => (0.0, 0.15),
        Preset::Back => (PI, 0.15),
        Preset::Left => (-FRAC_PI_2, 0.15),
        Preset::Right => (FRAC_PI_2, 0.15),
        Preset::Corner => (0.75, 0.6),
    };
    View::Orbit { yaw, pitch, dist }
}

/// Eye height when walking.
pub const EYE: f32 = 1.6;
/// How much room a walker takes up (radius, metres).
pub const BODY: f32 = 0.25;

/// Where to start walking: the first open spot near the room's centre.
pub fn walk_start(room: &Room) -> View {
    let (cx, cz) = (room.width / 2.0, room.depth / 2.0);
    for r in 0..40 {
        #[allow(clippy::cast_precision_loss)]
        let rad = r as f32 * 0.15;
        for a in 0..12 {
            #[allow(clippy::cast_precision_loss)]
            let ang = a as f32 * std::f32::consts::TAU / 12.0;
            let (x, z) = (cx + rad * ang.cos(), cz + rad * ang.sin());
            if room.walkable(x, z, BODY) {
                return View::Walk { x, z, yaw: 0.0, pitch: 0.0 };
            }
        }
    }
    View::Walk { x: cx, z: cz, yaw: 0.0, pitch: 0.0 }
}

impl View {
    /// Turn (mouse drag or arrow keys). Orbit: circles; walk: looks around.
    pub fn turn(self, dyaw: f32, dpitch: f32) -> View {
        match self {
            View::Plan => View::Plan,
            View::Orbit { yaw, pitch, dist } => View::Orbit { yaw: yaw + dyaw, pitch: (pitch + dpitch).clamp(-PITCH_LIMIT, PITCH_LIMIT), dist },
            View::Walk { x, z, yaw, pitch } => View::Walk { x, z, yaw: yaw + dyaw, pitch: (pitch + dpitch).clamp(-1.2, 1.2) },
        }
    }
    /// Zoom (scroll): orbit distance; ignored when walking.
    pub fn zoom(self, factor: f32) -> View {
        match self {
            View::Orbit { yaw, pitch, dist } => View::Orbit { yaw, pitch, dist: (dist * factor).clamp(1.0, 120.0) },
            v => v,
        }
    }
    /// Walk forward/back and sideways (metres), sliding along walls and furniture.
    pub fn step(self, room: &Room, forward: f32, right: f32) -> View {
        self.step_with(|x, z| room.walkable(x, z, BODY), forward, right)
    }
    /// [`View::step`] with your own idea of where someone can stand.
    pub fn step_with(self, open: impl Fn(f32, f32) -> bool, forward: f32, right: f32) -> View {
        let View::Walk { x, z, yaw, pitch } = self else { return self };
        let (s, c) = yaw.sin_cos();
        // Forward is +z when yaw is 0; right is +x... seen from above with x to the right.
        let dx = forward * s + right * c;
        let dz = forward * c - right * s;
        let mut nx = x;
        let mut nz = z;
        if open(x + dx, z) {
            nx = x + dx;
        }
        if open(nx, z + dz) {
            nz = z + dz;
        }
        View::Walk { x: nx, z: nz, yaw, pitch }
    }
}

/// A camera ready for projecting: position, axes, and either a perspective focal length or a flat scale.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub eye: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
    /// Perspective focal length in pixels; `None` for the flat plan.
    pub focal: Option<f32>,
    /// Pixels per metre for the flat plan.
    pub scale: f32,
    pub cx: f32,
    pub cy: f32,
}

pub fn camera(room: &Room, view: View, w: f32, h: f32) -> Camera {
    let centre = V3::new(room.width / 2.0, 0.6, room.depth / 2.0);
    let focal = Some(h.max(1.0) / (2.0 * (0.5f32).tan())); // about 57 degrees tall
    let look = |eye: V3, fwd: V3| {
        let fwd = fwd.norm();
        let world_up = if fwd.y.abs() > 0.99 { V3::new(0.0, 0.0, 1.0) } else { V3::new(0.0, 1.0, 0.0) };
        let right = fwd.cross(world_up).norm().scale(-1.0);
        let up = right.cross(fwd).scale(-1.0).norm();
        (eye, right, up, fwd)
    };
    let (eye, right, up, fwd, focal, scale) = match view {
        View::Plan => {
            let scale = (w / (room.width + 1.0)).min(h / (room.depth + 1.0)).max(1.0);
            let eye = V3::new(room.width / 2.0, 50.0, room.depth / 2.0);
            (eye, V3::new(1.0, 0.0, 0.0), V3::new(0.0, 0.0, -1.0), V3::new(0.0, -1.0, 0.0), None, scale)
        }
        View::Orbit { yaw, pitch, dist } => {
            let (sy, cy) = yaw.sin_cos();
            let (sp, cp) = pitch.sin_cos();
            // yaw 0 = standing at the front (low z) looking towards +z.
            let eye = centre.plus(V3::new(-sy * cp * dist, sp * dist, -cy * cp * dist));
            let (e, r, u, f) = look(eye, centre.minus(eye));
            (e, r, u, f, focal, 1.0)
        }
        View::Walk { x, z, yaw, pitch } => {
            let (sy, cy) = yaw.sin_cos();
            let (sp, cp) = pitch.sin_cos();
            let (e, r, u, f) = look(V3::new(x, EYE, z), V3::new(sy * cp, sp, cy * cp));
            (e, r, u, f, focal, 1.0)
        }
    };
    Camera { eye, right, up, fwd, focal, scale, cx: w / 2.0, cy: h / 2.0 }
}

/// Near clipping distance for perspective views.
pub const NEAR: f32 = 0.05;

impl Camera {
    /// A world point in camera space: (right, up, forward distance).
    pub fn to_cam(&self, p: V3) -> V3 {
        let d = p.minus(self.eye);
        V3::new(d.dot(self.right), d.dot(self.up), d.dot(self.fwd))
    }
    /// Camera-space point to screen pixels. The point must be in front (z >= NEAR) for perspective.
    pub fn to_screen(&self, c: V3) -> (f32, f32) {
        match self.focal {
            Some(f) => (self.cx + c.x * f / c.z, self.cy - c.y * f / c.z),
            None => (self.cx + c.x * self.scale, self.cy - c.y * self.scale),
        }
    }
    pub fn project(&self, p: V3) -> Option<(f32, f32)> {
        let c = self.to_cam(p);
        (self.focal.is_none() || c.z >= NEAR).then(|| self.to_screen(c))
    }
    /// Screen pixel back to a floor point (plan view only).
    pub fn plan_to_floor(&self, sx: f32, sy: f32) -> Option<(f32, f32)> {
        if self.focal.is_some() {
            return None;
        }
        let rx = (sx - self.cx) / self.scale;
        let uy = -(sy - self.cy) / self.scale;
        let p = self.eye.plus(self.right.scale(rx)).plus(self.up.scale(uy));
        Some((p.x, p.z))
    }
}

/// Cuts a polygon (camera space) at the near plane so nothing behind the eye is drawn.
pub fn clip_near(poly: &[V3]) -> Vec<V3> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let (ain, bin) = (a.z >= NEAR, b.z >= NEAR);
        if ain {
            out.push(a);
        }
        if ain != bin {
            let t = (NEAR - a.z) / (b.z - a.z);
            out.push(a.plus(b.minus(a).scale(t)));
        }
    }
    out
}

/// A flat face to draw.
#[derive(Debug, Clone)]
pub struct Face {
    pub pts: [V3; 4],
    pub colour: [f32; 3],
    /// Walls of the room itself: hidden when they're between you and the room in 3D orbit.
    pub room_wall: bool,
}

/// An opening in a wall: 0 left (x=0), 1 right (x=width), 2 top of the plan (z=0), 3 bottom
/// (z=depth), from and to in metres along that wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Door {
    pub wall: u8,
    pub from: f32,
    pub to: f32,
}

/// The solid stretches of a wall `len` long, once its doorways are cut out.
#[must_use]
pub fn wall_pieces(doors: &[Door], wall: u8, len: f32) -> Vec<(f32, f32)> {
    let mut holes: Vec<(f32, f32)> = doors.iter().filter(|d| d.wall == wall).map(|d| (d.from.max(0.0), d.to.min(len))).collect();
    holes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut at = 0.0;
    for (from, to) in holes {
        if from > at + 0.01 {
            out.push((at, from));
        }
        at = f32::max(at, to);
    }
    if len > at + 0.01 {
        out.push((at, len));
    }
    out
}

/// Floor, the four walls and every item as boxes.
pub fn faces(room: &Room) -> Vec<Face> {
    faces_with_doors(room, &[])
}

/// [`faces`], with openings in the walls.
pub fn faces_with_doors(room: &Room, doors: &[Door]) -> Vec<Face> {
    let (w, d, h) = (room.width, room.depth, room.height);
    let v = V3::new;
    let ground = if room.outdoor { [0.22, 0.32, 0.18] } else { [0.30, 0.28, 0.26] };
    let mut out = vec![Face { pts: [v(0.0, 0.0, 0.0), v(w, 0.0, 0.0), v(w, 0.0, d), v(0.0, 0.0, d)], colour: ground, room_wall: false }];
    let wall = [0.40, 0.40, 0.43];
    if !room.outdoor {
        for side in 0..4u8 {
            for (p, q) in wall_pieces(doors, side, if side < 2 { d } else { w }) {
                let pts = match side {
                    0 => [v(0.0, 0.0, p), v(0.0, 0.0, q), v(0.0, h, q), v(0.0, h, p)],
                    1 => [v(w, 0.0, p), v(w, 0.0, q), v(w, h, q), v(w, h, p)],
                    2 => [v(p, 0.0, 0.0), v(q, 0.0, 0.0), v(q, h, 0.0), v(p, h, 0.0)],
                    _ => [v(p, 0.0, d), v(q, 0.0, d), v(q, h, d), v(p, h, d)],
                };
                out.push(Face { pts, colour: wall, room_wall: true });
            }
        }
    }
    for it in &room.items {
        if it.kind == Kind::Tree {
            // Trunk up to a third of the height, then the canopy box.
            let r = trunk_radius(it);
            let trunk = Item { kind: Kind::Box, x: it.x, z: it.z, w: r * 2.0, d: r * 2.0, h: it.h * 0.35 };
            push_box(&mut out, &trunk, 0.0, [0.42, 0.30, 0.20]);
            push_canopy(&mut out, it);
        } else {
            push_box(&mut out, it, it.kind.base(), it.kind.colour());
        }
    }
    out
}

/// A tree's crown: wide at the bottom, narrow at the top (five faces).
fn push_canopy(out: &mut Vec<Face>, it: &Item) {
    let (y0, y1) = (it.h * 0.35, it.h);
    let c = it.kind.colour();
    let corners = |k: f32, y: f32| {
        let (w, d) = (it.w / 2.0 * k, it.d / 2.0 * k);
        [V3::new(it.x - w, y, it.z - d), V3::new(it.x + w, y, it.z - d), V3::new(it.x + w, y, it.z + d), V3::new(it.x - w, y, it.z + d)]
    };
    let (low, top) = (corners(1.0, y0), corners(0.2, y1));
    out.push(Face { pts: top, colour: c, room_wall: false });
    for (i, shade) in [0.85, 0.65, 0.8, 0.7].into_iter().enumerate() {
        let j = (i + 1) % 4;
        out.push(Face { pts: [low[i], low[j], top[j], top[i]], colour: [c[0] * shade, c[1] * shade, c[2] * shade], room_wall: false });
    }
}

/// Five faces of a box (top and sides; the bottom is never seen from inside).
fn push_box(out: &mut Vec<Face>, it: &Item, base: f32, c: [f32; 3]) {
    let v = V3::new;
    {
        let (x0, x1, z0, z1) = (it.x - it.w / 2.0, it.x + it.w / 2.0, it.z - it.d / 2.0, it.z + it.d / 2.0);
        let (y0, y1) = (base, base + it.h);
        let shade = |k: f32| [c[0] * k, c[1] * k, c[2] * k];
        for (pts, k) in [
            ([v(x0, y1, z0), v(x1, y1, z0), v(x1, y1, z1), v(x0, y1, z1)], 1.0),
            ([v(x0, y0, z0), v(x1, y0, z0), v(x1, y1, z0), v(x0, y1, z0)], 0.8),
            ([v(x0, y0, z1), v(x1, y0, z1), v(x1, y1, z1), v(x0, y1, z1)], 0.8),
            ([v(x0, y0, z0), v(x0, y0, z1), v(x0, y1, z1), v(x0, y1, z0)], 0.65),
            ([v(x1, y0, z0), v(x1, y0, z1), v(x1, y1, z1), v(x1, y1, z0)], 0.65),
        ] {
            out.push(Face { pts, colour: shade(k), room_wall: false });
        }
    }
}

// ---------------------------------------------------------------- where is the person

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    pub x: f32,
    pub z: f32,
    /// Rough uncertainty radius in metres.
    pub radius: f32,
    /// Number of nodes that saw motion.
    pub nodes: usize,
}

/// Where motion probably is: the motion-weighted middle of the nodes that see it. One node can
/// only say "near this sensor", so the radius is large. Below `threshold` motion counts as none.
pub fn estimate_person(room: &Room, motion: &BTreeMap<u8, f32>, threshold: f32) -> Option<Estimate> {
    let seen: Vec<(V3, f32)> = room
        .nodes
        .iter()
        .filter_map(|n| motion.get(&n.id).copied().filter(|m| m.is_finite() && *m >= threshold).map(|m| (n.pos, m)))
        .collect();
    if seen.is_empty() {
        return None;
    }
    let total: f32 = seen.iter().map(|(_, m)| m).sum();
    let x = seen.iter().map(|(p, m)| p.x * m).sum::<f32>() / total;
    let z = seen.iter().map(|(p, m)| p.z * m).sum::<f32>() / total;
    let radius = match seen.len() {
        1 => 2.5,
        2 => 1.8,
        _ => 1.2,
    };
    Some(Estimate { x: x.clamp(0.0, room.width), z: z.clamp(0.0, room.depth), radius, nodes: seen.len() })
}

/// Counts where people have been, on a 25 cm grid. After enough time, cells nobody ever reached
/// are suggested as furniture or walls (you confirm them on the plan).
#[derive(Debug, Clone)]
pub struct WalkMap {
    pub cell: f32,
    pub cols: usize,
    pub rows: usize,
    pub counts: Vec<u32>,
    pub samples: u64,
}

impl WalkMap {
    pub fn new(room: &Room) -> WalkMap {
        let cell = 0.25;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (cols, rows) = ((room.width / cell).ceil() as usize, (room.depth / cell).ceil() as usize);
        WalkMap { cell, cols, rows, counts: vec![0; cols * rows], samples: 0 }
    }
    pub fn add(&mut self, e: &Estimate) {
        // Only well-placed estimates teach the map.
        if e.nodes < 3 {
            return;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (c, r) = ((e.x / self.cell) as usize, (e.z / self.cell) as usize);
        if c < self.cols && r < self.rows {
            self.counts[r * self.cols + c] = self.counts[r * self.cols + c].saturating_add(1);
            self.samples += 1;
        }
    }
    /// Cells (col, row) never visited, once at least `min_samples` placements were seen.
    pub fn never_visited(&self, min_samples: u64) -> Vec<(usize, usize)> {
        if self.samples < min_samples {
            return Vec::new();
        }
        (0..self.rows).flat_map(|r| (0..self.cols).map(move |c| (c, r))).filter(|(c, r)| self.counts[r * self.cols + c] == 0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bedroom() -> Room {
        let mut r = Room::default();
        r.items.push(Item::new(Kind::Bed, 1.0, 1.2));
        r.items.push(Item::new(Kind::Door, 4.0, 3.75));
        r.nodes.push(Node { id: 1, pos: V3::new(0.2, 1.0, 0.2), heading: 45.0 });
        r.nodes.push(Node { id: 2, pos: V3::new(4.3, 1.0, 0.2), heading: 315.0 });
        r.nodes.push(Node { id: 3, pos: V3::new(2.2, 1.0, 3.6), heading: 180.0 });
        r
    }

    #[test]
    fn rooms_save_and_load_and_bad_text_is_harmless() {
        let r = bedroom();
        assert_eq!(Room::from_text(&r.to_text()), r);
        let junk = "room NaN 3 2\nitem dragon 1 1 1 1 1\nitem bed inf 1 1 1 1\nnode 999 1 1 1\nnode 1 1 1 1\nnode 1 2 2 2\nroom 1000 -5 2.5\n";
        let j = Room::from_text(junk);
        assert!(j.items.is_empty());
        assert_eq!(j.nodes.len(), 1, "duplicate node ids are dropped");
        assert!((j.width - 40.0).abs() < 1e-6 && (j.depth - 1.0).abs() < 1e-6, "sizes are kept in range");
        let many = "item box 1 1 1 1 1\n".repeat(MAX_ITEMS + 50);
        assert_eq!(Room::from_text(&many).items.len(), MAX_ITEMS);
    }

    #[test]
    fn tidy_keeps_items_inside_the_room() {
        let mut r = Room::default();
        r.items.push(Item { kind: Kind::Sofa, x: 99.0, z: -4.0, w: 2.0, d: 0.9, h: 0.8 });
        r.tidy();
        let i = r.items[0];
        assert!(i.x + i.w / 2.0 <= r.width + 1e-5 && i.z - i.d / 2.0 >= -1e-5);
    }

    #[test]
    fn walking_stops_at_walls_and_furniture_but_not_doors() {
        let r = bedroom();
        let View::Walk { x, z, .. } = walk_start(&r) else { panic!() };
        assert!(r.walkable(x, z, 0.25));
        // Walk hard into the front wall (facing -z): you stop inside the room.
        let mut v = View::Walk { x: 3.0, z: 2.0, yaw: std::f32::consts::PI, pitch: 0.0 };
        for _ in 0..100 {
            v = v.step(&r, 0.2, 0.0);
        }
        let View::Walk { z, .. } = v else { panic!() };
        assert!((0.25 - 1e-5..0.5).contains(&z));
        // The bed blocks; the door doesn't.
        assert!(!r.walkable(1.0, 1.2, 0.25));
        assert!(!r.items[1].kind.blocks_walking());
    }

    #[test]
    fn walking_slides_along_a_wall() {
        let r = Room::default();
        // Facing diagonally into the left wall: you still move along it.
        let v = View::Walk { x: 0.26, z: 2.0, yaw: -std::f32::consts::FRAC_PI_4, pitch: 0.0 }.step(&r, 0.3, 0.0);
        let View::Walk { x, z, .. } = v else { panic!() };
        assert!((x - 0.26).abs() < 1e-5 && (z - 2.0).abs() > 0.1);
    }

    #[test]
    fn views_turn_zoom_and_stay_in_limits() {
        let r = Room::default();
        for p in Preset::ALL {
            let View::Orbit { pitch, dist, .. } = preset(&r, p) else { panic!() };
            assert!(pitch.abs() <= PITCH_LIMIT && dist > 1.0);
        }
        let v = preset(&r, Preset::Top).turn(0.0, 5.0).zoom(1000.0);
        let View::Orbit { pitch, dist, .. } = v else { panic!() };
        assert!(pitch <= PITCH_LIMIT && dist <= 120.0);
        assert_eq!(View::Plan.turn(1.0, 1.0), View::Plan);
    }

    #[test]
    fn cameras_put_the_room_on_screen() {
        let r = bedroom();
        let centre = V3::new(r.width / 2.0, 0.6, r.depth / 2.0);
        for v in Preset::ALL.map(|p| preset(&r, p)).into_iter().chain([View::Plan]) {
            let cam = camera(&r, v, 800.0, 600.0);
            let (sx, sy) = cam.project(centre).expect("centre in front of the camera");
            assert!((sx - 400.0).abs() < 2.0 && (sy - 300.0).abs() < 40.0, "{v:?} -> {sx},{sy}");
        }
        // From the front, the room's left side is on the left of the screen.
        let cam = camera(&r, preset(&r, Preset::Front), 800.0, 600.0);
        let (lx, _) = cam.project(V3::new(0.0, 1.0, r.depth / 2.0)).unwrap();
        let (rx, _) = cam.project(V3::new(r.width, 1.0, r.depth / 2.0)).unwrap();
        assert!(lx < rx);
        // Plan: clicks map back to the floor point under them.
        let plan = camera(&r, View::Plan, 800.0, 600.0);
        let (sx, sy) = plan.project(V3::new(1.0, 0.0, 2.0)).unwrap();
        let (fx, fz) = plan.plan_to_floor(sx, sy).unwrap();
        assert!((fx - 1.0).abs() < 1e-3 && (fz - 2.0).abs() < 1e-3);
        // Walking: something behind you isn't drawn.
        let walk = camera(&r, View::Walk { x: 2.0, z: 2.0, yaw: 0.0, pitch: 0.0 }, 800.0, 600.0);
        assert!(walk.project(V3::new(2.0, 1.6, 1.0)).is_none());
        assert!(walk.project(V3::new(2.0, 1.6, 3.0)).is_some());
    }

    #[test]
    fn near_clipping_keeps_only_the_front_part() {
        let quad = [V3::new(-1.0, 0.0, -1.0), V3::new(1.0, 0.0, -1.0), V3::new(1.0, 0.0, 2.0), V3::new(-1.0, 0.0, 2.0)];
        let c = clip_near(&quad);
        assert_eq!(c.len(), 4);
        assert!(c.iter().all(|p| p.z >= NEAR - 1e-6));
        assert!(clip_near(&quad.map(|p| V3::new(p.x, p.y, -5.0))).is_empty());
    }

    #[test]
    fn faces_cover_floor_walls_and_every_item() {
        let r = bedroom();
        let f = faces(&r);
        assert_eq!(f.len(), 1 + 4 + 5 * r.items.len());
        assert_eq!(f.iter().filter(|x| x.room_wall).count(), 4);
    }

    #[test]
    fn woods_have_no_walls_and_trees_block_only_at_the_trunk() {
        let mut w = Room { width: 60.0, depth: 45.0, height: 20.0, outdoor: true, ..Room::default() };
        w.items.push(Item::new(Kind::Tree, 10.0, 10.0));
        w.items.push(Item::new(Kind::Rock, 20.0, 5.0));
        w.nodes.push(Node { id: 1, pos: V3::new(5.0, 1.5, 5.0), heading: 450.0 });
        w.tidy();
        assert!((w.width - 60.0).abs() < 1e-6, "outdoor areas can be bigger than a room");
        assert!((w.nodes[0].heading - 90.0).abs() < 1e-4);
        let f = faces(&w);
        assert_eq!(f.iter().filter(|x| x.room_wall).count(), 0);
        assert_eq!(f.len(), 1 + 10 + 5, "ground, tree trunk and canopy, rock");
        assert!(!w.walkable(10.0, 10.0, 0.25), "the trunk blocks");
        assert!(w.walkable(11.2, 10.0, 0.25), "under the canopy is open");
        let back = Room::from_text(&w.to_text());
        assert_eq!(back, w);
    }

    #[test]
    fn person_estimate_follows_motion_and_is_honest_about_one_node() {
        let r = bedroom();
        let mut m = BTreeMap::new();
        assert!(estimate_person(&r, &m, 0.2).is_none());
        m.insert(1, 0.9);
        let one = estimate_person(&r, &m, 0.2).unwrap();
        assert_eq!(one.nodes, 1);
        assert!(one.radius >= 2.0);
        m.insert(2, 0.9);
        m.insert(3, 0.1);
        let two = estimate_person(&r, &m, 0.2).unwrap();
        assert!((two.x - 2.25).abs() < 0.01 && two.nodes == 2, "between nodes 1 and 2");
        m.insert(9, 5.0); // a node not placed in the room is ignored
        m.insert(3, f32::NAN);
        assert_eq!(estimate_person(&r, &m, 0.2).unwrap().nodes, 2);
    }

    #[test]
    fn walk_map_suggests_untouched_areas_only_after_enough_data() {
        let r = bedroom();
        let mut map = WalkMap::new(&r);
        let e = |x, z| Estimate { x, z, radius: 1.0, nodes: 3 };
        for _ in 0..10 {
            map.add(&e(3.0, 2.0));
        }
        map.add(&Estimate { nodes: 1, ..e(1.0, 1.0) }); // single-node guesses don't count
        assert!(map.never_visited(100).is_empty(), "not enough data yet");
        let unvisited = map.never_visited(5);
        assert_eq!(unvisited.len(), map.cols * map.rows - 1);
        assert!(!unvisited.contains(&(12, 8)));
    }
}
