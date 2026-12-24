//! Wall scan: readings from the "Wall wire finder" board (the 50/60 Hz field around live mains
//! cables), laid out along the wall as the person slides it. It's a hint, never a go-ahead to
//! drill: cables with nothing switched on, shielded, deep or behind foil and metal can be
//! missed, and pipes and studs aren't seen at all.

/// One reading from the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub hz50: f32,
    pub hz60: f32,
}

impl Reading {
    #[must_use]
    pub fn strength(&self) -> f32 {
        self.hz50.max(self.hz60)
    }
}

/// Reads a line like `MF1 12.5 3.1 40`. Anything else (start-up chatter) is None.
#[must_use]
pub fn parse(line: &str) -> Option<Reading> {
    let mut w = line.split_whitespace();
    if w.next()? != "MF1" {
        return None;
    }
    let a: f32 = w.next()?.parse().ok()?;
    let b: f32 = w.next()?.parse().ok()?;
    (a.is_finite() && b.is_finite() && a >= 0.0 && b >= 0.0 && a < 1e5 && b < 1e5).then_some(Reading { hz50: a, hz60: b })
}

pub const WARNING: &str = "A hint, not a guarantee. It only finds cables carrying mains voltage near the surface. It misses cables that are switched off, shielded, deep, or behind foil, tiles or metal, and it doesn't see pipes or studs. Never drill, cut or nail because of it: switch the circuit off at the breaker and use a proper detector before any work.";

/// A scan along a wall: a baseline taken away from walls, then readings at marked positions.
#[derive(Debug, Default, Clone)]
pub struct Scan {
    baseline: Vec<f32>,
    /// Readings since the last mark (averaged into the next point).
    pending: Vec<Reading>,
    /// (position in cm from the start, average strength, 50 Hz share)
    pub points: Vec<(u32, f32, f32)>,
    pub step_cm: u32,
}

impl Scan {
    #[must_use]
    pub fn new(step_cm: u32) -> Scan {
        Scan { step_cm: step_cm.clamp(1, 100), ..Scan::default() }
    }
    /// Clears the strip but keeps the air measurement.
    pub fn restart(&mut self, step_cm: u32) {
        self.points.clear();
        self.pending.clear();
        self.step_cm = step_cm.clamp(1, 100);
    }
    /// Adds a reading taken in the air, away from walls and cables.
    pub fn calibrate(&mut self, r: Reading) {
        self.baseline.push(r.strength());
        if self.baseline.len() > 50 {
            self.baseline.remove(0);
        }
    }
    #[must_use]
    pub fn calibrated(&self) -> bool {
        self.baseline.len() >= 10
    }
    fn base(&self) -> f32 {
        let mut b = self.baseline.clone();
        b.sort_by(f32::total_cmp);
        b.get(b.len() / 2).copied().unwrap_or(0.0).max(0.5)
    }
    /// A live reading, held until the next mark.
    pub fn add(&mut self, r: Reading) {
        self.pending.push(r);
        if self.pending.len() > 100 {
            self.pending.remove(0);
        }
    }
    /// How strong a reading is compared with the baseline: 0 is like the air, 1 is very strong
    /// (about 30 times the baseline or more).
    #[must_use]
    pub fn level(&self, r: f32) -> f32 {
        ((r / self.base()).max(1.0).log10() / 30f32.log10()).clamp(0.0, 1.0)
    }
    /// Saves the readings since the last mark as the next point along the wall.
    pub fn mark(&mut self) -> Option<(u32, f32)> {
        if self.pending.is_empty() {
            return None;
        }
        let n = self.pending.len() as f32;
        let avg = self.pending.iter().map(Reading::strength).sum::<f32>() / n;
        let share50 = self.pending.iter().map(|r| r.hz50 / (r.hz50 + r.hz60).max(1e-3)).sum::<f32>() / n;
        let at = self.points.len() as u32 * self.step_cm;
        self.points.push((at, avg, share50));
        self.pending.clear();
        Some((at, avg))
    }
    /// The places that stand out: at least 3× the baseline and above both neighbours.
    #[must_use]
    pub fn likely(&self) -> Vec<u32> {
        let base = self.base();
        let p = &self.points;
        (0..p.len())
            .filter(|&i| {
                let v = p[i].1;
                let left = i.checked_sub(1).map_or(0.0, |j| p[j].1);
                let right = p.get(i + 1).map_or(0.0, |q| q.1);
                v >= 3.0 * base && v >= left && v >= right
            })
            .map(|i| p[i].0)
            .collect()
    }
    /// Which mains frequency this home has, once there's enough to tell.
    #[must_use]
    pub fn mains_hz(&self) -> Option<u32> {
        let strong: Vec<f32> = self.points.iter().filter(|p| p.1 >= 3.0 * self.base()).map(|p| p.2).collect();
        if strong.is_empty() {
            return None;
        }
        let share = strong.iter().sum::<f32>() / strong.len() as f32;
        if share > 0.65 {
            Some(50)
        } else if share < 0.35 {
            Some(60)
        } else {
            None
        }
    }
    /// A plain summary for the person.
    #[must_use]
    pub fn summary(&self) -> String {
        if self.points.is_empty() {
            return "Mark a few spots along the wall to build the strip.".into();
        }
        let hz = self.mains_hz().map(|h| format!(" ({h} Hz mains)")).unwrap_or_default();
        match self.likely().as_slice() {
            [] => format!("Nothing stood out over {} cm. That doesn't mean there are no cables. {WARNING}", self.points.last().map_or(0, |p| p.0)),
            l => format!(
                "Strongest at {}{hz}. A live cable may run there, often straight up or down from a switch or socket. {WARNING}",
                l.iter().map(|c| format!("{c} cm")).collect::<Vec<_>>().join(", ")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_and_chatter_ignored() {
        assert_eq!(parse("MF1 12.5 3.0 40"), Some(Reading { hz50: 12.5, hz60: 3.0 }));
        assert_eq!(parse("ets Jun  8 2016 00:22:57"), None);
        assert_eq!(parse("MF1 nan 1 2"), None);
        assert_eq!(parse("MF1 -1 1 2"), None);
        assert_eq!(parse("MF1 1"), None);
    }

    #[test]
    fn a_strong_spot_is_found_and_the_mains_frequency_told() {
        let mut s = Scan::new(10);
        for _ in 0..20 {
            s.calibrate(Reading { hz50: 1.0, hz60: 0.3 });
        }
        assert!(s.calibrated());
        for v in [1.2, 1.5, 6.0, 30.0, 8.0, 1.4, 1.1] {
            for _ in 0..5 {
                s.add(Reading { hz50: v, hz60: v * 0.1 });
            }
            s.mark();
        }
        assert_eq!(s.likely(), vec![30]);
        assert_eq!(s.mains_hz(), Some(50));
        assert!(s.summary().contains("30 cm") && s.summary().contains("Never drill"));
        assert!(s.level(30.0) > 0.9 && s.level(1.0) < 0.05);
        assert!(s.mark().is_none(), "nothing new since the last mark");
        s.restart(5);
        assert!(s.points.is_empty() && s.calibrated() && s.step_cm == 5);
    }

    #[test]
    fn a_quiet_wall_says_so_without_promising_anything() {
        let mut s = Scan::new(10);
        for _ in 0..10 {
            s.calibrate(Reading { hz50: 0.2, hz60: 1.0 });
        }
        for _ in 0..5 {
            s.add(Reading { hz50: 0.2, hz60: 1.1 });
            s.mark();
        }
        assert!(s.likely().is_empty());
        assert!(s.summary().contains("doesn't mean there are no cables"));
    }
}
