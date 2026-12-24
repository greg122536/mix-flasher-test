//! The live sensing hub: collects packets from every node (over WiFi or a USB cord), keeps what the
//! viewer needs, and turns it into what to draw. Used by the desktop window and the Raspberry Pi.

use crate::locate::DeviceKind;
use crate::render::{Live, PersonView};
use crate::room::{estimate_person, Estimate, Room, WalkMap};
use crate::ruview::{parse, Packet};
use crate::tomography::{self, Detail, Heat};
use crate::vitals::{self, Alert, Check, History, PersonVitals, Rate};
use std::collections::{BTreeMap, VecDeque};

/// A node is "live" if heard from within this many seconds.
pub const LIVE_SECS: f64 = 5.0;
/// CSI history kept per node for the heatmap.
pub const HISTORY: usize = 120;

#[derive(Debug, Clone, Default)]
pub struct NodeLive {
    pub last_seen: f64,
    pub packets: u64,
    /// Packets per second, smoothed.
    pub rate: f32,
    pub rssi: i8,
    /// 0..1.
    pub motion: f32,
    pub presence: bool,
    pub breathing_bpm: f32,
    pub heart_bpm: f32,
    pub persons: u8,
    pub fall: bool,
    /// Last CSI amplitudes, oldest first.
    pub csi: VecDeque<Vec<f32>>,
    /// How the node reached us: "wifi" or "usb".
    pub via: &'static str,
    /// Latest raw motion energy from a vitals packet (no fixed scale).
    energy: Option<f32>,
    /// Recent peak of `energy`, decaying slowly.
    energy_peak: f32,
    /// Packets counted since `window_start`, for the rate.
    window_count: u32,
    window_start: f64,
    /// Signal history for working out each person's breathing and heart rate here.
    pub history: History,
    /// The people this node can tell apart, strongest first (worked out about once a second).
    pub found: Vec<PersonVitals>,
    found_at: f64,
    /// Last time a breathing rhythm was picked up, for the pause alert.
    breath_seen: f64,
    /// Movement worked out from the raw frames themselves (frame-to-frame change), so it reacts
    /// within a tenth of a second instead of waiting for the once-a-second summary packet.
    fast_energy: f32,
    fast_peak: f32,
    fast_at: f64,
}

/// Raw frames newer than this (seconds) drive movement directly.
const FAST_FRESH: f64 = 0.5;

/// Seconds a rescue search listens before giving its answer.
pub const SEARCH_SECS: f64 = 45.0;
/// Most people drawn at once. There's no limit in the counting; this keeps the screen readable.
pub const MAX_PEOPLE: usize = 32;
/// Two nodes this close (metres) hearing the same breathing speed are taken to hear one person.
pub const SAME_PERSON_M: f32 = 6.0;
/// Breathing not picked up for this long while someone is present raises an alert.
pub const PAUSE_SECS: f64 = 20.0;

/// A person kept between frames so their label (P1, P2...) stays with them.
#[derive(Debug, Clone, Copy)]
struct Track {
    id: u32,
    x: f32,
    z: f32,
    seen: f64,
}

/// One sensor's answer in a rescue search.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub node: u8,
    pub check: Check,
    pub reason: &'static str,
    pub breathing: Option<Rate>,
    pub heart: Option<Rate>,
    /// How many separate breathing rhythms it heard.
    pub people: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchStatus {
    /// Seconds still to listen; 0 when the answer is final.
    pub remaining: f64,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Default)]
pub struct Hub {
    pub nodes: BTreeMap<u8, NodeLive>,
    pub bad_packets: u64,
    /// Devices located by the locator nodes: (x, z, radius, kind, label).
    pub devices: Vec<(f32, f32, f32, DeviceKind, String)>,
    pub walk_map: Option<WalkMap>,
    tracks: Vec<Track>,
    /// When a rescue search started, if one is running.
    pub search_started: Option<f64>,
    /// Current warnings, newest first: (time, text).
    pub alerts: Vec<(f64, String)>,
    /// Full (lively) or Steady (averaged longer, more trustworthy position).
    pub detail: Detail,
    /// Each sensor's radio path reading, averaged over `detail.average_secs()`.
    busy: BTreeMap<u8, f32>,
    last_live: f64,
    /// Each sensor's network address, as first heard, and when it was last heard there.
    pinned: BTreeMap<u8, (std::net::IpAddr, f64)>,
    /// Packets dropped because they claimed to be a sensor from the wrong address.
    pub spoofed: u64,
}

/// A sensor silent this long at its pinned address may come back from a new one (the router
/// gave it a different address).
pub const REPIN_SECS: f64 = 300.0;

