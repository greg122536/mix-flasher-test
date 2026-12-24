//! Learning a space from scratch instead of starting from a made-up room.
//!
//! Wi-Fi sensing can't see furniture. What it can tell is where people are, how long they stay
//! still, and how fast they breathe. People use furniture in telling ways, so the room is
//! worked out from that:
//!
//! - Where people have been, plus where the sensors are (usually on walls), gives the room's
//!   size: people keep about 45 cm from walls, so the walls are just beyond the outermost places
//!   anyone stood.
//! - Lying still for a long time with slow, even breathing is sleep: that's a bed. Its width
//!   comes from how far apart the sleeping spots are and whether two people sleep at once
//!   (twin, full, queen, king); its head is against the nearest wall.
//! - Sitting still for long stretches close to a wall is a desk (with a chair where they sit);
//!   away from the walls, with others sitting near at the same time, a table.
//! - Many short standing stops spread along a wall are a counter (kitchen or workbench).
//! - Repeated stops of a few minutes at one spot by a wall are a coffee or drinks corner; very
//!   short ones near a bed are a dresser.
//!
//! Every guess carries how sure it is and why, and is only added to the room when you confirm
//! it. Nothing here is a preset room: an empty space stays empty until people use it.

use crate::room::{Estimate, Item, Kind, Room};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// How someone was resting, judged from time and breathing (radio can't see posture directly).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    /// Still 20 min or more with slow breathing (14/min or less): asleep.
    Lying,
    /// Still 4 min or more otherwise.
    Sitting,
    /// Still from 20 s to 4 min.
    Standing,
}

impl Rest {
    fn word(self) -> &'static str {
        match self {
            Rest::Lying => "lying",
            Rest::Sitting => "sitting",
            Rest::Standing => "standing",
        }
    }
}

/// One time someone stayed in one place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    pub x: f32,
    pub z: f32,
    pub secs: f32,
    pub rest: Rest,
    /// When it started (seconds on the hub's clock).
    pub start: f64,
    /// Others resting within 2.5 m at the same time.
    pub company: u8,
}

/// Someone being followed right now.
#[derive(Debug, Clone, Copy)]
struct Follow {
    x: f32,
    z: f32,
    anchor: (f32, f32),
    since: f64,
    last: f64,
    breath_sum: f32,
    breath_n: u32,
    /// Sum of positions during this stop, for its middle.
    sum: (f32, f32, u32),
}

/// What's been learned so far.
#[derive(Debug, Clone, Default)]
pub struct Learner {
    pub stops: Vec<Stop>,
    /// Seconds spent per 25 cm cell, keyed by cell.
    pub cells: BTreeMap<(i32, i32), f32>,
    pub seconds: f64,
    follow: BTreeMap<u32, Follow>,
}

pub const CELL: f32 = 0.25;
/// Moving further than this from where they settled ends a stop.
const STILL_M: f32 = 0.5;
/// How close people keep to walls.
const WALL_GAP: f32 = 0.45;
const MAX_STOPS: usize = 20_000;

/// Somewhere people have stopped again and again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f32,
    pub z: f32,
    pub stops: u32,
    /// Seconds spent stopped there, all told.
    pub secs: f32,
}

/// Fewer stops than this at a spot could be chance.
const PLACE_STOPS: u32 = 3;
const PLACE_M: f32 = 1.2;
/// Time spent in a cell before it shows as walked over.
const WORN_SECS: f32 = 10.0;

/// A furniture guess, waiting for confirmation.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub item: Item,
    /// 0..1
    pub sure: f32,
    pub why: String,
}

