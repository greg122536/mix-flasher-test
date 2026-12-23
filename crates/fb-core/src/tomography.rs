//! Where people are, from the radio paths between the router and each sensor (the idea RuView
//! calls tomography, known elsewhere as radio tomographic imaging).
//!
//! Each sensor listens to the router, so there's a straight radio path between them. A person
//! changes the signal on any path that passes close to them (inside a thin ellipse around the
//! line). So:
//! - paths that are busy say "someone is near this line";
//! - paths that are quiet say "nobody is near this line", which matters just as much;
//! - where busy paths cross and no quiet path runs, that's where the person is.
//!
//! Furniture, rubble, a wall or anything else that doesn't move is part of each path's normal
//! signal: only changes count (movement, or the rhythm of breathing). So a person under a table
//! or under debris still shows if the signal gets through to them at all.
//!
//! Accuracy depends on the number of paths and how they cross. With one router and three sensors,
//! expect about a metre. Every extra sensor adds a path; sensors spread around the person (not all
//! on one side) help most.

use crate::room::{Kind, Room};
use std::collections::BTreeMap;

/// How much detail to work at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Detail {
    /// Fine grid, quick to react, with the body figure drawn: lively but jumpier.
    #[default]
    Full,
    /// Coarse grid, averaged over longer, just a spot and a circle: steadier and more honest
    /// about where someone is.
    Steady,
}

impl Detail {
    /// Grid cell size in metres.
    pub fn cell(self) -> f32 {
        match self {
            Detail::Full => 0.2,
            Detail::Steady => 0.4,
        }
    }
    /// How far (metres of extra path length) a person can be off a path and still change it.
    pub fn lambda(self) -> f32 {
        match self {
            Detail::Full => 0.4,
            Detail::Steady => 0.55,
        }
    }
    /// Seconds over which path readings are averaged.
    pub fn average_secs(self) -> f32 {
        match self {
            Detail::Full => 0.3,
            Detail::Steady => 8.0,
        }
    }
}

/// One radio path: router to sensor, on the floor plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub node: u8,
    pub from: (f32, f32),
    pub to: (f32, f32),
}

/// The paths for a room: from the first router placed on the plan to each sensor.
/// (A sensor only listens to the router it's connected to; place that one.)
pub fn links(room: &Room) -> Vec<Link> {
    let Some(r) = room.items.iter().find(|i| i.kind == Kind::Router) else { return Vec::new() };
    room.nodes
        .iter()
        .filter(|n| (n.pos.x - r.x).hypot(n.pos.z - r.z) > 0.3)
        .map(|n| Link { node: n.id, from: (r.x, r.z), to: (n.pos.x, n.pos.z) })
        .collect()
}

/// Is a point close enough to a path to change it? Returns a weight (0 if not).
fn weight(l: &Link, x: f32, z: f32, lambda: f32) -> f32 {
    let d = (l.to.0 - l.from.0).hypot(l.to.1 - l.from.1);
    let excess = (x - l.from.0).hypot(z - l.from.1) + (x - l.to.0).hypot(z - l.to.1) - d;
    if excess < lambda {
        // Longer paths spread their change over more ground, so each spot counts for less.
        1.0 / d.max(0.5).sqrt()
    } else {
        0.0
    }
}

/// A picture over the floor: 0..1 for how likely someone is in each cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Heat {
    pub cell: f32,
    pub cols: usize,
    pub rows: usize,
    pub v: Vec<f32>,
}

impl Heat {
    pub fn at(&self, c: usize, r: usize) -> f32 {
        self.v[r * self.cols + c]
    }
    /// Cell centre on the floor.
    #[allow(clippy::cast_precision_loss)]
    pub fn centre(&self, c: usize, r: usize) -> (f32, f32) {
        ((c as f32 + 0.5) * self.cell, (r as f32 + 0.5) * self.cell)
    }
}