impl Hub {
    /// Takes one packet from the network. Each sensor is pinned to the address it was first heard
    /// from: a packet claiming to be that sensor from anywhere else is dropped and you're warned,
    /// so another device on the network can't feed in fake people or a fake search result.
    pub fn ingest_from(&mut self, bytes: &[u8], now: f64, from: std::net::IpAddr) {
        if self.accept(bytes, now, from).is_some() {
            self.ingest(bytes, now, "wifi");
        }
    }

    /// The checks of [`Hub::ingest_from`] on their own: the sensor's number if the packet is good
    /// and from its usual address. For callers that pass it on to one of several hubs.
    pub fn accept(&mut self, bytes: &[u8], now: f64, from: std::net::IpAddr) -> Option<u8> {
        let id = match parse(bytes) {
            Ok(Packet::Csi { node, .. } | Packet::Features { node, .. } | Packet::State { node, .. } | Packet::Wasm { node, .. }) => node,
            Ok(Packet::Vitals(v)) => v.node,
            Ok(Packet::Other { .. }) => return None,
            Err(_) => {
                self.bad_packets += 1;
                return None;
            }
        };
        match self.pinned.get_mut(&id) {
            Some((ip, last)) if *ip == from => *last = now,
            Some((ip, last)) if now - *last < REPIN_SECS => {
                self.spoofed += 1;
                if self.spoofed == 1 || self.spoofed.is_multiple_of(500) {
                    let msg = format!("Something at {from} is pretending to be sensor N{id} (which is at {ip}). Ignored.");
                    self.alerts.retain(|a| a.1 != msg);
                    self.alerts.insert(0, (now, msg));
                    self.alerts.truncate(20);
                }
                return None;
            }
            _ => {
                self.pinned.insert(id, (from, now));
            }
        }
        Some(id)
    }

    /// Takes one packet. `now` is seconds on any steady clock.
    pub fn ingest(&mut self, bytes: &[u8], now: f64, via: &'static str) {
        let p = match parse(bytes) {
            Ok(p) => p,
            Err(_) => {
                self.bad_packets += 1;
                return;
            }
        };
        let id = match &p {
            Packet::Csi { node, .. } | Packet::Features { node, .. } | Packet::State { node, .. } | Packet::Wasm { node, .. } => *node,
            Packet::Vitals(v) => v.node,
            Packet::Other { .. } => return,
        };
        let n = self.nodes.entry(id).or_default();
        // Packets arrive in batches, so count them over whole seconds rather than timing each one.
        if n.packets == 0 || now - n.window_start > 10.0 {
            n.window_start = now;
            n.window_count = 0;
        }
        n.window_count += 1;
        let span = now - n.window_start;
        if span >= 1.0 {
            #[allow(clippy::cast_possible_truncation)]
            let r = (f64::from(n.window_count) / span) as f32;
            n.rate = if n.rate > 0.0 { n.rate * 0.5 + r * 0.5 } else { r };
            n.window_start = now;
            n.window_count = 0;
        }
        n.last_seen = now;
        n.packets += 1;
        n.via = via;
        match p {
            Packet::Csi { rssi, amplitudes, phases, subcarriers, .. } => {
                n.rssi = rssi;
                // The first antenna's subcarriers feed the breathing and heart history.
                let per = usize::from(subcarriers).min(amplitudes.len());
                n.history.push(now, &vitals::sanitize(&amplitudes[..per], &phases[..per]));
                // Frame-to-frame change, relative to the signal's size.
                if let Some(prev) = n.csi.back().filter(|p| p.len() == amplitudes.len()) {
                    let size = prev.iter().sum::<f32>().max(1.0);
                    let change = prev.iter().zip(&amplitudes).map(|(a, b)| (a - b).abs()).sum::<f32>() / size;
                    if change.is_finite() {
                        n.fast_energy = n.fast_energy * 0.6 + change * 0.4;
                        #[allow(clippy::cast_possible_truncation)]
                        let decay = (-((now - n.fast_at).clamp(0.0, 10.0) as f32) / 30.0).exp();
                        n.fast_peak = (n.fast_peak * decay).max(n.fast_energy).max(1e-4);
                        n.fast_at = now;
                    }
                }
                n.csi.push_back(amplitudes);
                while n.csi.len() > HISTORY {
                    n.csi.pop_front();
                }
            }
            Packet::Vitals(v) => {
                n.rssi = v.rssi;
                n.presence = v.presence;
                n.fall = v.fall;
                n.persons = v.persons;
                if v.breathing_bpm > 0.0 {
                    n.breathing_bpm = v.breathing_bpm;
                }
                if v.heart_bpm > 0.0 {
                    n.heart_bpm = v.heart_bpm;
                }
                // Motion energy has no fixed scale. It's turned into 0..1 in `live`, against the
                // biggest recent peak of all nodes, so nodes nearer the movement still read higher.
                let e = if v.motion_energy.is_finite() { v.motion_energy.max(0.0) } else { 0.0 };
                n.energy = Some(e);
                n.energy_peak = (n.energy_peak * 0.995).max(e).max(1e-3);
            }
            Packet::State { motion, presence, breathing_bpm, heart_bpm, breathing_conf, heart_conf, .. } => {
                n.motion = motion.clamp(0.0, 1.0);
                n.energy = None;
                n.presence = presence > 0.5;
                if breathing_conf > 0.3 {
                    n.breathing_bpm = breathing_bpm;
                }
                if heart_conf > 0.3 {
                    n.heart_bpm = heart_bpm;
                }
            }
            _ => {}
        }
    }

