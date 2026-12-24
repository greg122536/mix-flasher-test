//! The room, the sensors and what's learned: driven the same way as the desktop Live view
//! (mix-flasher's live.rs), and kept in the same files.

use fb_core::learn::{self, Learner};
use fb_core::render::{Live, PersonView};
use fb_core::room::{self, Node, Room, V3};
use fb_core::ruview::{parse, sender_allowed, Packet};
use fb_core::sensing::{Hub, LIVE_SECS};
use std::io::Write;
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Reads a file of ours; a link in its place is refused rather than followed.
pub fn read_private(path: &Path) -> Option<String> {
    if std::fs::symlink_metadata(path).ok()?.file_type().is_symlink() {
        eprintln!("{} is a link, not a file: not reading it.", path.display());
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Saves by writing a new private file and renaming it over the old one, so a crash never leaves
/// half a file, and a link planted at either name is never written through.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(text.as_bytes())?;
    std::fs::rename(&tmp, path)
}

fn load_room(path: &Path) -> Room {
    read_private(path).map(|t| Room::from_text(&t)).unwrap_or_else(|| {
        // No made-up furniture: the room is learned from how it's used (see learn.rs).
        let mut r = Room { width: 6.0, depth: 5.0, ..Room::default() };
        for (id, x, z, h) in [(1u8, 0.15, 0.15, 45.0), (2, 5.85, 0.15, 315.0), (3, 0.15, 4.85, 135.0)] {
            r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: h });
        }
        r
    })
}

pub struct Sense {
    pub room: Room,
    pub hub: Hub,
    learner: Learner,
    people: Vec<PersonView>,
    room_file: PathBuf,
    learned_file: PathBuf,
    last_learn: f64,
    last_save: f64,
}

impl Sense {
    /// `dir` is the data folder, already made private.
    pub fn load(dir: &Path) -> Sense {
        let room_file = dir.join("room.txt");
        let learned_file = dir.join("learned.txt");
        Sense {
            room: load_room(&room_file),
            hub: Hub::default(),
            learner: read_private(&learned_file).map(|t| Learner::from_text(&t)).unwrap_or_default(),
            people: Vec::new(),
            room_file,
            learned_file,
            last_learn: 0.0,
            last_save: 0.0,
        }
    }

    /// A packet from the network: home addresses only, and never in place of a sensor that's
    /// currently talking over its cable.
    pub fn network(&mut self, bytes: &[u8], now: f64, from: IpAddr) {
        if !sender_allowed(from) {
            return;
        }
        if self.hub.nodes.values().any(|n| n.via == "usb") {
            let id = match parse(bytes) {
                Ok(Packet::Csi { node, .. } | Packet::Features { node, .. } | Packet::State { node, .. } | Packet::Wasm { node, .. }) => Some(node),
                Ok(Packet::Vitals(v)) => Some(v.node),
                _ => None,
            };
            if id.and_then(|id| self.hub.nodes.get(&id)).is_some_and(|n| n.via == "usb" && now - n.last_seen <= LIVE_SECS) {
                return;
            }
        }
        self.hub.ingest_from(bytes, now, from);
    }

    pub fn cable(&mut self, bytes: &[u8], now: f64) {
        self.hub.ingest(bytes, now, "usb");
    }

    /// What to draw now; also feeds the learner.
    pub fn live(&mut self, now: f64) -> Live {
        let live = self.hub.live(&self.room, now);
        self.people.clone_from(&live.people);
        self.learn(now);
        live
    }

    /// Feeds what's sensed to the learner; now and then builds the room from it.
    fn learn(&mut self, now: f64) {
        #[allow(clippy::cast_possible_truncation)]
        let dt = (now - self.last_learn) as f32;
        if dt < 1.0 {
            return;
        }
        self.last_learn = now;
        let seen: Vec<(u32, room::Estimate, f32)> = self.people.iter().map(|p| (p.id, p.at, p.breathing_bpm)).collect();
        self.learner.observe(&seen, now, dt);
        if now - self.last_save >= 60.0 {
            self.last_save = now;
            if let Err(e) = write_private(&self.learned_file, &self.learner.to_text()) {
                eprintln!("Couldn't save what's been learned: {e}");
            }
            self.build_from_learned(0.6);
        }
    }

    /// Room size and the surer furniture guesses, from what's been learned.
    fn build_from_learned(&mut self, min_sure: f32) {
        let sensors: Vec<(f32, f32)> = self.room.nodes.iter().map(|n| (n.pos.x, n.pos.z)).collect();
        if let Some((w, d)) = self.learner.room_size(&sensors) {
            if !self.room.outdoor && ((w - self.room.width).abs() > 0.2 || (d - self.room.depth).abs() > 0.2) {
                self.room.width = w;
                self.room.depth = d;
                self.room.tidy();
            }
        }
        let mut added = 0;
        for g in self.learner.guesses(self.room.width, self.room.depth) {
            if g.sure < min_sure {
                continue;
            }
            let clash = self.room.items.iter().any(|i| i.kind == g.item.kind && (i.x - g.item.x).hypot(i.z - g.item.z) < 1.0);
            if !clash {
                learn::confirm(&mut self.room, &g);
                added += 1;
            }
        }
        if added > 0 {
            if let Err(e) = write_private(&self.room_file, &self.room.to_text()) {
                eprintln!("Couldn't save the room: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fb_core::sensing::demo_packets;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mfhub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saved_files_are_private_and_links_are_not_followed() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("files");
        let f = d.join("learned.txt");
        write_private(&f, "learned 5\n").unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(read_private(&f).unwrap(), "learned 5\n");
        let other = d.join("other");
        std::fs::write(&other, "untouched").unwrap();
        std::os::unix::fs::symlink(&other, d.join("room.tmp")).unwrap();
        std::os::unix::fs::symlink(&other, d.join("room.txt")).unwrap();
        assert!(read_private(&d.join("room.txt")).is_none());
        write_private(&d.join("room.txt"), "room 6 5 2.5\n").unwrap();
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "untouched");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn home_network_and_cable_packets_reach_the_hub() {
        let d = temp("packets");
        let mut s = Sense::load(&d);
        let packets = demo_packets(&s.room, 0.0);
        for p in &packets {
            s.network(p, 0.0, "203.0.113.9".parse().unwrap());
        }
        assert!(s.hub.nodes.is_empty(), "nothing from outside the home network");
        for p in &packets {
            s.cable(p, 0.0);
        }
        let before = s.hub.nodes[&1].packets;
        for p in &packets {
            s.network(p, 1.0, "192.168.1.7".parse().unwrap());
        }
        assert_eq!(s.hub.nodes[&1].packets, before, "the cable wins while it's talking");
        for p in &packets {
            s.network(p, 60.0, "192.168.1.7".parse().unwrap());
        }
        assert!(s.hub.nodes[&1].packets > before);
        assert_eq!(s.live(60.0).live_nodes.len(), 3);
        std::fs::remove_dir_all(d).unwrap();
    }
}