impl Learner {
    /// Takes one moment's people. `dt` is the time since the last call.
    pub fn observe(&mut self, people: &[(u32, Estimate, f32)], now: f64, dt: f32) {
        let dt = dt.clamp(0.0, 5.0);
        self.seconds += f64::from(dt);
        for (id, at, breath) in people {
            // Only placements from two or more sensors are good enough to learn from.
            if at.nodes < 2 || !at.x.is_finite() || !at.z.is_finite() {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)]
            let key = ((at.x / CELL).floor() as i32, (at.z / CELL).floor() as i32);
            *self.cells.entry(key).or_insert(0.0) += dt;
            let f = self.follow.entry(*id).or_insert(Follow { x: at.x, z: at.z, anchor: (at.x, at.z), since: now, last: now, breath_sum: 0.0, breath_n: 0, sum: (0.0, 0.0, 0) });
            // Smooth out jitter.
            f.x += (at.x - f.x) * 0.3;
            f.z += (at.z - f.z) * 0.3;
            f.last = now;
            f.sum = (f.sum.0 + at.x, f.sum.1 + at.z, f.sum.2 + 1);
            if *breath > 0.0 {
                f.breath_sum += breath;
                f.breath_n += 1;
            }
            if (f.x - f.anchor.0).hypot(f.z - f.anchor.1) > STILL_M {
                let done = *f;
                self.close(done, now);
                let f = self.follow.get_mut(id).expect("present");
                *f = Follow { x: f.x, z: f.z, anchor: (f.x, f.z), since: now, last: now, breath_sum: 0.0, breath_n: 0, sum: (0.0, 0.0, 0) };
            }
        }
        // People not seen for 30 s have left.
        let gone: Vec<u32> = self.follow.iter().filter(|(_, f)| now - f.last > 30.0).map(|(k, _)| *k).collect();
        for k in gone {
            if let Some(f) = self.follow.remove(&k) {
                self.close(f, f.last);
            }
        }
    }

    /// Ends everyone's current stop (when the view closes).
    pub fn finish(&mut self) {
        let all: Vec<Follow> = self.follow.values().copied().collect();
        for f in all {
            self.close(f, f.last);
        }
        self.follow.clear();
    }

    fn close(&mut self, f: Follow, end: f64) {
        #[allow(clippy::cast_possible_truncation)]
        let secs = (end - f.since) as f32;
        let breath = if f.breath_n > 0 { f.breath_sum / f.breath_n as f32 } else { 0.0 };
        // Asleep: long, and breathing slow (awake people at rest breathe faster, 14-20/min).
        let rest = if secs >= 1200.0 && (6.0..=14.0).contains(&breath) {
            Rest::Lying
        } else if secs >= 240.0 {
            Rest::Sitting
        } else if secs >= 20.0 {
            Rest::Standing
        } else {
            return;
        };
        #[allow(clippy::cast_precision_loss)]
        let (x, z) = if f.sum.2 > 0 { (f.sum.0 / f.sum.2 as f32, f.sum.1 / f.sum.2 as f32) } else { f.anchor };
        let company = self.follow.values().filter(|o| (o.anchor.0 - x).hypot(o.anchor.1 - z) < 2.5 && o.since < end && o.last > f.since && (o.anchor.0 - x).abs() + (o.anchor.1 - z).abs() > 1e-3).count();
        if self.stops.len() >= MAX_STOPS {
            self.stops.remove(0);
        }
        self.stops.push(Stop { x, z, secs, rest, start: f.since, company: u8::try_from(company).unwrap_or(u8::MAX) });
    }

    /// The room's size from where people went and where the sensors are: (width, depth), or
    /// None before there's enough to go on.
    #[must_use]
    pub fn room_size(&self, sensors: &[(f32, f32)]) -> Option<(f32, f32)> {
        let total: f32 = self.cells.values().sum();
        if total < 600.0 {
            return None;
        }
        // Ignore the rarest 2% of time at each edge: stray placements, not walls.
        let edge = |axis: usize, high: bool| -> f32 {
            let mut v: Vec<(i32, f32)> = self.cells.iter().map(|(k, t)| (if axis == 0 { k.0 } else { k.1 }, *t)).collect();
            v.sort_by_key(|(c, _)| if high { -c } else { *c });
            let mut acc = 0.0;
            for (c, t) in &v {
                acc += t;
                if acc >= total * 0.02 {
                    #[allow(clippy::cast_precision_loss)]
                    return if high { (*c + 1) as f32 * CELL } else { *c as f32 * CELL };
                }
            }
            0.0
        };
        let mut w = edge(0, true) + WALL_GAP;
        let mut d = edge(1, true) + WALL_GAP;
        for (x, z) in sensors {
            w = w.max(*x + 0.05);
            d = d.max(*z + 0.05);
        }
        let _ = (edge(0, false), edge(1, false));
        Some((w.clamp(1.5, 40.0), d.clamp(1.5, 40.0)))
    }

    /// Where people repeatedly stop, busiest first (at most 20). Used outdoors, where there's
    /// no furniture to guess.
    #[must_use]
    pub fn places(&self) -> Vec<Place> {
        let mut all: Vec<Place> = Vec::new();
        for s in &self.stops {
            if let Some(p) = all.iter_mut().find(|p| (p.x - s.x).hypot(p.z - s.z) <= PLACE_M) {
                #[allow(clippy::cast_precision_loss)]
                let n = p.stops as f32;
                (p.x, p.z) = ((p.x * n + s.x) / (n + 1.0), (p.z * n + s.z) / (n + 1.0));
                p.stops += 1;
                p.secs += s.secs;
            } else {
                all.push(Place { x: s.x, z: s.z, stops: 1, secs: s.secs });
            }
        }
        all.retain(|p| p.stops >= PLACE_STOPS);
        all.sort_by_key(|p| std::cmp::Reverse(p.stops));
        all.truncate(20);
        all
    }

    /// Cells people have spent time in or passed through often: (middle x, middle z, 0..1 how
    /// much), the most used 1500.
    #[must_use]
    pub fn worn(&self) -> Vec<(f32, f32, f32)> {
        let mut v: Vec<(&(i32, i32), f32)> = self.cells.iter().filter(|(_, t)| **t >= WORN_SECS).map(|(k, t)| (k, *t)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v.truncate(1500);
        #[allow(clippy::cast_precision_loss)]
        v.into_iter().map(|((c, r), t)| ((*c as f32 + 0.5) * CELL, (*r as f32 + 0.5) * CELL, (t / 300.0).min(1.0))).collect()
    }

    /// Furniture guesses for a room of this size, surest first.
    #[must_use]
    pub fn guesses(&self, width: f32, depth: f32) -> Vec<Guess> {
        let mut out = Vec::new();
        for rest in [Rest::Lying, Rest::Sitting, Rest::Standing] {
            let stops: Vec<Stop> = self.stops.iter().copied().filter(|s| s.rest == rest).collect();
            for group in clusters(&stops, if rest == Rest::Standing { 0.7 } else { 0.9 }) {
                if let Some(g) = guess_one(rest, &group, width, depth, &self.stops) {
                    out.push(g);
                }
            }
        }
        // A standing cluster that sits right where a bed or desk was found is the same thing.
        let mut kept: Vec<Guess> = Vec::new();
        out.sort_by(|a, b| b.sure.total_cmp(&a.sure));
        for g in out {
            if !kept.iter().any(|k| overlap(&k.item, &g.item) > 0.4) {
                kept.push(g);
            }
        }
        kept
    }

    /// Plain text for saving between runs.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut s = format!("learned {}\n", self.seconds);
        for st in &self.stops {
            let _ = writeln!(s, "stop {} {} {} {} {} {}", st.x, st.z, st.secs, st.rest.word(), st.start, st.company);
        }
        for ((c, r), t) in &self.cells {
            let _ = writeln!(s, "cell {c} {r} {t}");
        }
        s
    }

    #[must_use]
    pub fn from_text(text: &str) -> Learner {
        let mut l = Learner::default();
        for line in text.lines().take(MAX_STOPS + 200_000) {
            let f: Vec<&str> = line.split_whitespace().collect();
            let n = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
            match f.first().copied() {
                Some("learned") => l.seconds = n(1).unwrap_or(0.0).max(0.0),
                Some("stop") if l.stops.len() < MAX_STOPS => {
                    let rest = match f.get(4).copied() {
                        Some("lying") => Rest::Lying,
                        Some("sitting") => Rest::Sitting,
                        Some("standing") => Rest::Standing,
                        _ => continue,
                    };
                    #[allow(clippy::cast_possible_truncation)]
                    if let (Some(x), Some(z), Some(secs), Some(start)) = (n(1), n(2), n(3), n(5)) {
                        l.stops.push(Stop { x: x as f32, z: z as f32, secs: (secs as f32).max(0.0), rest, start, company: n(6).map_or(0, |c| c.clamp(0.0, 255.0) as u8) });
                    }
                }
                Some("cell") => {
                    #[allow(clippy::cast_possible_truncation)]
                    if let (Some(c), Some(r), Some(t)) = (n(1), n(2), n(3)) {
                        if c.abs() < 1000.0 && r.abs() < 1000.0 {
                            l.cells.insert((c as i32, r as i32), (t as f32).max(0.0));
                        }
                    }
                }
                _ => {}
            }
        }
        l
    }
}