    pub fn live_ids(&self, now: f64) -> Vec<u8> {
        self.nodes.iter().filter(|(_, n)| now - n.last_seen <= LIVE_SECS).map(|(id, _)| *id).collect()
    }

    /// Starts a rescue search: forgets the signal so far (it holds the searchers' own movement)
    /// and listens afresh.
    pub fn start_search(&mut self, now: f64) {
        for n in self.nodes.values_mut() {
            n.history.clear();
            n.found.clear();
        }
        self.search_started = Some(now);
    }

    pub fn stop_search(&mut self) {
        self.search_started = None;
    }

    /// Where a running search has got to.
    pub fn search_status(&mut self, now: f64) -> Option<SearchStatus> {
        let started = self.search_started?;
        self.refresh_found(now);
        let ids = self.live_ids(now);
        let findings = ids
            .iter()
            .filter_map(|id| self.nodes.get(id).map(|n| (*id, n)))
            .map(|(node, n)| {
                let best = n.found.first().copied();
                let breathing = best.and_then(|p| p.breathing).or_else(|| (n.breathing_bpm > 0.0 && n.presence).then_some(Rate { per_min: n.breathing_bpm, confidence: 0.5 }));
                let (check, reason) = vitals::assess(breathing, n.motion);
                Finding { node, check, reason, breathing, heart: best.and_then(|p| p.heart), people: n.found.len() }
            })
            .collect();
        Some(SearchStatus { remaining: (SEARCH_SECS - (now - started)).max(0.0), findings })
    }

    fn refresh_found(&mut self, now: f64) {
        for n in self.nodes.values_mut() {
            if now - n.found_at >= 1.0 || now < n.found_at {
                n.found = vitals::people(&n.history);
                n.found_at = now;
                if n.found.iter().any(|p| p.breathing.is_some()) {
                    n.breath_seen = now;
                }
            }
        }
    }

    /// What to draw now.
    pub fn live(&mut self, room: &Room, now: f64) -> Live {
        let ids = self.live_ids(now);
        let shared_peak = ids.iter().filter_map(|id| self.nodes.get(id)).filter(|n| n.energy.is_some()).map(|n| n.energy_peak).fold(1e-3, f32::max);
        let fast_peak = ids.iter().filter_map(|id| self.nodes.get(id)).filter(|n| now - n.fast_at < FAST_FRESH).map(|n| n.fast_peak).fold(1e-4, f32::max);
        for id in &ids {
            if let Some(n) = self.nodes.get_mut(id) {
                if now - n.fast_at < FAST_FRESH {
                    // Raw frames are flowing: use them, they're far quicker.
                    n.motion = (n.fast_energy / fast_peak).clamp(0.0, 1.0);
                } else if let Some(e) = n.energy {
                    n.motion = (e / shared_peak).clamp(0.0, 1.0);
                }
            }
        }
        self.refresh_found(now);
        let motion: BTreeMap<u8, f32> = ids.iter().filter_map(|id| self.nodes.get(id).filter(|n| n.presence).map(|n| (*id, n.motion))).collect();
        let first = estimate_person(room, &motion, 0.2);
        if let Some(p) = &first {
            self.walk_map.get_or_insert_with(|| WalkMap::new(room)).add(p);
        }

        let mut people = self.combine_people(room, &ids, first);
        if people.is_empty() {
            // No rhythms worked out yet: fall back on the nodes' own head counts and numbers.
            let count = ids.iter().filter_map(|id| self.nodes.get(id)).filter(|n| n.presence).map(|n| usize::from(n.persons).max(1)).max().unwrap_or(0);
            for (k, at) in place_people(room, &ids, &motion, first, count).into_iter().enumerate() {
                let own = (k == 0).then(|| ids.iter().filter_map(|id| self.nodes.get(id)).find(|n| n.presence)).flatten();
                people.push(PersonView { id: 0, at, breathing_bpm: own.map_or(0.0, |n| n.breathing_bpm), heart_bpm: own.map_or(0.0, |n| n.heart_bpm) });
            }
        }
        let heat = self.map_paths(room, &ids, &mut people, now);
        self.label(&mut people, now);
        self.update_alerts(&ids, &people, now);

        let peak = ids.iter().filter_map(|id| self.nodes.get(id)).map(|n| n.motion).fold(0.0, f32::max);
        let banner = if ids.is_empty() { Some("No sensors heard yet".to_string()) } else { None };
        let checks = self.search_status(now).map(|s| s.findings.iter().map(|f| (f.node, f.check)).collect()).unwrap_or_default();
        Live { people, motion: peak, devices: self.devices.clone(), live_nodes: ids, banner, checks, alerts: self.alerts.iter().map(|a| a.1.clone()).collect(), heat, detail: self.detail, me: None, places: Vec::new(), worn: Vec::new() }
    }

