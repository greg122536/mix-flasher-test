//! More than one space (rooms, a yard, woods), each with its own plan, sensors and learned data.
//!
//! - Storage: `<data>/spaces/<name>/` holds `room.txt`, `learned.txt` and `space.txt`. Folders are
//!   private (0700), files 0600, links are refused and only plain names are accepted.
//! - Sensors: a sensor belongs to the space whose plan it's on.
//! - Layout: a space can sit next to another (left, right, above or below on the plan). Spaces
//!   that share a wall get a doorway in it, and you can walk through.

use crate::learn::Learner;
use crate::room::{Door, Node, Room, V3};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

pub const MAX_SPACES: usize = 24;
pub const MAX_NAME: usize = 32;
/// The space made from the single room of earlier versions.
pub const FIRST: &str = "Home";
const MAX_FILE: u64 = 32 * 1024 * 1024;

/// A name that's safe as a folder name: letters, digits, spaces, `-`, `_` and `'`.
#[must_use]
pub fn valid_name(s: &str) -> Option<String> {
    let s = s.trim();
    let ok = !s.is_empty() && s.chars().count() <= MAX_NAME && s.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\''));
    ok.then(|| s.to_string())
}

/// Which side of another space, as seen on the plan (above is towards the top of the screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Above, Side::Below];
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Above => "above",
            Side::Below => "below",
        }
    }
    #[must_use]
    pub fn from_word(s: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|x| x.word() == s)
    }
}

/// "Next to this space, on this side."
pub type NextTo = Option<(String, Side)>;

/// What's saved for one space.
#[derive(Debug, Clone, Default)]
pub struct Space {
    pub name: String,
    pub room: Room,
    pub learner: Learner,
    pub next_to: NextTo,
}

/// The plan a first run starts with: no furniture (it's learned from use), three sensors.
#[must_use]
pub fn first_room() -> Room {
    let mut r = Room { width: 6.0, depth: 5.0, ..Room::default() };
    for (id, x, z, h) in [(1u8, 0.15, 0.15, 45.0), (2, 5.85, 0.15, 315.0), (3, 0.15, 4.85, 135.0)] {
        r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: h });
    }
    r
}

// ---------------------------------------------------------------- files

fn fail(msg: String) -> std::io::Error {
    std::io::Error::other(msg)
}

/// Makes a private folder, refusing anything already there that isn't a real folder.
fn private_dir(p: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err(fail(format!("{} isn't a folder", p.display()))),
        Err(_) => std::fs::DirBuilder::new().mode(0o700).create(p)?,
    }
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
}