/// Groups stops that are within `gap` metres of each other (chained).
fn clusters(stops: &[Stop], gap: f32) -> Vec<Vec<Stop>> {
    let mut left: Vec<Stop> = stops.to_vec();
    let mut out = Vec::new();
    while let Some(first) = left.pop() {
        let mut group = vec![first];
        let mut i = 0;
        while i < group.len() {
            let g = group[i];
            let (near, far): (Vec<Stop>, Vec<Stop>) = left.into_iter().partition(|s| (s.x - g.x).hypot(s.z - g.z) <= gap);
            left = far;
            group.extend(near);
            i += 1;
        }
        out.push(group);
    }
    out
}

/// Which wall is nearest: 0 left (x=0), 1 right (x=w), 2 back (z=0), 3 front (z=d), and how far.
fn nearest_wall(x: f32, z: f32, w: f32, d: f32) -> (u8, f32) {
    [(0u8, x), (1, w - x), (2, z), (3, d - z)].into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, x))
}

/// An item `along` long and `deep` deep standing against `wall`, centred on `pos` along it.
fn against_wall(kind: Kind, wall: u8, pos: f32, along: f32, deep: f32, w: f32, d: f32) -> Item {
    let (_, _, h) = kind.default_size();
    let mut it = match wall {
        0 => Item { kind, x: deep / 2.0, z: pos, w: deep, d: along, h },
        1 => Item { kind, x: w - deep / 2.0, z: pos, w: deep, d: along, h },
        2 => Item { kind, x: pos, z: deep / 2.0, w: along, d: deep, h },
        _ => Item { kind, x: pos, z: d - deep / 2.0, w: along, d: deep, h },
    };
    it.x = it.x.clamp(it.w / 2.0, (w - it.w / 2.0).max(it.w / 2.0));
    it.z = it.z.clamp(it.d / 2.0, (d - it.d / 2.0).max(it.d / 2.0));
    it
}

