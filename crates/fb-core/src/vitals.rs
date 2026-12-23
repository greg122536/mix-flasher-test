//! Breathing and heart rate from WiFi signal history, for one person or several, and a rescue
//! check in the style of the START triage colours RuView's search-and-rescue tool uses.
//!
//! RuView's firmware works out each person's breathing and heart rate, but only shows them on its
//! own little screen: over the network it sends one set of numbers and a head count. So this does
//! the same kind of work here from the raw CSI frames: look for a steady rhythm in the breathing
//! band (4-40 a minute) and the heart band (40-180 a minute) on the subcarriers that change most.
//!
//! Honest limits, also shown in the app:
//! - Two people breathing at the same speed look like one person.
//! - Heart rate from WiFi is weak; treat it as a hint, never as a measurement.
//! - Wind moving leaves and branches, fans and pets all make movement that isn't a person.
//! - Nothing found never means nobody is there.
//!
//! Everything here is plain arithmetic with no allocation in the hot loop, so it runs on a
//! Raspberry Pi 3 as well as a desktop.

use std::collections::VecDeque;

/// Frames are averaged into bins this many times a second.
pub const BIN_HZ: f32 = 20.0;
/// How much history is kept per sensor.
pub const MAX_SECS: f32 = 64.0;
/// Least history before rates are worked out.
pub const MIN_SECS: f32 = 15.0;
/// Breathing, per minute (the range RuView's rescue tool searches).
pub const BREATH_BAND: (f32, f32) = (4.0, 40.0);
/// Heart, per minute.
pub const HEART_BAND: (f32, f32) = (40.0, 180.0);
/// Most people one sensor tries to tell apart. RuView's firmware stops at 4; past about 4-5 on
/// one sensor, breathing speeds start to overlap, so more people need more sensors. The whole
/// system has no fixed limit: every sensor's people are combined (see `sensing`).
pub const MAX_PEOPLE_PER_NODE: usize = 8;
/// Subcarriers looked at per sensor (the most-changing ones).
const TOP_SUBCARRIERS: usize = 24;
/// A rate is only reported when this much of the band's power sits in its peak.
pub const MIN_CONFIDENCE: f32 = 0.30;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub per_min: f32,
    /// 0..1: how much of the band's power is in this one rhythm.
    pub confidence: f32,
}

/// Finds the strongest steady rhythm in `series` (sampled at `hz`) within `band` (per minute).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn peak(series: &[f32], hz: f32, band: (f32, f32)) -> Option<Rate> {
    let n = series.len();
    if n < 32 || hz <= 0.0 || !hz.is_finite() {
        return None;
    }
    // Remove the straight-line drift, then taper the ends (Hann window).
    let x = detrend(series);
    let tau = std::f64::consts::TAU;
    let w: Vec<f64> = x.iter().enumerate().map(|(i, v)| f64::from(*v) * 0.5 * (1.0 - (tau * i as f64 / (n - 1) as f64).cos())).collect();
    if w.iter().all(|v| v.abs() < 1e-12) {
        return None;
    }
    let (lo, hi) = (f64::from(band.0) / 60.0, f64::from(band.1) / 60.0);
    let hz = f64::from(hz);
    let resolution = hz / n as f64;
    let step = resolution / 4.0;
    let mut powers = Vec::new();
    let mut f = lo;
    while f <= hi.min(hz / 2.0) {
        // One DFT bin by rotating a unit vector (no trig in the inner loop).
        let (s, c) = (-tau * f / hz).sin_cos();
        let (mut re, mut im, mut pr, mut pi) = (0.0f64, 0.0f64, 1.0f64, 0.0f64);
        for v in &w {
            re += v * pr;
            im += v * pi;
            (pr, pi) = (pr * c - pi * s, pr * s + pi * c);
        }
        powers.push((f, re * re + im * im));
        f += step;
    }
    let total: f64 = powers.iter().map(|p| p.1).sum();
    let (best, _) = powers.iter().enumerate().max_by(|a, b| a.1 .1.total_cmp(&b.1 .1))?;
    if total <= 0.0 {
        return None;
    }
    // Power within the main lobe of the peak (Hann: two resolution bins either side).
    let lobe: f64 = powers.iter().filter(|p| (p.0 - powers[best].0).abs() <= 2.0 * resolution).map(|p| p.1).sum();
    // An edge peak is just leakage from outside the band.
    if best == 0 || best == powers.len() - 1 {
        return None;
    }
    Some(Rate { per_min: (powers[best].0 * 60.0) as f32, confidence: (lobe / total).clamp(0.0, 1.0) as f32 })
}