/// The file's text; `None` if there's no such file. A link or anything else is an error.
fn read_private(p: &Path) -> std::io::Result<Option<String>> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_file() => {
            let mut s = String::new();
            std::fs::File::open(p)?.take(MAX_FILE).read_to_string(&mut s)?;
            Ok(Some(s))
        }
        Ok(_) => Err(fail(format!("{} isn't a plain file, so it wasn't read", p.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes a new 0600 file and renames it over the old one, so a crash never leaves half a file.
fn write_private(p: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_file()) {
        return Err(fail(format!("{} isn't a plain file, so it wasn't written", p.display())));
    }
    let tmp = p.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(text.as_bytes())?;
    drop(f);
    std::fs::rename(&tmp, p)
}

/// The spaces kept under one data folder.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Opens the store under `root` (the app's data folder). The first time, the single room of
    /// earlier versions becomes the space "Home".
    pub fn open(root: &Path) -> std::io::Result<Store> {
        std::fs::create_dir_all(root)?;
        let s = Store { root: root.to_path_buf() };
        let dir = s.dir();
        if std::fs::symlink_metadata(&dir).is_err() {
            s.migrate()?;
        }
        private_dir(&dir)?;
        if s.names().is_empty() {
            s.create(FIRST, &first_room())?;
        }
        Ok(s)
    }

    fn dir(&self) -> PathBuf {
        self.root.join("spaces")
    }

    fn folder(&self, name: &str) -> std::io::Result<PathBuf> {
        let n = valid_name(name).filter(|n| n == name).ok_or_else(|| fail("That isn't a usable name.".into()))?;
        let p = self.dir().join(n);
        if std::fs::symlink_metadata(&p).is_ok_and(|m| !m.is_dir()) {
            return Err(fail(format!("{} isn't a folder", p.display())));
        }
        Ok(p)
    }

    /// Everything is copied into a new folder first, which is then renamed into place; only
    /// after that are the old files removed.
    fn migrate(&self) -> std::io::Result<()> {
        let old = [self.root.join("room.txt"), self.root.join("learned.txt")];
        // A link is left alone (and not followed).
        let plain = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
        let room = if plain(&old[0]) { read_private(&old[0])? } else { None };
        let learned = if plain(&old[1]) { read_private(&old[1])? } else { None };
        let staging = self.root.join("spaces.new");
        if std::fs::symlink_metadata(&staging).is_ok_and(|m| m.is_dir()) {
            std::fs::remove_dir_all(&staging)?; // left by an interrupted first run; originals are intact
        }
        private_dir(&staging)?;
        let home = staging.join(FIRST);
        private_dir(&home)?;
        write_private(&home.join("room.txt"), &room.clone().unwrap_or_else(|| first_room().to_text()))?;
        if let Some(l) = &learned {
            write_private(&home.join("learned.txt"), l)?;
        }
        std::fs::rename(&staging, self.dir())?;
        for (p, had) in old.iter().zip([room.is_some(), learned.is_some()]) {
            if had {
                std::fs::remove_file(p)?;
            }
        }
        Ok(())
    }

    /// Space names, "Home" first, then by name.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| valid_name(n).as_deref() == Some(n))
            .collect();
        v.sort_by_key(|n| (n != FIRST, n.to_lowercase()));
        v.truncate(MAX_SPACES);
        v
    }

    fn create(&self, name: &str, room: &Room) -> std::io::Result<()> {
        let p = self.folder(name)?;
        private_dir(&p)?;
        write_private(&p.join("room.txt"), &room.to_text())
    }

    /// Checks a new name: usable, and not taken (whatever the capitals).
    fn free_name(&self, name: &str, ignore: Option<&str>) -> std::io::Result<String> {
        let n = valid_name(name).ok_or_else(|| fail(format!("Use letters, digits, spaces, - or _ (up to {MAX_NAME}).")))?;
        if self.names().iter().any(|x| Some(x.as_str()) != ignore && x.to_lowercase() == n.to_lowercase()) {
            return Err(fail(format!("There's already a space called {n}.")));
        }
        Ok(n)
    }

    /// Adds an empty space (no sensors, nothing learned) and returns its name.
    pub fn add(&self, name: &str) -> std::io::Result<String> {
        if self.names().len() >= MAX_SPACES {
            return Err(fail(format!("That's the most spaces there can be ({MAX_SPACES}).")));
        }
        let n = self.free_name(name, None)?;
        self.create(&n, &Room { width: 5.0, depth: 4.0, ..Room::default() })?;
        Ok(n)
    }

    pub fn load(&self, name: &str) -> std::io::Result<Space> {
        let p = self.folder(name)?;
        let room = read_private(&p.join("room.txt"))?.map_or_else(Room::default, |t| Room::from_text(&t));
        let learner = read_private(&p.join("learned.txt"))?.map_or_else(Learner::default, |t| Learner::from_text(&t));
        let next_to = read_private(&p.join("space.txt"))?.and_then(|t| {
            let (side, other) = t.lines().next()?.strip_prefix("next ")?.split_once(' ')?;
            Some((valid_name(other)?, Side::from_word(side)?))
        });
        Ok(Space { name: name.to_string(), room, learner, next_to })
    }

    pub fn save_room(&self, name: &str, room: &Room) -> std::io::Result<()> {
        write_private(&self.folder(name)?.join("room.txt"), &room.to_text())
    }

    pub fn save_learned(&self, name: &str, learner: &Learner) -> std::io::Result<()> {
        write_private(&self.folder(name)?.join("learned.txt"), &learner.to_text())
    }

    pub fn forget_learned(&self, name: &str) -> std::io::Result<()> {
        // Also any copy an interrupted first run may have left behind.
        if name == FIRST {
            let _ = std::fs::remove_file(self.root.join("learned.txt"));
        }
        match std::fs::remove_file(self.folder(name)?.join("learned.txt")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn save_next_to(&self, name: &str, next_to: &NextTo) -> std::io::Result<()> {
        let text = next_to.as_ref().map_or_else(String::new, |(other, side)| format!("next {} {other}\n", side.word()));
        write_private(&self.folder(name)?.join("space.txt"), &text)
    }

    /// Renames a space and points its neighbours at the new name.
    pub fn rename(&self, old: &str, new: &str) -> std::io::Result<String> {
        let new = self.free_name(new, Some(old))?;
        if new == old {
            return Ok(new);
        }
        std::fs::rename(self.folder(old)?, self.folder(&new)?)?;
        for n in self.names() {
            if let Ok(Space { next_to: Some((a, side)), .. }) = self.load(&n) {
                if a == old {
                    self.save_next_to(&n, &Some((new.clone(), side)))?;
                }
            }
        }
        Ok(new)
    }

    /// Deletes a space and what was learned there. The last one can't be removed.
    pub fn remove(&self, name: &str) -> std::io::Result<()> {
        if self.names().len() <= 1 {
            return Err(fail("There has to be at least one space.".into()));
        }
        std::fs::remove_dir_all(self.folder(name)?)?;
        if name == FIRST {
            for f in ["room.txt", "learned.txt"] {
                let _ = std::fs::remove_file(self.root.join(f));
            }
        }
        for n in self.names() {
            if self.load(&n).is_ok_and(|s| s.next_to.is_some_and(|(a, _)| a == name)) {
                self.save_next_to(&n, &None)?;
            }
        }
        Ok(())
    }

    /// The space last looked at (or the first).
    #[must_use]
    pub fn current(&self) -> String {
        let names = self.names();
        read_private(&self.root.join("current-space"))
            .ok()
            .flatten()
            .map(|t| t.trim().to_string())
            .filter(|n| names.contains(n))
            .or_else(|| names.first().cloned())
            .unwrap_or_else(|| FIRST.to_string())
    }

    pub fn set_current(&self, name: &str) -> std::io::Result<()> {
        write_private(&self.root.join("current-space"), name)
    }
}

// ---------------------------------------------------------------- sensors

/// The space whose plan has this sensor.
#[must_use]
pub fn owner_of(rooms: &[&Room], id: u8) -> Option<usize> {
    rooms.iter().position(|r| r.nodes.iter().any(|n| n.id == id))
}

/// The lowest sensor number no space uses.
#[must_use]
pub fn free_sensor_id(rooms: &[&Room]) -> u8 {
    (1..=u8::MAX).find(|id| owner_of(rooms, *id).is_none()).unwrap_or(u8::MAX)
}

/// Puts sensor `id` on space `to`'s plan and takes it off every other one.
pub fn move_sensor(rooms: &mut [&mut Room], to: usize, id: u8) {
    for (i, r) in rooms.iter_mut().enumerate() {
        if i != to {
            r.nodes.retain(|n| n.id != id);
        } else if !r.nodes.iter().any(|n| n.id == id) {
            let (w, d) = (r.width, r.depth);
            let spots = [(0.15, 0.15, 45.0), (w - 0.15, 0.15, 315.0), (0.15, d - 0.15, 135.0), (w - 0.15, d - 0.15, 225.0), (w / 2.0, d / 2.0, 0.0)];
            let (x, z, heading) = spots[r.nodes.len().min(spots.len() - 1)];
            r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading });
        }
    }
}