    /// Averages each sensor's path reading, builds the map from the router-to-sensor paths, and
    /// moves people to the spots it finds (when a router is on the plan).
    fn map_paths(&mut self, room: &Room, ids: &[u8], people: &mut Vec<PersonView>, now: f64) -> Option<Heat> {
        let dt = (now - self.last_live).clamp(0.0, 5.0);
        self.last_live = now;
        #[allow(clippy::cast_possible_truncation)]
        let k = 1.0 - (-(dt as f32) / self.detail.average_secs()).exp();
        for id in ids {
            let Some(n) = self.nodes.get(id) else { continue };
            // Movement, or a steady breathing rhythm for someone keeping still.
            let breath = n.found.first().map_or(0.0, |p| p.strength * p.breathing.map_or(0.0, |r| r.confidence));
            let now_busy = n.motion.max(breath * 0.8).clamp(0.0, 1.0);
            let b = self.busy.entry(*id).or_insert(now_busy);
            *b += (now_busy - *b) * k;
        }
        self.busy.retain(|id, _| ids.contains(id));
        let links = tomography::links(room);
        let heat = tomography::heat(room, &links, &self.busy, self.detail)?;
        let any_presence = ids.iter().filter_map(|id| self.nodes.get(id)).any(|n| n.presence);
        let spots = tomography::spots(&heat, people.len().max(usize::from(any_presence)));
        let mut free: Vec<usize> = (0..people.len()).collect();
        for sp in &spots {
            let at = crate::room::Estimate { x: sp.x, z: sp.z, radius: sp.radius, nodes: links.len() };
            if let Some(pos) = free.iter().enumerate().min_by(|a, b| (people[*a.1].at.x - sp.x).hypot(people[*a.1].at.z - sp.z).total_cmp(&(people[*b.1].at.x - sp.x).hypot(people[*b.1].at.z - sp.z))).map(|(i, _)| i) {
                let pi = free.remove(pos);
                people[pi].at = at;
            } else if any_presence && people.is_empty() {
                people.push(PersonView { id: 0, at, breathing_bpm: 0.0, heart_bpm: 0.0 });
            }
        }
        Some(heat)
    }

    /// Everyone heard by any node, each person once.
    ///
    /// Every node's breathing rhythms are pooled, strongest first. A rhythm joins someone already
    /// counted if it's the same speed (within 1.5 a minute), heard by a different node within
    /// `SAME_PERSON_M` of theirs; otherwise it's a new person. So the count grows with the number
    /// of sensors, with no fixed limit (`MAX_PEOPLE` only keeps the screen readable).
    fn combine_people(&self, room: &Room, ids: &[u8], moving: Option<Estimate>) -> Vec<PersonView> {
        struct Group {
            rate: f32,
            heart: f32,
            /// (node position x, z, strength, node id)
            seen: Vec<(f32, f32, f32, u8)>,
        }
        let mut heard: Vec<(u8, f32, f32, PersonVitals)> = Vec::new();
        for id in ids {
            let (Some(n), Some(node)) = (self.nodes.get(id), room.nodes.iter().find(|r| r.id == *id)) else { continue };
            for p in &n.found {
                if p.breathing.is_some() {
                    heard.push((*id, node.pos.x, node.pos.z, *p));
                }
            }
        }
        heard.sort_by(|a, b| b.3.strength.total_cmp(&a.3.strength));
        let mut groups: Vec<Group> = Vec::new();
        for (id, x, z, p) in heard {
            let rate = p.breathing.map_or(0.0, |r| r.per_min);
            let same = groups.iter_mut().find(|g| {
                (g.rate - rate).abs() < 1.5 && !g.seen.iter().any(|s| s.3 == id) && g.seen.iter().any(|s| (s.0 - x).hypot(s.1 - z) < SAME_PERSON_M)
            });
            match same {
                Some(g) => g.seen.push((x, z, p.strength, id)),
                None => groups.push(Group { rate, heart: p.heart.map_or(0.0, |h| h.per_min), seen: vec![(x, z, p.strength, id)] }),
            }
        }
        groups.truncate(MAX_PEOPLE);
        let centre = (room.width / 2.0, room.depth / 2.0);
        let mut out: Vec<PersonView> = groups
            .iter()
            .map(|g| {
                // Between the nodes that hear them, leaning to the one that hears them best, and
                // pulled a little into the room (sensors sit at the edges).
                let w: f32 = g.seen.iter().map(|s| s.2 * s.2).sum::<f32>().max(1e-6);
                let x = g.seen.iter().map(|s| s.0 * s.2 * s.2).sum::<f32>() / w;
                let z = g.seen.iter().map(|s| s.1 * s.2 * s.2).sum::<f32>() / w;
                let (x, z) = (x + (centre.0 - x) * 0.3, z + (centre.1 - z) * 0.3);
                let radius = match g.seen.len() { 1 => 2.0, 2 => 1.6, _ => 1.2 };
                PersonView { id: 0, at: Estimate { x, z, radius, nodes: g.seen.len() }, breathing_bpm: g.rate, heart_bpm: g.heart }
            })
            .collect();
        // Whoever is moving is placed better by the motion estimate: give it to the nearest person.
        if let Some(m) = moving {
            if let Some(p) = out.iter_mut().min_by(|a, b| (a.at.x - m.x).hypot(a.at.z - m.z).total_cmp(&(b.at.x - m.x).hypot(b.at.z - m.z))) {
                p.at = m;
            }
        }
        // Don't draw two people on top of each other.
        for i in 1..out.len() {
            for j in 0..i {
                let (dx, dz) = (out[i].at.x - out[j].at.x, out[i].at.z - out[j].at.z);
                if dx.hypot(dz) < 0.5 {
                    #[allow(clippy::cast_precision_loss)]
                    let a = i as f32 * 2.4;
                    out[i].at.x = (out[i].at.x + 0.7 * a.cos()).clamp(0.0, room.width);
                    out[i].at.z = (out[i].at.z + 0.7 * a.sin()).clamp(0.0, room.depth);
                }
            }
        }
        out
    }