/// The series minus its least-squares straight line.
#[allow(clippy::cast_precision_loss)]
fn detrend(y: &[f32]) -> Vec<f32> {
    let n = y.len() as f64;
    let mx = (n - 1.0) / 2.0;
    let my = y.iter().map(|v| f64::from(*v)).sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, v) in y.iter().enumerate() {
        let dx = i as f64 - mx;
        sxy += dx * (f64::from(*v) - my);
        sxx += dx * dx;
    }
    let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    #[allow(clippy::cast_possible_truncation)]
    y.iter().enumerate().map(|(i, v)| (f64::from(*v) - my - slope * (i as f64 - mx)) as f32).collect()
}

/// Takes out the slow breathing swell so the heart band isn't swamped by it.
fn high_pass(y: &[f32], window: usize) -> Vec<f32> {
    let w = window.max(1);
    let mut out = Vec::with_capacity(y.len());
    let mut sum = 0.0f32;
    for (i, v) in y.iter().enumerate() {
        sum += v;
        if i >= w {
            sum -= y[i - w];
        }
        #[allow(clippy::cast_precision_loss)]
        let mean = sum / (i + 1).min(w) as f32;
        out.push(v - mean);
    }
    out
}

fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(t) - std::f32::consts::PI
}

/// Makes one frame's phases comparable with the next: the ESP32's clock offsets add a straight
/// line across subcarriers that jumps every packet, so that line is fitted and taken away.
/// Empty subcarriers (guard and null tones, amplitude 0) come out as 0.
pub fn sanitize(amplitudes: &[f32], phases: &[f32]) -> Vec<f32> {
    let used: Vec<usize> = (0..phases.len().min(amplitudes.len())).filter(|i| amplitudes[*i] > 0.5 && phases[*i].is_finite()).collect();
    let mut out = vec![0.0; phases.len()];
    if used.len() < 3 {
        return out;
    }
    // Unwrap across subcarriers.
    let mut un = Vec::with_capacity(used.len());
    let mut prev = phases[used[0]];
    let mut acc = prev;
    for (k, i) in used.iter().enumerate() {
        if k > 0 {
            acc += wrap(phases[*i] - prev);
            prev = phases[*i];
        }
        un.push(acc);
    }
    #[allow(clippy::cast_precision_loss)]
    let xs: Vec<f32> = used.iter().map(|i| *i as f32).collect();
    let line = detrend_xy(&xs, &un);
    for (k, i) in used.iter().enumerate() {
        out[*i] = line[k];
    }
    out
}

#[allow(clippy::cast_precision_loss)]
fn detrend_xy(x: &[f32], y: &[f32]) -> Vec<f32> {
    let n = x.len() as f32;
    let mx = x.iter().sum::<f32>() / n;
    let my = y.iter().sum::<f32>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
    }
    let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    x.iter().zip(y).map(|(a, b)| b - my - slope * (a - mx)).collect()
}

/// A sensor's recent signal, binned at `BIN_HZ`: one value per subcarrier per bin.
#[derive(Debug, Clone, Default)]
pub struct History {
    bins: VecDeque<Vec<f32>>,
    cur_index: Option<i64>,
    cur_sum: Vec<f32>,
    cur_count: u32,
}

impl History {
    /// Adds one frame at time `t` (seconds): the sanitised phase of each subcarrier.
    #[allow(clippy::cast_possible_truncation)]
    pub fn push(&mut self, t: f64, values: &[f32]) {
        if !t.is_finite() || values.is_empty() {
            return;
        }
        let idx = (t * f64::from(BIN_HZ)).floor() as i64;
        if self.cur_sum.len() != values.len() {
            // A different radio setup: the old history can't be compared with this.
            self.clear();
            self.cur_sum = vec![0.0; values.len()];
        }
        match self.cur_index {
            Some(c) if idx == c => {}
            Some(c) if idx > c => {
                self.close_bin();
                let gap = idx - c - 1;
                if gap as f32 > 2.0 * BIN_HZ {
                    // Over two seconds of silence breaks the rhythm: start again.
                    self.bins.clear();
                } else if let Some(last) = self.bins.back().cloned() {
                    for _ in 0..gap {
                        self.bins.push_back(last.clone());
                    }
                }
                self.cur_index = Some(idx);
            }
            Some(_) => return, // A late frame from the past: ignore it.
            None => self.cur_index = Some(idx),
        }
        for (s, v) in self.cur_sum.iter_mut().zip(values) {
            *s += if v.is_finite() { *v } else { 0.0 };
        }
        self.cur_count += 1;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let cap = (MAX_SECS * BIN_HZ) as usize;
        while self.bins.len() > cap {
            self.bins.pop_front();
        }
    }

