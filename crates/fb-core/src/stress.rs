//! Long stress runs for the overnight test (`cargo test --release -- --ignored stress`).
//! Each one runs for `FB_STRESS_SECS` seconds (default 30) and feeds random and damaged input
//! to everything that reads outside data, checking nothing panics and limits hold.

use crate::learn::Learner;
use crate::room::{Estimate, Room};
use crate::sensing::{demo_packets, Hub};
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    #[allow(clippy::cast_possible_truncation)]
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    #[allow(clippy::cast_precision_loss)]
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() % 1_000_000) as f32 / 1_000_000.0 * (hi - lo)
    }
    fn bytes(&mut self, max: usize) -> Vec<u8> {
        let n = self.below(max);
        #[allow(clippy::cast_possible_truncation)]
        (0..n).map(|_| self.next() as u8).collect()
    }
    /// Text that looks partly real: real words, numbers, junk and odd characters.
    fn text(&mut self, words: &[&str], max_lines: usize) -> String {
        let mut s = String::new();
        for _ in 0..self.below(max_lines) {
            for _ in 0..self.below(9) {
                match self.below(7) {
                    0..=2 => s.push_str(words[self.below(words.len())]),
                    3 => s.push_str(&format!("{}", self.f(-1e4, 1e4))),
                    4 => s.push_str(["NaN", "inf", "-0", "1e999", "\u{0}", "\u{202e}", "é", "../", "$(x)", ";", "'", "\""][self.below(12)]),
                    5 => s.push_str(&String::from_utf8_lossy(&self.bytes(12))),
                    _ => s.push_str(&format!("{}", self.below(300))),
                }
                s.push(if self.below(5) == 0 { '\t' } else { ' ' });
            }
            s.push('\n');
        }
        s
    }
}

fn budget() -> Duration {
    Duration::from_secs(std::env::var("FB_STRESS_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(30))
}

fn seed() -> u64 {
    std::env::var("FB_STRESS_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x9E37_79B9_7F4A_7C15) | 1
}

#[test]
#[ignore = "long: overnight test"]
fn stress_readers_never_panic() {
    let mut r = Rng(seed());
    let end = Instant::now() + budget();
    let words = [
        "room", "area", "item", "node", "bed", "desk", "tree", "router", "stop", "cell", "learned", "lying", "sitting", "standing", "counter", "coffee-area", "sha256", "SHA256", "(", ")", "=", "ubuntu", "iso", "x86_64", "amd64", "menuentry", "linux", "---", "initrd", "{", "}", "\"", ":", "-", "sketch", "pico", "esp32", "uno", "PKGBUILD", "docker-compose.yml", "deploy/", "./install.sh", "sudo", "curl", "|", "bash", "[env:pico]", "board", "=", "rpipico", "attached", "kbd", "mouse", "image", "%", "MB", "copied", "CHECK",
    ];
    let mut rounds = 0u64;
    while Instant::now() < end {
        rounds += 1;
        let t = r.text(&words, 60);
        let room = Room::from_text(&t);
        assert!(room.items.len() <= crate::room::MAX_ITEMS && room.width.is_finite() && room.depth >= 1.0);
        assert_eq!(Room::from_text(&room.to_text()), room, "a room survives saving and loading");
        let l = Learner::from_text(&t);
        let g = l.guesses(room.width, room.depth);
        for x in g {
            assert!(x.sure.is_finite() && (0.0..=1.0).contains(&x.sure));
        }
        let _ = l.room_size(&[(0.1, 0.1)]);
        let _ = crate::ruview::parse(&r.bytes(400));
        let paths: Vec<String> = t.lines().take(40).map(str::to_string).collect();
        let _ = crate::myrepos::classify(&paths, &t, Some(&t), &[("a".into(), t.clone())], r.below(2) == 0);
        let _ = crate::myrepos::readme_commands(&t, &paths);
        if crate::myrepos::check_ssh_target(&t).is_ok() {
            assert!(!t.starts_with('-') && !t.contains(char::is_whitespace), "unsafe ssh target allowed: {t:?}");
        }
        let _ = crate::helper::parse_status(&t);
        let _ = crate::oslist::pick_sums(&t, "*.iso");
        let _ = crate::oslist::pick_fedora(&t, "Server");
        let _ = crate::oslist::pick_alpine(&t, "alpine-standard");
        let _ = crate::oswrite::progress(&t);
        let _ = crate::oswrite::read_back(&t);
        let grub = crate::autoinstall::edit_grub(&t);
        assert!(grub.len() < t.len() * 2 + 1000);
        let _ = crate::autoinstall::check_keys(&t);
        if crate::autoinstall::check_hostname(&t).is_ok() {
            assert!(t.len() <= 63 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        }
        let _ = crate::autoinstall::check_username(&t);
        let _ = crate::sorting::guess(&t, &t, &paths);
        let _ = crate::online::guess_boards(&t);
    }
    eprintln!("{rounds} rounds of random input");
    assert!(rounds > 0);
}

#[test]
#[ignore = "long: overnight test"]
fn stress_hours_of_sensing() {
    let mut r = Rng(seed() ^ 0xABCD);
    let end = Instant::now() + budget();
    let room = Room::from_text("room 5 4 2.5\nnode 1 0.2 1 0.2 45\nnode 2 4.8 1 0.2 315\nnode 3 0.2 1 3.8 135\nitem router 2.5 3.9 0.3 0.2 0.06\n");
    let mut hub = Hub::default();
    let mut learner = Learner::default();
    let mut now = 0.0f64;
    let mut frames = 0u64;
    while Instant::now() < end {
        now += 0.1;
        frames += 1;
        for p in demo_packets(&room, now) {
            // Some packets get damaged on the way.
            let mut p = p;
            if r.below(50) == 0 && !p.is_empty() {
                let i = r.below(p.len());
                p[i] ^= 0x5A;
            }
            hub.ingest(&p, now, "demo");
        }
        if r.below(100) == 0 {
            hub.ingest(&r.bytes(300), now, "wifi");
        }
        if frames.is_multiple_of(10) {
            let live = hub.live(&room, now);
            assert!(live.people.len() <= crate::sensing::MAX_PEOPLE);
            for p in &live.people {
                assert!(p.at.x.is_finite() && p.at.z.is_finite());
            }
            let seen: Vec<(u32, Estimate, f32)> = live.people.iter().map(|p| (p.id, p.at, p.breathing_bpm)).collect();
            learner.observe(&seen, now, 1.0);
            assert!(hub.alerts.len() < 1000, "alerts are bounded");
        }
        if frames.is_multiple_of(36_000) {
            // Every simulated hour: save and reload what's learned, and check the guesses.
            let back = Learner::from_text(&learner.to_text());
            assert_eq!(back.stops.len(), learner.stops.len());
            let _ = learner.guesses(room.width, room.depth);
        }
    }
    eprintln!("{:.1} simulated hours, {} stops learned", now / 3600.0, learner.stops.len());
}