    /// Gives each person the label they had last time if they're near where they were.
    fn label(&mut self, people: &mut [PersonView], now: f64) {
        self.tracks.retain(|t| now - t.seen < 10.0);
        let mut used = Vec::new();
        for p in people.iter_mut() {
            let best = self
                .tracks
                .iter()
                .enumerate()
                .filter(|(i, t)| !used.contains(i) && (t.x - p.at.x).hypot(t.z - p.at.z) < 2.0)
                .min_by(|a, b| (a.1.x - p.at.x).hypot(a.1.z - p.at.z).total_cmp(&(b.1.x - p.at.x).hypot(b.1.z - p.at.z)))
                .map(|(i, _)| i);
            if let Some(i) = best {
                used.push(i);
                let t = &mut self.tracks[i];
                (t.x, t.z, t.seen) = (p.at.x, p.at.z, now);
                p.id = t.id;
            } else {
                // The lowest free number, so labels stay P1, P2... rather than counting up forever.
                let id = (1..).find(|n| !self.tracks.iter().any(|t| t.id == *n)).unwrap_or(1);
                self.tracks.push(Track { id, x: p.at.x, z: p.at.z, seen: now });
                used.push(self.tracks.len() - 1);
                p.id = id;
            }
        }
        people.sort_by_key(|p| p.id);
    }

    fn update_alerts(&mut self, ids: &[u8], people: &[PersonView], now: f64) {
        let mut fresh: Vec<String> = Vec::new();
        for id in ids {
            let Some(n) = self.nodes.get(id) else { continue };
            if n.fall {
                fresh.push(format!("N{id}: {}", Alert::Fall.text()));
            }
            // A pause only counts once the node has had time to hear breathing at all.
            if n.presence && n.history.secs() >= vitals::MIN_SECS && n.breath_seen > 0.0 && now - n.breath_seen > PAUSE_SECS {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                fresh.push(format!("N{id}: {}", Alert::BreathingPause((now - n.breath_seen) as u32).text()));
            }
        }
        for p in people {
            if p.breathing_bpm > 30.0 {
                fresh.push(format!("P{}: {}", p.id, Alert::BreathingFast.text()));
            } else if p.breathing_bpm > 0.0 && p.breathing_bpm < 10.0 {
                fresh.push(format!("P{}: {}", p.id, Alert::BreathingSlow.text()));
            }
        }
        // Keep each warning on screen for 30 s after it was last true.
        for f in fresh {
            let key = f.split(" for ").next().unwrap_or(&f).to_string();
            self.alerts.retain(|a| !a.1.starts_with(&key));
            self.alerts.insert(0, (now, f));
        }
        self.alerts.retain(|a| now - a.0 < 30.0);
    }
}