fn overlap(a: &Item, b: &Item) -> f32 {
    let ox = ((a.x + a.w / 2.0).min(b.x + b.w / 2.0) - (a.x - a.w / 2.0).max(b.x - b.w / 2.0)).max(0.0);
    let oz = ((a.z + a.d / 2.0).min(b.z + b.d / 2.0) - (a.z - a.d / 2.0).max(b.z - b.d / 2.0)).max(0.0);
    let small = (a.w * a.d).min(b.w * b.d).max(1e-3);
    ox * oz / small
}

/// How sure, from how much evidence there is compared with what's needed.
fn sureness(have: f32, needed: f32, pattern: f32) -> f32 {
    ((1.0 - (-have / needed).exp()) * pattern).clamp(0.05, 0.95)
}

#[allow(clippy::too_many_lines)]
fn guess_one(rest: Rest, g: &[Stop], w: f32, d: f32, all: &[Stop]) -> Option<Guess> {
    #[allow(clippy::cast_precision_loss)]
    let n = g.len() as f32;
    let total: f32 = g.iter().map(|s| s.secs).sum();
    let cx = g.iter().map(|s| s.x * s.secs).sum::<f32>() / total.max(1e-3);
    let cz = g.iter().map(|s| s.z * s.secs).sum::<f32>() / total.max(1e-3);
    let (minx, maxx) = g.iter().fold((f32::MAX, f32::MIN), |(a, b), s| (a.min(s.x), b.max(s.x)));
    let (minz, maxz) = g.iter().fold((f32::MAX, f32::MIN), |(a, b), s| (a.min(s.z), b.max(s.z)));
    let (wall, dist) = nearest_wall(cx, cz, w, d);
    let along_spread = if wall < 2 { maxz - minz } else { maxx - minx };
    let along_pos = if wall < 2 { cz } else { cx };
    let hours = total / 3600.0;
    match rest {
        Rest::Lying => {
            if total < 1800.0 {
                return None;
            }
            let two = g.iter().any(|s| s.company > 0);
            let (bw, bl, name) = if two && along_spread > 0.9 {
                (1.93, 2.03, "king")
            } else if two || along_spread > 0.6 {
                (1.52, 2.03, "queen")
            } else if along_spread > 0.3 {
                (1.37, 1.91, "full")
            } else {
                (0.99, 1.91, "twin")
            };
            // Head against the nearest wall: the bed sticks out from it.
            let mut it = against_wall(Kind::Bed, wall, along_pos, bw, bl, w, d);
            it.h = 0.55;
            Some(Guess { item: it, sure: sureness(total, 3.0 * 3600.0, 0.95), why: format!("Someone slept here: {hours:.1} h lying still with slow breathing ({name} size{})", if two { ", two people at once" } else { "" }) })
        }
        Rest::Sitting => {
            if total < 1200.0 {
                return None;
            }
            let together = g.iter().filter(|s| s.company > 0).count();
            if dist > 1.2 && together * 2 >= g.len() {
                let mut it = Item::new(Kind::Table, cx, cz);
                it.w = (maxx - minx + 0.9).clamp(0.8, 2.4);
                it.d = (maxz - minz + 0.8).clamp(0.7, 1.2);
                return Some(Guess { item: it, sure: sureness(total, 2.0 * 3600.0, 0.7), why: format!("People sat together away from the walls ({hours:.1} h)") });
            }
            if dist > 1.6 {
                // Sitting in the open alone: a sofa or armchair facing something.
                let mut it = Item::new(Kind::Sofa, cx, cz);
                it.w = (along_spread + 1.2).clamp(0.9, 2.6);
                return Some(Guess { item: it, sure: sureness(total, 3.0 * 3600.0, 0.55), why: format!("Long sitting in the middle of the room ({hours:.1} h)") });
            }
            // A desk between the person and the wall; the chair where they sit.
            let deep = (dist - 0.45).clamp(0.5, 0.8);
            let desk = against_wall(Kind::Desk, wall, along_pos, (along_spread + 0.9).clamp(1.0, 2.4), deep, w, d);
            Some(Guess { item: desk, sure: sureness(total, 2.0 * 3600.0, 0.85), why: format!("Someone sat facing this wall for {hours:.1} h in {n:.0} sittings") })
        }
        Rest::Standing => {
            if g.len() < 5 || dist > 1.0 {
                return None;
            }
            #[allow(clippy::cast_precision_loss)]
            let typical = {
                let mut v: Vec<f32> = g.iter().map(|s| s.secs).collect();
                v.sort_by(f32::total_cmp);
                v[v.len() / 2]
            };
            if along_spread >= 1.0 {
                let it = against_wall(Kind::Counter, wall, along_pos, (along_spread + 0.6).clamp(1.2, 6.0), 0.62, w, d);
                return Some(Guess { item: it, sure: sureness(n, 15.0, 0.8), why: format!("{n:.0} standing stops spread {along_spread:.1} m along this wall, like at a counter") });
            }
            let near_bed = all.iter().any(|s| s.rest == Rest::Lying && (s.x - cx).hypot(s.z - cz) < 4.0);
            if typical <= 90.0 && near_bed {
                let it = against_wall(Kind::Dresser, wall, along_pos, 1.2, 0.5, w, d);
                return Some(Guess { item: it, sure: sureness(n, 12.0, 0.6), why: format!("{n:.0} short stops at this wall near the bed, like at a dresser") });
            }
            if (90.0..=480.0).contains(&typical) {
                let it = against_wall(Kind::Coffee, wall, along_pos, 0.9, 0.55, w, d);
                return Some(Guess { item: it, sure: sureness(n, 12.0, 0.65), why: format!("{n:.0} stops of about {:.0} min at one spot by the wall, like making coffee", typical / 60.0) });
            }
            let it = against_wall(Kind::Cabinet, wall, along_pos, 0.9, 0.45, w, d);
            Some(Guess { item: it, sure: sureness(n, 15.0, 0.4), why: format!("{n:.0} short stops at one spot by the wall: a cabinet or shelf?") })
        }
    }
}