// ---------------------------------------------------------------- layout

/// Where a space sits in the whole home, in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub z: f32,
    pub w: f32,
    pub d: f32,
}

impl Rect {
    fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w - 0.01 && o.x < self.x + self.w - 0.01 && self.z < o.z + o.d - 0.01 && o.z < self.z + self.d - 0.01
    }
    #[must_use]
    pub fn contains(&self, x: f32, z: f32) -> bool {
        x >= self.x && x <= self.x + self.w && z >= self.z && z <= self.z + self.d
    }
}

/// Clear space between groups that aren't next to each other.
const APART: f32 = 1.5;
const DOOR: f32 = 0.9;

/// Places every space: (name, width, depth, next to). The result starts at 0,0 and nothing
/// overlaps; a space whose side is already taken goes further out in the same direction.
#[must_use]
pub fn layout(spaces: &[(&str, f32, f32, &NextTo)]) -> Vec<Rect> {
    let mut at: Vec<Option<Rect>> = vec![None; spaces.len()];
    let anchor = |i: usize| spaces[i].3.as_ref().and_then(|(n, s)| spaces.iter().position(|x| x.0 == n).filter(|j| *j != i).map(|j| (j, *s)));
    while at.iter().any(Option::is_none) {
        let ready = (0..spaces.len()).filter(|i| at[*i].is_none()).find_map(|i| anchor(i).and_then(|(j, s)| at[j].map(|a| (i, a, s))));
        if let Some((i, a, side)) = ready {
            let (w, d) = (spaces[i].1, spaces[i].2);
            let beside = |o: &Rect| match side {
                Side::Right => (o.x + o.w, a.z),
                Side::Left => (o.x - w, a.z),
                Side::Below => (a.x, o.z + o.d),
                Side::Above => (a.x, o.z - d),
            };
            let (x, z) = beside(&a);
            let mut r = Rect { x, z, w, d };
            while let Some(o) = at.iter().flatten().find(|o| o.overlaps(&r)) {
                (r.x, r.z) = beside(o);
            }
            at[i] = Some(r);
        } else {
            // The next group starts to the right of everything so far.
            let free = |i: &usize| at[*i].is_none();
            let Some(i) = (0..spaces.len()).filter(free).find(|i| anchor(*i).is_none()).or_else(|| (0..spaces.len()).find(free)) else { break };
            let x = at.iter().flatten().map(|r| r.x + r.w + APART).fold(0.0, f32::max);
            at[i] = Some(Rect { x, z: 0.0, w: spaces[i].1, d: spaces[i].2 });
        }
    }
    let mut out: Vec<Rect> = at.into_iter().flatten().collect();
    let minx = out.iter().map(|r| r.x).fold(f32::MAX, f32::min);
    let minz = out.iter().map(|r| r.z).fold(f32::MAX, f32::min);
    for r in &mut out {
        r.x -= minx;
        r.z -= minz;
    }
    out
}