/// Where to draw `count` people. The first goes where the motion is weighted; each further person
/// goes by the next busiest node that isn't already "theirs"; past that, they're spread around the
/// first with a wide circle, because WiFi can't say where.
fn place_people(room: &Room, ids: &[u8], motion: &BTreeMap<u8, f32>, first: Option<Estimate>, count: usize) -> Vec<Estimate> {
    let mut out = Vec::new();
    if count == 0 {
        return out;
    }
    let centre = (room.width / 2.0, room.depth / 2.0);
    let first = first.unwrap_or_else(|| {
        // Someone is there but motion is too low to place them: the busiest live node, widely.
        let at = ids.iter().filter_map(|id| room.nodes.iter().find(|n| n.id == *id)).max_by(|a, b| motion.get(&a.id).unwrap_or(&0.0).total_cmp(motion.get(&b.id).unwrap_or(&0.0)));
        let (x, z) = at.map_or(centre, |n| (n.pos.x + (centre.0 - n.pos.x) * 0.3, n.pos.z + (centre.1 - n.pos.z) * 0.3));
        Estimate { x, z, radius: 2.5, nodes: 1 }
    });
    out.push(first);
    let nearest = |x: f32, z: f32| room.nodes.iter().filter(|n| ids.contains(&n.id)).min_by(|a, b| (a.pos.x - x).hypot(a.pos.z - z).total_cmp(&(b.pos.x - x).hypot(b.pos.z - z))).map(|n| n.id);
    let mut taken: Vec<u8> = nearest(first.x, first.z).into_iter().collect();
    let mut others: Vec<(u8, f32)> = motion.iter().map(|(k, v)| (*k, *v)).collect();
    others.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (id, _) in others {
        if out.len() >= count {
            break;
        }
        if taken.contains(&id) {
            continue;
        }
        if let Some(n) = room.nodes.iter().find(|n| n.id == id) {
            taken.push(id);
            out.push(Estimate { x: n.pos.x + (centre.0 - n.pos.x) * 0.3, z: n.pos.z + (centre.1 - n.pos.z) * 0.3, radius: 2.0, nodes: 1 });
        }
    }
    let mut k = 0u8;
    while out.len() < count {
        k += 1;
        let a = f32::from(k) * 2.1;
        let r = first.radius * 0.6;
        out.push(Estimate { x: (first.x + r * a.cos()).clamp(0.0, room.width), z: (first.z + r * a.sin()).clamp(0.0, room.depth), radius: first.radius + 1.0, nodes: 1 });
    }
    out
}