/// Adds a confirmed guess to the room, keeping it inside.
pub fn confirm(room: &mut Room, g: &Guess) {
    if room.items.len() < crate::room::MAX_ITEMS {
        room.items.push(g.item);
        room.tidy();
    }
}

// ---------------------------------------------------------------- distance in feet

pub const FEET_PER_M: f32 = 3.280_84;

/// Distance between two people in feet, and how far off it could be (both placements' doubt).
#[must_use]
pub fn feet_between(a: &Estimate, b: &Estimate) -> (f32, f32) {
    let d = (a.x - b.x).hypot(a.z - b.z) * FEET_PER_M;
    let plus = a.radius.hypot(b.radius) * FEET_PER_M;
    (d, plus)
}

/// "12 ft away (± 4 ft)".
#[must_use]
pub fn feet_text(a: &Estimate, b: &Estimate) -> String {
    let (d, plus) = feet_between(a, b);
    format!("{:.0} ft away (\u{b1} {:.0} ft)", d.round(), plus.round().max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, z: f32) -> Estimate {
        Estimate { x, z, radius: 0.6, nodes: 3 }
    }

    /// Feeds `secs` seconds of someone staying at (x, z) with this breathing, once a second.
    fn stay(l: &mut Learner, t: &mut f64, id: u32, x: f32, z: f32, secs: u32, breath: f32) {
        for i in 0..secs {
            let wobble = if i % 2 == 0 { 0.05 } else { -0.05 };
            l.observe(&[(id, at(x + wobble, z), breath)], *t, 1.0);
            *t += 1.0;
        }
    }

    fn walk(l: &mut Learner, t: &mut f64, id: u32, from: (f32, f32), to: (f32, f32)) {
        for i in 0..=20 {
            let k = i as f32 / 20.0;
            l.observe(&[(id, at(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k), 0.0)], *t, 1.0);
            *t += 1.0;
        }
    }

    /// A day in a 5 x 4 m bedroom-office: sleeping by the back wall, working at a desk on the
    /// right wall, coffee in the front-left corner.
    fn day() -> Learner {
        let mut l = Learner::default();
        let mut t = 0.0;
        let bed = (2.0, 1.0);
        let desk = (4.3, 2.5);
        let coffee = (0.6, 3.5);
        stay(&mut l, &mut t, 1, bed.0, bed.1, 7 * 3600, 12.0);
        for _ in 0..6 {
            walk(&mut l, &mut t, 1, bed, coffee);
            stay(&mut l, &mut t, 1, coffee.0, coffee.1, 180, 15.0);
            walk(&mut l, &mut t, 1, coffee, desk);
            stay(&mut l, &mut t, 1, desk.0, desk.1, 3600, 15.0);
            walk(&mut l, &mut t, 1, desk, bed);
        }
        l.finish();
        l
    }

    #[test]
    fn a_day_of_living_teaches_the_room() {
        let l = day();
        let (w, d) = l.room_size(&[(0.1, 0.1), (4.9, 0.1)]).unwrap();
        assert!((4.6..=5.4).contains(&w), "width {w}");
        assert!((3.6..=4.4).contains(&d), "depth {d}");
        let g = l.guesses(w, d);
        let kinds: Vec<Kind> = g.iter().map(|g| g.item.kind).collect();
        assert!(kinds.contains(&Kind::Bed), "{g:#?}");
        assert!(kinds.contains(&Kind::Desk), "{g:#?}");
        assert!(kinds.contains(&Kind::Coffee), "{g:#?}");
        let bed = g.iter().find(|g| g.item.kind == Kind::Bed).unwrap();
        assert!(bed.item.z - bed.item.d / 2.0 < 0.05, "head against the back wall: {:?}", bed.item);
        assert!(bed.sure > 0.8, "seven hours of sleep is good evidence");
        let desk = g.iter().find(|g| g.item.kind == Kind::Desk).unwrap();
        assert!(desk.item.x + desk.item.w / 2.0 > w - 0.05, "desk against the right wall: {:?}", desk.item);
        for gg in &g {
            assert!(gg.item.x - gg.item.w / 2.0 >= -1e-3 && gg.item.x + gg.item.w / 2.0 <= w + 1e-3, "inside the room: {gg:?}");
        }
    }

    #[test]
    fn an_empty_space_stays_empty() {
        let mut l = Learner::default();
        assert!(l.room_size(&[]).is_none());
        assert!(l.guesses(5.0, 4.0).is_empty());
        // Walking through without stopping teaches size but no furniture.
        let mut t = 0.0;
        for _ in 0..40 {
            walk(&mut l, &mut t, 1, (0.5, 0.5), (4.5, 3.5));
            walk(&mut l, &mut t, 1, (4.5, 3.5), (0.5, 0.5));
        }
        l.finish();
        assert!(l.guesses(5.0, 4.0).is_empty());
    }

    #[test]
    fn one_sensor_placements_are_ignored_and_text_round_trips() {
        let mut l = Learner::default();
        l.observe(&[(1, Estimate { x: 1.0, z: 1.0, radius: 2.5, nodes: 1 }, 0.0)], 0.0, 1.0);
        assert!(l.cells.is_empty());
        let l = day();
        let back = Learner::from_text(&l.to_text());
        assert_eq!(back.stops.len(), l.stops.len());
        assert_eq!(back.cells.len(), l.cells.len());
        assert!(Learner::from_text("stop NaN 1 1 lying 0 0\ncell 99999 1 1\nrubbish").stops.is_empty());
    }

    #[test]
    fn two_sleepers_make_a_bigger_bed() {
        let mut l = Learner::default();
        let mut t = 0.0;
        for _ in 0..(5 * 3600) {
            l.observe(&[(1, at(1.6, 1.0), 12.0), (2, at(2.4, 1.0), 13.0)], t, 1.0);
            t += 1.0;
        }
        l.finish();
        let g = l.guesses(5.0, 4.0);
        let bed = g.iter().find(|g| g.item.kind == Kind::Bed).unwrap();
        assert!(bed.item.w >= 1.5, "{:?}", bed.item);
        assert_eq!(g.iter().filter(|g| g.item.kind == Kind::Bed).count(), 1);
    }

    #[test]
    fn places_need_repeated_stops() {
        let l = day();
        let p = l.places();
        assert!(p.iter().any(|p| (p.x - 4.3).hypot(p.z - 2.5) < 0.5 && p.stops >= 6), "{p:?}");
        assert!(p.iter().all(|p| p.stops >= 3));
        assert!(!l.worn().is_empty());
        assert!(Learner::default().places().is_empty() && Learner::default().worn().is_empty());
    }

    #[test]
    fn feet() {
        let (d, plus) = feet_between(&at(0.0, 0.0), &at(3.0, 4.0));
        assert!((d - 16.4).abs() < 0.1);
        assert!(plus > 2.0);
        assert_eq!(feet_text(&at(0.0, 0.0), &at(3.0, 4.0)), "16 ft away (\u{b1} 3 ft)");
    }
}