/// Builds the picture from each path's reading (0 quiet .. 1 very busy).
///
/// Busy paths add to the cells near them; quiet paths take away from theirs (half as strongly,
/// as a quiet path can also mean the signal didn't reach). Needs two paths at least.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub fn heat(room: &Room, links: &[Link], busy: &BTreeMap<u8, f32>, detail: Detail) -> Option<Heat> {
    let used: Vec<(&Link, f32)> = links.iter().filter_map(|l| busy.get(&l.node).filter(|b| b.is_finite()).map(|b| (l, b.clamp(0.0, 1.0)))).collect();
    if used.len() < 2 {
        return None;
    }
    // Coarser cells for big outdoor areas, so it stays quick on a Raspberry Pi.
    let mut cell = detail.cell();
    while (room.width / cell) * (room.depth / cell) > 6000.0 {
        cell *= 1.5;
    }
    let lambda = detail.lambda().max(cell * 0.75);
    let cols = ((room.width / cell).ceil() as usize).max(1);
    let rows = ((room.depth / cell).ceil() as usize).max(1);
    let mut v = vec![0.0f32; cols * rows];
    for r in 0..rows {
        for c in 0..cols {
            let (x, z) = ((c as f32 + 0.5) * cell, (r as f32 + 0.5) * cell);
            let (mut s, mut paths) = (0.0, 0.0f32);
            for (l, b) in &used {
                let w = weight(l, x, z, lambda);
                if w > 0.0 {
                    s += w * (b - 0.5 * (1.0 - b));
                    paths += 1.0;
                }
            }
            // Every path starts at the router, so cells there sit on all of them and would always
            // win. Dividing by the square root of the paths through a cell evens that out.
            v[r * cols + c] = if paths > 0.0 { (s / paths.sqrt()).max(0.0) } else { 0.0 };
        }
    }
    let top = v.iter().copied().fold(0.0f32, f32::max);
    if top <= 1e-6 {
        return Some(Heat { cell, cols, rows, v });
    }
    v.iter_mut().for_each(|x| *x /= top);
    Some(Heat { cell, cols, rows, v })
}

/// A likely spot for a person: centre, uncertainty radius (metres), strength 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub strength: f32,
}