/// True if setting `name` next to `other` would make the two wait on each other.
#[must_use]
pub fn makes_loop(links: &[(&str, &NextTo)], name: &str, other: &str) -> bool {
    let mut cur = other.to_string();
    for _ in 0..=links.len() {
        if cur == name {
            return true;
        }
        match links.iter().find(|l| l.0 == cur).and_then(|l| l.1.as_ref()) {
            Some((n, _)) => cur.clone_from(n),
            None => return false,
        }
    }
    true
}

/// The openings in each space's walls: a doorway in the middle of any shared wall at least a
/// metre long. Between two outdoor areas the whole shared edge is open.
#[must_use]
pub fn doors(rects: &[Rect], outdoor: &[bool]) -> Vec<Vec<Door>> {
    let mut out = vec![Vec::new(); rects.len()];
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate() {
            // `b` on the right of `a` (walls 1 and 0), or below it (walls 3 and 2).
            for (touch, wa, wb, a0, a1, b0, b1) in [
                ((a.x + a.w - b.x).abs() < 0.05, 1u8, 0u8, a.z, a.z + a.d, b.z, b.z + b.d),
                ((a.z + a.d - b.z).abs() < 0.05, 3, 2, a.x, a.x + a.w, b.x, b.x + b.w),
            ] {
                let (lo, hi) = (a0.max(b0), a1.min(b1));
                if i == j || !touch || hi - lo < 1.0 {
                    continue;
                }
                let open = outdoor.get(i) == Some(&true) && outdoor.get(j) == Some(&true);
                let (from, to) = if open { (lo, hi) } else { ((lo + hi - DOOR) / 2.0, (lo + hi + DOOR) / 2.0) };
                out[i].push(Door { wall: wa, from: from - a0, to: to - a0 });
                out[j].push(Door { wall: wb, from: from - b0, to: to - b0 });
            }
        }
    }
    out
}

/// The space containing a point of the whole home.
#[must_use]
pub fn space_at(rects: &[Rect], x: f32, z: f32) -> Option<usize> {
    rects.iter().position(|r| r.contains(x, z))
}