    fn close_bin(&mut self) {
        if self.cur_count > 0 {
            #[allow(clippy::cast_precision_loss)]
            let n = self.cur_count as f32;
            self.bins.push_back(self.cur_sum.iter().map(|s| s / n).collect());
        }
        self.cur_sum.iter_mut().for_each(|s| *s = 0.0);
        self.cur_count = 0;
    }

    pub fn clear(&mut self) {
        self.bins.clear();
        self.cur_index = None;
        self.cur_sum.clear();
        self.cur_count = 0;
    }

    /// Seconds of history held.
    #[allow(clippy::cast_precision_loss)]
    pub fn secs(&self) -> f32 {
        self.bins.len() as f32 / BIN_HZ
    }

    /// One subcarrier over time, unwrapped.
    fn column(&self, j: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.bins.len());
        let mut acc = 0.0;
        let mut prev = None;
        for b in &self.bins {
            let v = b.get(j).copied().unwrap_or(0.0);
            acc = match prev {
                None => v,
                Some(p) => acc + wrap(v - p),
            };
            prev = Some(v);
            out.push(acc);
        }
        out
    }
}

/// One person as one sensor sees them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PersonVitals {
    pub breathing: Option<Rate>,
    pub heart: Option<Rate>,
    /// How strongly this person shows (0..1, the strongest on this sensor is 1).
    pub strength: f32,
}

fn variance(y: &[f32]) -> f32 {
    if y.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let n = y.len() as f32;
    let m = y.iter().sum::<f32>() / n;
    y.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / n
}

/// The people one sensor can tell apart, strongest first.
///
/// The subcarriers that change most are each checked for a breathing rhythm. Those breathing at
/// the same speed (within 1.5 a minute) are taken as one person, as a person's breathing moves
/// many subcarriers together; a different speed is a different person. Weak groups (under a
/// quarter of the strongest) are dropped as echoes, as RuView's firmware does.
pub fn people(h: &History) -> Vec<PersonVitals> {
    if h.secs() < MIN_SECS {
        return Vec::new();
    }
    let width = h.bins.back().map_or(0, Vec::len);
    let mut cols: Vec<(f32, Vec<f32>)> = (0..width).map(|j| h.column(j)).map(|c| (variance(&detrend(&c)), c)).filter(|(v, _)| *v > 1e-9).collect();
    cols.sort_by(|a, b| b.0.total_cmp(&a.0));
    cols.truncate(TOP_SUBCARRIERS);
    let Some(top) = cols.first().map(|c| c.0) else { return Vec::new() };

    // (rate, energy, summed series, count)
    let mut groups: Vec<(Rate, f32, Vec<f32>, usize)> = Vec::new();
    for (var, c) in cols {
        if var < top * 0.25 {
            continue;
        }
        let Some(r) = peak(&c, BIN_HZ, BREATH_BAND) else { continue };
        if r.confidence < MIN_CONFIDENCE {
            continue;
        }
        let c = detrend(&c);
        if let Some(g) = groups.iter_mut().find(|g| (g.0.per_min - r.per_min).abs() < 1.5) {
            // Line the signs up before adding, or opposite swings would cancel.
            let dot: f32 = g.2.iter().zip(&c).map(|(a, b)| a * b).sum();
            let sign = if dot < 0.0 { -1.0 } else { 1.0 };
            g.2.iter_mut().zip(&c).for_each(|(a, b)| *a += sign * b);
            g.1 = g.1.max(var);
            g.3 += 1;
        } else {
            groups.push((r, var, c, 1));
        }
    }
    let strongest = groups.iter().map(|g| g.1).fold(0.0f32, f32::max);
    groups.sort_by(|a, b| b.1.total_cmp(&a.1));
    groups.truncate(MAX_PEOPLE_PER_NODE);
    groups
        .into_iter()
        .map(|(r, e, sum, _)| {
            let breathing = peak(&sum, BIN_HZ, BREATH_BAND).filter(|b| b.confidence >= MIN_CONFIDENCE).or(Some(r));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let hp = high_pass(&sum, BIN_HZ as usize);
            let heart = peak(&hp, BIN_HZ, HEART_BAND).filter(|h| h.confidence >= MIN_CONFIDENCE);
            PersonVitals { breathing, heart, strength: if strongest > 0.0 { e / strongest } else { 0.0 } }
        })
        .collect()
}