/// Packets a pretend set of nodes would send at time `t` (seconds): real wire bytes, so demo mode
/// runs through exactly the same reader as real sensors. Someone walks a loop around the room.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub fn demo_packets(room: &Room, t: f64) -> Vec<Vec<u8>> {
    let tf = t as f32;
    let (px, pz) = (room.width / 2.0 + (tf * 0.35).cos() * room.width * 0.3, room.depth / 2.0 + (tf * 0.35).sin() * room.depth * 0.3);
    let walking = (tf * 0.2).sin() > -0.3;
    let mut out = Vec::new();
    for n in &room.nodes {
        let dist = (n.pos.x - px).hypot(n.pos.z - pz).max(0.3);
        let energy = if walking { 6.0 / dist } else { 0.8 / dist };
        let mut v = 0xC511_0002u32.to_le_bytes().to_vec();
        v.push(n.id);
        v.push(0b001 | if walking { 0b100 } else { 0 });
        v.extend_from_slice(&(1450u16 + ((tf * 0.05).sin() * 50.0) as u16).to_le_bytes());
        v.extend_from_slice(&(720_000u32).to_le_bytes());
        v.push((-45.0 - 20.0 * dist.log10()) as i8 as u8);
        v.push(2);
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(&energy.to_le_bytes());
        v.extend_from_slice(&0.9f32.to_le_bytes());
        v.extend_from_slice(&((t * 1000.0) as u32).to_le_bytes());
        v.extend_from_slice(&[0; 4]);
        out.push(v);
        // A CSI frame: 64 subcarriers. The walker breathes 15 a minute and shows on subcarriers
        // 4-9; a second person lies still on the bed breathing 11 a minute, on 18-21. Each is
        // stronger at nodes nearer them. A random clock slope per packet, as real radios have.
        let sleeper = (1.0f32.min(room.width), 1.2f32.min(room.depth));
        let near_walker = (1.5 / dist).min(1.0);
        let near_sleeper = (1.5 / (n.pos.x - sleeper.0).hypot(n.pos.z - sleeper.1).max(0.3)).min(1.0);
        let slope = ((t * 7.3).sin() * 1.3) as f32;
        let mut c = 0xC511_0001u32.to_le_bytes().to_vec();
        c.extend_from_slice(&[n.id, 1, 64, 0]);
        c.extend_from_slice(&2437u32.to_le_bytes());
        c.extend_from_slice(&((t * 20.0) as u32).to_le_bytes());
        c.extend_from_slice(&[(-50i8) as u8, (-95i8) as u8, 0, 0]);
        for k in 0..64 {
            let kf = k as f32;
            let amp = 40.0 + 15.0 * (kf * 0.3 + tf * if walking { 3.0 } else { 0.4 } + f32::from(n.id)).sin() * energy.min(2.0) * 0.3;
            let mut ph = slope * kf * 0.1 + f32::from(n.id);
            if (4..10).contains(&k) {
                ph += 0.35 * near_walker * (std::f32::consts::TAU * 0.25 * tf).sin();
            }
            if (18..22).contains(&k) {
                ph += 0.30 * near_sleeper * (std::f32::consts::TAU * (11.0 / 60.0) * tf).sin();
            }
            c.push((amp * ph.cos()).round() as i8 as u8);
            c.push((amp * ph.sin()).round() as i8 as u8);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rescue_search_works_outdoors() {
        let room = Room::from_text("area 40 30 12\nnode 1 2 1 2 45\nnode 2 30 1 2 315\n");
        assert!(room.outdoor);
        let mut hub = Hub::default();
        hub.start_search(0.0);
        let mut t = 0.0;
        while t < SEARCH_SECS + 5.0 {
            for p in demo_packets(&room, t) {
                hub.ingest(&p, t, "demo");
            }
            t += 0.05;
        }
        let st = hub.search_status(t).unwrap();
        assert_eq!(st.findings.len(), 2);
        assert!(st.findings.iter().any(|f| f.breathing.is_some()), "{st:?}");
        assert!(!hub.live(&room, t).people.is_empty());
    }

    #[test]
    fn a_sensor_cant_be_faked_from_another_address() {
        let room = Room::from_text("room 5 4 2.5\nnode 1 0.2 1 0.2 45\n");
        let p = demo_packets(&room, 1.0).into_iter().next().unwrap();
        let (real, fake): (std::net::IpAddr, std::net::IpAddr) = ("192.168.1.50".parse().unwrap(), "192.168.1.66".parse().unwrap());
        let mut hub = Hub::default();
        hub.ingest_from(&p, 1.0, real);
        let before = hub.nodes.values().map(|n| n.packets).sum::<u64>();
        hub.ingest_from(&p, 2.0, fake);
        assert_eq!(hub.nodes.values().map(|n| n.packets).sum::<u64>(), before, "the fake packet is dropped");
        assert_eq!(hub.spoofed, 1);
        assert!(hub.alerts.iter().any(|a| a.1.contains("pretending")));
        // After the real one is silent for a long time (new address from the router), it's re-learned.
        hub.ingest_from(&p, 2.0 + REPIN_SECS + 1.0, fake);
        assert!(hub.nodes.values().map(|n| n.packets).sum::<u64>() > before);
    }
    use crate::room::{Node, V3};

    fn room() -> Room {
        let mut r = Room::default();
        for (id, x, z) in [(1u8, 0.2, 0.2), (2, 4.3, 0.2), (3, 2.2, 3.6)] {
            r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: 0.0 });
        }
        r
    }

    #[test]
    fn demo_packets_flow_through_the_real_reader_into_a_person() {
        let r = room();
        let mut hub = Hub::default();
        for step in 0..100 {
            let t = f64::from(step) * 0.05;
            for p in demo_packets(&r, t) {
                hub.ingest(&p, t, "wifi");
            }
        }
        assert_eq!(hub.bad_packets, 0, "demo packets must be valid wire packets");
        let live = hub.live(&r, 5.0);
        assert_eq!(live.live_nodes, vec![1, 2, 3]);
        assert_eq!(live.people.len(), 2, "the demo has a walker and a sleeper");
        assert!(live.banner.is_none());
        let n = &hub.nodes[&1];
        // Two packets per node every 0.05 s = 40 per second.
        assert!((n.rate - 40.0).abs() < 4.0, "rate {}", n.rate);
        assert!(n.csi.len() == HISTORY.min(100) && (n.breathing_bpm - 14.5).abs() < 1.0);
    }

    #[test]
    fn the_demo_shows_two_people_with_their_own_breathing() {
        let r = room();
        let mut hub = Hub::default();
        let mut people = Vec::new();
        for step in 0..1000 {
            let t = f64::from(step) * 0.04;
            for p in demo_packets(&r, t) {
                hub.ingest(&p, t, "demo");
            }
            if step % 25 == 0 {
                people = hub.live(&r, t).people;
            }
        }
        assert_eq!(people.len(), 2, "{people:?}");
        let mut rates: Vec<f32> = people.iter().map(|p| p.breathing_bpm).collect();
        rates.sort_by(f32::total_cmp);
        assert!((rates[0] - 11.0).abs() < 1.5 && (rates[1] - 15.0).abs() < 1.5, "{rates:?}");
        let ids: Vec<u32> = people.iter().map(|p| p.id).collect();
        assert!(ids.iter().all(|id| *id <= 4), "labels stay steady, not renumbered every frame: {ids:?}");
    }

    #[test]
    fn a_rescue_search_listens_then_answers_per_sensor() {
        let r = room();
        let mut hub = Hub::default();
        for p in demo_packets(&r, 0.0) {
            hub.ingest(&p, 0.0, "demo");
        }
        hub.start_search(0.0);
        for step in 1..=1200 {
            let t = f64::from(step) * 0.04;
            for p in demo_packets(&r, t) {
                hub.ingest(&p, t, "demo");
            }
        }
        let st = hub.search_status(48.0).unwrap();
        assert!(st.remaining == 0.0 && st.findings.len() == 3);
        assert!(st.findings.iter().all(|f| f.check != Check::NothingFound && f.breathing.is_some()), "{st:?}");
        hub.stop_search();
        assert!(hub.search_status(48.0).is_none());
    }

    #[test]
    fn the_person_moves_towards_the_node_seeing_the_most_motion() {
        let r = room();
        let mut hub = Hub::default();
        let vitals = |node: u8, energy: f32| {
            let mut v = 0xC511_0002u32.to_le_bytes().to_vec();
            v.extend_from_slice(&[node, 0b101, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]);
            v.extend_from_slice(&energy.to_le_bytes());
            v.extend_from_slice(&[0; 12]);
            v
        };
        for step in 0..20 {
            let t = f64::from(step) * 0.1;
            hub.ingest(&vitals(1, 0.2), t, "wifi");
            hub.ingest(&vitals(2, 3.0), t, "wifi");
            hub.ingest(&vitals(3, 0.3), t, "wifi");
        }
        let p = hub.live(&r, 2.0).people[0].at;
        let n2 = r.nodes[1].pos;
        let centre = (2.25, 1.9);
        assert!((p.x - n2.x).hypot(p.z - n2.z) < (centre.0 - n2.x).hypot(centre.1 - n2.z), "{p:?} should lean to node 2");
        assert!(hub.nodes[&2].motion > 0.9 && hub.nodes[&1].motion < 0.2);
    }

    #[test]
    fn movement_shows_within_a_fifth_of_a_second_from_raw_frames() {
        let r = room();
        let mut hub = Hub::default();
        let frame = |node: u8, wobble: f32| {
            let mut c = 0xC511_0001u32.to_le_bytes().to_vec();
            c.extend_from_slice(&[node, 1, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xCE, 0xA1, 0, 0]);
            for k in 0..32u8 {
                c.push((30.0 + wobble * f32::from(k % 5)) as i8 as u8);
                c.push(10);
            }
            c
        };
        // A second of stillness, with node 1 having moved once earlier (so there's a scale).
        for i in 0..100 {
            let t = f64::from(i) * 0.01;
            for n in 1..=3 {
                hub.ingest(&frame(n, if n == 1 && i % 2 == 0 && i < 20 { 6.0 } else { 0.0 }), t, "wifi");
            }
        }
        assert!(hub.live(&r, 1.0).motion < 0.2, "still");
        // Node 2 sees movement; 0.15 s later it shows.
        for i in 0..15 {
            let t = 1.0 + f64::from(i) * 0.01;
            for n in 1..=3 {
                hub.ingest(&frame(n, if n == 2 { if i % 2 == 0 { 6.0 } else { 0.0 } } else { 0.0 }), t, "wifi");
            }
        }
        hub.live(&r, 1.15);
        assert!(hub.nodes[&2].motion > 0.7 && hub.nodes[&3].motion < 0.2, "{} {}", hub.nodes[&2].motion, hub.nodes[&3].motion);
    }

    #[test]
    fn rate_is_right_when_packets_arrive_in_batches() {
        let r = room();
        let mut hub = Hub::default();
        // 20 batches a second, every packet in a batch stamped with the same time.
        for step in 0..60 {
            let t = f64::from(step) / 20.0;
            for _ in 0..3 {
                for p in demo_packets(&r, t) {
                    hub.ingest(&p, t, "wifi");
                }
            }
        }
        let rate = hub.nodes[&1].rate;
        assert!((rate - 120.0).abs() < 12.0, "6 packets per batch x 20 batches = 120/s, got {rate}");
    }

    #[test]
    fn silent_nodes_drop_out_and_junk_is_counted() {
        let r = room();
        let mut hub = Hub::default();
        for p in demo_packets(&r, 0.0) {
            hub.ingest(&p, 0.0, "usb");
        }
        hub.ingest(&[1, 2, 3], 0.0, "wifi");
        hub.ingest(&0xC511_0002u32.to_le_bytes(), 0.0, "wifi");
        assert_eq!(hub.bad_packets, 2);
        assert_eq!(hub.nodes[&2].via, "usb");
        let later = hub.live(&r, 60.0);
        assert!(later.live_nodes.is_empty() && later.people.is_empty());
        assert!(later.banner.is_some());
    }
}