/// Whether someone can stand at a point of the whole home: inside a space, or in a doorway.
#[must_use]
pub fn walkable(rooms: &[&Room], rects: &[Rect], doors: &[Vec<Door>], x: f32, z: f32, radius: f32) -> bool {
    if rooms.iter().zip(rects).any(|(r, at)| r.walkable(x - at.x, z - at.z, radius)) {
        return true;
    }
    let in_doorway = rects.iter().zip(doors).any(|(at, list)| {
        list.iter().any(|door| {
            let (lx, lz) = (x - at.x, z - at.z);
            let (across, along) = match door.wall {
                0 => (lx, lz),
                1 => (lx - at.w, lz),
                2 => (lz, lx),
                _ => (lz - at.d, lx),
            };
            across.abs() <= radius + 0.01 && along >= door.from + radius && along <= door.to - radius
        })
    });
    in_doorway && !rooms.iter().zip(rects).any(|(r, at)| r.items.iter().any(|i| i.blocks(x - at.x, z - at.z, radius)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{Item, Kind, View};

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mf-spaces-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn mode(p: &Path) -> u32 {
        std::fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn only_plain_names_are_accepted() {
        assert_eq!(valid_name("  Living room "), Some("Living room".into()));
        assert_eq!(valid_name("Bob's shed_2"), Some("Bob's shed_2".into()));
        for bad in ["", "   ", ".", "..", "a/b", "../x", ".hidden", "a\nb", "a\0b", &"x".repeat(MAX_NAME + 1)] {
            assert_eq!(valid_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_old_room_becomes_home_once_with_nothing_lost() {
        let d = temp("migrate");
        let room = "room 7 3 2.5\nitem bed 1 1 1.6 2 0.55\nnode 4 0.2 1 0.2 45\n# my note\n";
        let learned = "learned 5000\nstop 1 1 300 sitting 10 0\ncell 3 4 12\n";
        std::fs::write(d.join("room.txt"), room).unwrap();
        std::fs::write(d.join("learned.txt"), learned).unwrap();
        let s = Store::open(&d).unwrap();
        assert_eq!(s.names(), [FIRST]);
        let home = d.join("spaces/Home");
        assert_eq!(std::fs::read_to_string(home.join("room.txt")).unwrap(), room, "byte for byte");
        assert_eq!(std::fs::read_to_string(home.join("learned.txt")).unwrap(), learned);
        assert!(!d.join("room.txt").exists() && !d.join("learned.txt").exists());
        assert_eq!((mode(&d.join("spaces")), mode(&home), mode(&home.join("room.txt"))), (0o700, 0o700, 0o600));
        let sp = s.load(FIRST).unwrap();
        assert_eq!((sp.room.nodes[0].id, sp.learner.stops.len()), (4, 1));
        // A file that turns up later isn't copied over what's there.
        std::fs::write(d.join("room.txt"), "room 2 2 2\n").unwrap();
        let s = Store::open(&d).unwrap();
        assert!((s.load(FIRST).unwrap().room.width - 7.0).abs() < 1e-6);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn add_rename_remove_and_current() {
        let d = temp("edit");
        let s = Store::open(&d).unwrap();
        assert_eq!(s.load(FIRST).unwrap().room, first_room());
        assert_eq!(s.add("Shed").unwrap(), "Shed");
        assert!(s.add("shed").is_err(), "same name, other capitals");
        assert!(s.add("../out").is_err() && s.load("..").is_err() && s.remove("../..").is_err());
        assert!(s.load("Shed").unwrap().room.nodes.is_empty());
        s.save_next_to("Shed", &Some((FIRST.into(), Side::Left))).unwrap();
        s.set_current("Shed").unwrap();
        assert_eq!(s.current(), "Shed");
        assert_eq!(s.rename(FIRST, "House").unwrap(), "House");
        assert_eq!(s.load("Shed").unwrap().next_to, Some(("House".into(), Side::Left)));
        s.remove("House").unwrap();
        assert_eq!(s.names(), ["Shed"]);
        assert_eq!(s.load("Shed").unwrap().next_to, None);
        assert!(s.remove("Shed").is_err(), "the last one stays");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn links_are_refused() {
        use std::os::unix::fs::symlink;
        let d = temp("links");
        let secret = d.join("secret");
        std::fs::write(&secret, "room 9 9 2\n").unwrap();
        symlink(&secret, d.join("room.txt")).unwrap();
        let s = Store::open(&d).unwrap();
        assert!((s.load(FIRST).unwrap().room.width - 6.0).abs() < 1e-6, "the linked file isn't followed");
        let f = d.join("spaces/Home/room.txt");
        std::fs::remove_file(&f).unwrap();
        symlink(&secret, &f).unwrap();
        assert!(s.load(FIRST).is_err());
        assert!(s.save_room(FIRST, &Room::default()).is_err());
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "room 9 9 2\n");
        // A linked space folder isn't listed or used.
        let elsewhere = d.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        symlink(&elsewhere, d.join("spaces/Sneaky")).unwrap();
        assert_eq!(s.names(), [FIRST]);
        assert!(s.save_room("Sneaky", &Room::default()).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_sensor_belongs_to_one_space() {
        let mut a = first_room();
        let mut b = Room::default();
        assert_eq!(owner_of(&[&a, &b], 2), Some(0));
        assert_eq!(owner_of(&[&a, &b], 9), None);
        assert_eq!(free_sensor_id(&[&a, &b]), 4);
        move_sensor(&mut [&mut a, &mut b], 1, 2);
        move_sensor(&mut [&mut a, &mut b], 1, 2);
        assert_eq!(owner_of(&[&a, &b], 2), Some(1));
        assert_eq!((a.nodes.len(), b.nodes.len()), (2, 1));
    }

    fn next(n: &str, s: Side) -> NextTo {
        Some((n.to_string(), s))
    }

    #[test]
    fn spaces_sit_beside_each_other_without_overlapping() {
        let (none, r, l, up) = (None, next("A", Side::Right), next("A", Side::Left), next("A", Side::Above));
        let rects = layout(&[("A", 5.0, 4.0, &none), ("B", 3.0, 4.0, &r), ("C", 2.0, 4.0, &r), ("D", 2.0, 2.0, &l), ("E", 3.0, 3.0, &up), ("F", 2.0, 2.0, &none)]);
        let a = rects[0];
        assert_eq!((rects[1].x, rects[1].z), (a.x + 5.0, a.z));
        assert_eq!(rects[2].x, a.x + 8.0, "right of A is taken by B, so beyond it");
        assert_eq!(rects[3].x + 2.0, a.x);
        assert_eq!(rects[4].z + 3.0, a.z);
        assert!(rects[5].x > rects[2].x + 2.0, "unplaced spaces stand apart");
        for (i, x) in rects.iter().enumerate() {
            assert!(x.x >= 0.0 && x.z >= 0.0);
            assert!(rects.iter().skip(i + 1).all(|y| !x.overlaps(y)));
        }
        // A loop (only possible by editing files) still places everything.
        let (ab, ba) = (next("B", Side::Left), next("A", Side::Left));
        assert_eq!(layout(&[("A", 2.0, 2.0, &ab), ("B", 2.0, 2.0, &ba)]).len(), 2);
        assert!(makes_loop(&[("A", &none), ("B", &ba)], "A", "B"));
        assert!(!makes_loop(&[("A", &none), ("B", &ba), ("C", &none)], "C", "B"));
    }

    #[test]
    fn you_walk_through_the_doorway_but_not_through_the_wall() {
        let a = Room { width: 5.0, depth: 4.0, ..Room::default() };
        let mut b = Room { width: 3.0, depth: 4.0, ..Room::default() };
        let none = None;
        let r = next("A", Side::Right);
        let rects = layout(&[("A", 5.0, 4.0, &none), ("B", 3.0, 4.0, &r)]);
        let d = doors(&rects, &[false, false]);
        assert_eq!((d[0].len(), d[1].len()), (1, 1));
        assert_eq!((d[0][0].wall, d[1][0].wall), (1, 0));
        assert!((d[0][0].from - 1.55).abs() < 1e-5 && (d[0][0].to - 2.45).abs() < 1e-5);
        let walk = |b: &Room, z: f32| {
            let mut v = View::Walk { x: 4.0, z, yaw: std::f32::consts::FRAC_PI_2, pitch: 0.0 };
            for _ in 0..30 {
                v = v.step_with(|x, z| walkable(&[&a, b], &rects, &d, x, z, 0.25), 0.15, 0.0);
            }
            let View::Walk { x, z, .. } = v else { panic!() };
            (space_at(&rects, x, z), x)
        };
        assert_eq!(walk(&b, 2.0).0, Some(1), "through the door");
        let (space, x) = walk(&b, 0.6);
        assert!(space == Some(0) && x < 4.76, "the wall stops you: {x}");
        b.items.push(Item::new(Kind::Box, 0.25, 2.0));
        assert_eq!(walk(&b, 2.0).0, Some(0), "a box in the doorway blocks it");
        // Two outdoor areas are open along the whole edge; a short shared edge gets nothing.
        assert!((doors(&rects, &[true, true])[0][0].to - 4.0).abs() < 1e-5);
        let barely = [rects[0], Rect { x: 5.0, z: 3.5, w: 3.0, d: 4.0 }];
        assert!(doors(&barely, &[false, false])[0].is_empty());
    }
}