/// Rescue check colours, after the START triage RuView's search tool uses. There's deliberately
/// no "deceased": a sensor that hears nothing can't tell you that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// Red: get to them first.
    Urgent,
    /// Yellow: someone is there and breathing; reach them soon.
    Serious,
    /// Grey: nothing picked up. Not proof that no one is there.
    NothingFound,
}

impl Check {
    pub fn label(self) -> &'static str {
        match self {
            Check::Urgent => "URGENT",
            Check::Serious => "SOMEONE",
            Check::NothingFound => "NOTHING FOUND",
        }
    }
    pub fn colour(self) -> [f32; 3] {
        match self {
            Check::Urgent => [0.92, 0.22, 0.20],
            Check::Serious => [0.95, 0.78, 0.18],
            Check::NothingFound => [0.55, 0.57, 0.60],
        }
    }
}

/// The rescue check for one sensor: its breathing reading and its motion (0..1).
pub fn assess(breathing: Option<Rate>, motion: f32) -> (Check, &'static str) {
    let still = motion < 0.05;
    let small = motion < 0.3;
    match breathing {
        None if still => (Check::NothingFound, "No breathing or movement picked up. That does NOT mean no one is there."),
        None => (Check::Urgent, "Movement but no steady breathing. Could be a person in trouble, or wind, a fan or an animal."),
        Some(b) if b.per_min < 10.0 => (Check::Urgent, "Breathing very slowly."),
        Some(b) if b.per_min > 30.0 => (Check::Urgent, "Breathing very fast."),
        Some(_) if still => (Check::Urgent, "Breathing but not moving."),
        Some(_) if small => (Check::Serious, "Breathing, small movements."),
        Some(_) => (Check::Serious, "Breathing and moving. Call out and see if they answer."),
    }
}

/// Things worth a warning while watching someone, as RuView's health modules raise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    Fall,
    /// Breathing stopped being picked up for this many seconds while someone was there.
    BreathingPause(u32),
    BreathingFast,
    BreathingSlow,
}

impl Alert {
    pub fn text(&self) -> String {
        match self {
            Alert::Fall => "Possible fall".into(),
            Alert::BreathingPause(s) => format!("No breathing picked up for {s} s"),
            Alert::BreathingFast => "Breathing fast (over 30 a minute)".into(),
            Alert::BreathingSlow => "Breathing slow (under 10 a minute)".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::cast_precision_loss)]
    fn wave(per_min: f32, secs: f32, amp: f32) -> Vec<f32> {
        let n = (secs * BIN_HZ) as usize;
        (0..n).map(|i| amp * (std::f32::consts::TAU * per_min / 60.0 * i as f32 / BIN_HZ).sin()).collect()
    }

    fn noise(n: usize, seed: &mut u32) -> Vec<f32> {
        (0..n)
            .map(|_| {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                #[allow(clippy::cast_precision_loss)]
                let r = (*seed % 10_000) as f32 / 10_000.0 - 0.5;
                r
            })
            .collect()
    }

    #[test]
    fn finds_breathing_and_heart_rates() {
        let b = peak(&wave(15.0, 40.0, 1.0), BIN_HZ, BREATH_BAND).unwrap();
        assert!((b.per_min - 15.0).abs() < 0.5 && b.confidence > 0.8, "{b:?}");
        let h = peak(&wave(72.0, 40.0, 1.0), BIN_HZ, HEART_BAND).unwrap();
        assert!((h.per_min - 72.0).abs() < 1.0, "{h:?}");
    }

    #[test]
    fn plain_noise_has_low_confidence_and_flat_has_none() {
        let mut seed = 99;
        let n = noise(800, &mut seed);
        let r = peak(&n, BIN_HZ, BREATH_BAND).map_or(0.0, |r| r.confidence);
        assert!(r < MIN_CONFIDENCE, "noise confidence {r}");
        assert!(peak(&[0.0; 500], BIN_HZ, BREATH_BAND).is_none());
        assert!(peak(&[1.0; 10], BIN_HZ, BREATH_BAND).is_none());
        assert!(peak(&wave(15.0, 40.0, 1.0), 0.0, BREATH_BAND).is_none());
    }