/// The brightest separate spots, up to `max`: each is the weighted centre of the bright cells
/// around a peak, and its radius is how spread out they are.
#[allow(clippy::cast_precision_loss)]
pub fn spots(h: &Heat, max: usize) -> Vec<Spot> {
    let mut order: Vec<usize> = (0..h.v.len()).filter(|i| h.v[*i] >= 0.5).collect();
    order.sort_by(|a, b| h.v[*b].total_cmp(&h.v[*a]));
    let mut out: Vec<Spot> = Vec::new();
    let apart = 1.5f32.max(h.cell * 3.0);
    for i in order {
        if out.len() >= max {
            break;
        }
        let (c, r) = (i % h.cols, i / h.cols);
        let (px, pz) = h.centre(c, r);
        if out.iter().any(|s| (s.x - px).hypot(s.z - pz) < apart) {
            continue;
        }
        // Weighted centre and spread of the bright cells near this peak.
        let peak = h.v[i];
        let (mut sw, mut sx, mut sz) = (0.0, 0.0, 0.0);
        let mut cells = Vec::new();
        for (j, val) in h.v.iter().enumerate() {
            let (x, z) = h.centre(j % h.cols, j / h.cols);
            if *val >= peak * 0.7 && (x - px).hypot(z - pz) < apart {
                sw += val;
                sx += x * val;
                sz += z * val;
                cells.push((x, z, *val));
            }
        }
        let (cx, cz) = (sx / sw, sz / sw);
        let spread = (cells.iter().map(|(x, z, w)| w * ((x - cx).powi(2) + (z - cz).powi(2))).sum::<f32>() / sw).sqrt();
        out.push(Spot { x: cx, z: cz, radius: (spread * 2.0).max(h.cell).max(0.3), strength: peak });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{Item, Node, V3};

    /// Router in one corner, sensors spread around the other walls.
    fn room() -> Room {
        let mut r = Room { width: 5.0, depth: 4.0, ..Room::default() };
        r.items.push(Item::new(Kind::Router, 0.3, 0.3));
        for (id, x, z) in [(1u8, 4.8, 0.3), (2, 4.8, 3.8), (3, 0.3, 3.8), (4, 2.5, 3.8), (5, 4.8, 2.0)] {
            r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: 0.0 });
        }
        r
    }

    /// Path readings a person at (x, z) would cause: busy on paths near them, quiet elsewhere.
    fn readings(r: &Room, x: f32, z: f32) -> BTreeMap<u8, f32> {
        links(r).iter().map(|l| (l.node, if weight(l, x, z, 0.3) > 0.0 { 0.9 } else { 0.05 })).collect()
    }

    #[test]
    fn no_router_or_too_few_paths_gives_nothing() {
        let mut r = room();
        r.items.clear();
        assert!(links(&r).is_empty());
        let r = room();
        let one: BTreeMap<u8, f32> = [(1u8, 1.0)].into();
        assert!(heat(&r, &links(&r), &one, Detail::Full).is_none());
    }

    #[test]
    fn a_person_where_paths_cross_is_found_close_to_where_they_are() {
        let r = room();
        let l = links(&r);
        // On the router->N2 diagonal, which also passes near other paths.
        for (x, z) in [(2.6, 2.1), (1.6, 1.3)] {
            let h = heat(&r, &l, &readings(&r, x, z), Detail::Full).unwrap();
            let s = spots(&h, 4);
            assert!(!s.is_empty());
            let err = (s[0].x - x).hypot(s[0].z - z);
            assert!(err < 1.2, "person at ({x}, {z}) found at ({}, {}), {err:.2} m off", s[0].x, s[0].z);
        }
    }

    /// Average error over a grid of places in the room, for 3 and 5 sensors and both details.
    #[allow(clippy::cast_precision_loss)]
    fn mean_error(r: &Room, detail: Detail) -> (f32, f32) {
        let l = links(r);
        let (mut sum, mut n, mut missed) = (0.0f32, 0.0f32, 0.0f32);
        for i in 1..10 {
            for j in 1..8 {
                let (x, z) = (r.width * i as f32 / 10.0, r.depth * j as f32 / 8.0);
                let b = readings(r, x, z);
                if b.values().all(|v| *v < 0.5) {
                    continue; // on no path at all: invisible to any method
                }
                n += 1.0;
                match heat(r, &l, &b, detail).map(|h| spots(&h, 1)).and_then(|s| s.first().copied()) {
                    Some(s) => sum += (s.x - x).hypot(s.z - z),
                    None => missed += 1.0,
                }
            }
        }
        (sum / (n - missed).max(1.0), missed / n.max(1.0))
    }

    #[test]
    fn accuracy_improves_with_more_sensors() {
        let five = room();
        let mut three = room();
        three.nodes.retain(|n| n.id <= 3);
        let (e5, m5) = mean_error(&five, Detail::Full);
        let (e3, _) = mean_error(&three, Detail::Full);
        let (s5, _) = mean_error(&five, Detail::Steady);
        println!("mean error: 3 sensors {e3:.2} m, 5 sensors {e5:.2} m (steady {s5:.2} m), missed {:.0}%", m5 * 100.0);
        assert!(e5 < 0.8 && e5 < e3 && s5 < 0.7 && m5 < 0.1);
    }

    #[test]
    fn quiet_paths_rule_places_out() {
        let r = room();
        let l = links(&r);
        let all_quiet: BTreeMap<u8, f32> = l.iter().map(|k| (k.node, 0.0)).collect();
        let h = heat(&r, &l, &all_quiet, Detail::Full).unwrap();
        assert!(h.v.iter().all(|v| *v == 0.0), "nothing busy, nobody anywhere");
        assert!(spots(&h, 4).is_empty());
    }

    #[test]
    fn steady_detail_uses_bigger_cells_and_big_areas_stay_small() {
        let r = room();
        let l = links(&r);
        let b = readings(&r, 2.5, 2.0);
        let full = heat(&r, &l, &b, Detail::Full).unwrap();
        let steady = heat(&r, &l, &b, Detail::Steady).unwrap();
        assert!(steady.cell > full.cell && steady.v.len() < full.v.len());
        let mut woods = room();
        (woods.width, woods.depth) = (300.0, 300.0);
        let h = heat(&woods, &links(&woods), &b, Detail::Full).unwrap();
        assert!(h.v.len() <= 6000, "{} cells", h.v.len());
    }

    #[test]
    fn broken_readings_are_ignored() {
        let r = room();
        let l = links(&r);
        let mut b = readings(&r, 2.5, 2.0);
        b.insert(1, f32::NAN);
        b.insert(99, 1.0);
        let h = heat(&r, &l, &b, Detail::Full).unwrap();
        assert!(h.v.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    }
}