    #[test]
    fn sanitize_removes_the_per_packet_clock_slope() {
        let amps = vec![10.0; 20];
        // Same body signal on subcarrier 5; two packets with different random slopes and offsets.
        let make = |slope: f32, off: f32, body: f32| -> Vec<f32> { (0..20).map(|i| wrap(off + slope * i as f32 + if i == 5 { body } else { 0.0 })).collect() };
        let a = sanitize(&amps, &make(0.9, 2.0, 0.3));
        let b = sanitize(&amps, &make(-1.7, -0.4, 0.3));
        for i in 0..20 {
            assert!((a[i] - b[i]).abs() < 1e-3, "subcarrier {i}: {} vs {}", a[i], b[i]);
        }
        // Empty subcarriers come out as 0.
        let mut amps0 = amps.clone();
        amps0[3] = 0.0;
        assert_eq!(sanitize(&amps0, &make(0.2, 0.0, 0.0))[3], 0.0);
        assert!(sanitize(&[], &[]).is_empty());
    }

    /// Frames as a sensor would send them, with two people breathing at different speeds on
    /// different subcarriers, plus noise, at an uneven ~50 frames a second.
    #[allow(clippy::cast_precision_loss)]
    fn two_people(secs: f64) -> History {
        let mut h = History::default();
        let mut seed = 7;
        let mut t = 0.0;
        while t < secs {
            let n = noise(32, &mut seed);
            let tf = t as f32;
            let vals: Vec<f32> = (0..32)
                .map(|j| {
                    let a = if (4..10).contains(&j) { 0.4 * (std::f32::consts::TAU * 0.25 * tf).sin() } else { 0.0 };
                    let b = if (18..22).contains(&j) { 0.3 * (std::f32::consts::TAU * 0.5 * tf).sin() } else { 0.0 };
                    a + b + n[j] * 0.05
                })
                .collect();
            h.push(t, &vals);
            t += 0.015 + f64::from(n[0].abs()) * 0.02;
        }
        h
    }

    #[test]
    fn two_people_breathing_at_different_speeds_are_told_apart() {
        let h = two_people(45.0);
        let p = people(&h);
        assert_eq!(p.len(), 2, "{p:?}");
        let rates: Vec<f32> = p.iter().map(|x| x.breathing.unwrap().per_min).collect();
        assert!((rates[0] - 15.0).abs() < 1.0, "{rates:?}");
        assert!((rates[1] - 30.0).abs() < 1.0, "{rates:?}");
        assert!((p[0].strength - 1.0).abs() < 1e-6 && p[1].strength < 1.0);
    }

    #[test]
    fn too_little_history_gives_nobody() {
        assert!(people(&two_people(5.0)).is_empty());
        assert!(people(&History::default()).is_empty());
    }

    #[test]
    fn history_survives_gaps_late_frames_and_size_changes() {
        let mut h = History::default();
        for i in 0..100 {
            h.push(f64::from(i) * 0.05, &[1.0, 2.0]);
        }
        assert!((h.secs() - 4.95).abs() < 0.1);
        h.push(1.0, &[9.0, 9.0]); // late: ignored
        h.push(5.5, &[1.0, 2.0]); // short gap: filled
        assert!(h.secs() > 5.0);
        h.push(20.0, &[1.0, 2.0]); // long gap: restart
        assert!(h.secs() < 1.0);
        h.push(20.1, &[1.0, 2.0, 3.0]); // more subcarriers: restart
        assert!(h.secs() < 0.2);
        h.push(f64::NAN, &[1.0]);
        h.push(30.0, &[]);
        for i in 0..2000 {
            h.push(100.0 + f64::from(i) * 0.05, &[0.0, 0.0, 0.0]);
        }
        assert!(h.secs() <= MAX_SECS + 0.1);
    }

    #[test]
    fn rescue_check_follows_start_without_ever_saying_deceased() {
        let b = |r| Some(Rate { per_min: r, confidence: 0.9 });
        assert_eq!(assess(None, 0.0).0, Check::NothingFound);
        assert!(assess(None, 0.0).1.contains("NOT"));
        assert_eq!(assess(None, 0.5).0, Check::Urgent);
        assert_eq!(assess(b(6.0), 0.2).0, Check::Urgent);
        assert_eq!(assess(b(35.0), 0.2).0, Check::Urgent);
        assert_eq!(assess(b(15.0), 0.0).0, Check::Urgent);
        assert_eq!(assess(b(15.0), 0.1).0, Check::Serious);
        assert_eq!(assess(b(15.0), 0.8).0, Check::Serious);
    }
}
