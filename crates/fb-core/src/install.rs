//! Putting software on a board: the "going on this board" list, and the steps that do it.
//!
//! The person chooses what goes on the board (from the catalogue, a file, or pasted code). That
//! only adds it to the list. Nothing is written until they press Write. Then every step the
//! computer can do runs by itself (downloading, checking, building, copying, flashing, setting up
//! tools), and the run stops only for things that need hands (plugging in, holding a button) or
//! that change this computer (installing a missing tool), with a plain question first.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::catalog::{self, Fun, How, ImageKind};
use crate::connect::{Board, Highlight};

/// What kind of code was pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// An Arduino sketch (C++ with setup() and loop()).
    Arduino,
    /// CircuitPython (code.py on the board's drive).
    CircuitPython,
    /// MicroPython (main.py, sent with mpremote).
    MicroPython,
}

impl Lang {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Lang::Arduino => "Arduino (C++)",
            Lang::CircuitPython => "CircuitPython",
            Lang::MicroPython => "MicroPython",
        }
    }
}

/// Works out what pasted code is. None: can't tell (the person is asked).
#[must_use]
pub fn detect_lang(code: &str) -> Option<Lang> {
    let has = |w: &str| code.contains(w);
    if has("void setup") && has("void loop") {
        Some(Lang::Arduino)
    } else if has("import board") || has("import digitalio") || has("from board import") || has("import neopixel") && has("board.") {
        Some(Lang::CircuitPython)
    } else if has("from machine import") || has("import machine") || has("import utime") || has("from micropython import") {
        Some(Lang::MicroPython)
    } else {
        None
    }
}

/// Which boards can take pasted code in this language.
pub fn lang_fits(lang: Lang, board: Board) -> Result<(), &'static str> {
    match (lang, board) {
        (_, Board::FlipperZero) => Err("The Flipper doesn't run pasted code. Add Flipper files (songs, remotes, apps) instead."),
        (Lang::Arduino, _) => Ok(()),
        (_, Board::Uno) => Err("An Uno can't run Python: it has too little memory. Paste an Arduino sketch instead."),
        (Lang::CircuitPython, Board::Esp32 | Board::Esp32C3 | Board::Esp32C6 | Board::Esp32C5) => {
            Err("On this board CircuitPython has no USB drive to copy code.py to. Use MicroPython code, or a Pico or ESP32-S3.")
        }
        _ => Ok(()),
    }
}

/// Where a Flipper file goes on its SD card, by extension.
#[must_use]
pub fn flipper_dir(file_name: &str) -> Option<&'static str> {
    let ext = file_name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "fmf" => "/ext/music_player",
        "ir" => "/ext/infrared",
        "sub" => "/ext/subghz",
        "nfc" => "/ext/nfc",
        "rfid" => "/ext/lfrfid",
        "ibtn" => "/ext/ibutton",
        "fap" => "/ext/apps/Misc",
        "txt" => "/ext/badusb",
        _ => return None,
    })
}

/// One thing chosen to go on the board.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A catalogue entry, with the variant chosen when there are several ("Pico W").
    Catalog { id: &'static str, variant: Option<&'static str> },
    /// A file the person added.
    File(PathBuf),
    /// Code pasted into the box.
    Pasted { code: String, lang: Lang },
    /// A project found online, with how it will be installed.
    Online(Box<crate::online::Found>),
}

impl Item {
    #[must_use]
    pub fn title(&self) -> String {
        match self {
            Item::Catalog { id, variant } => {
                let t = catalog::find(id).map_or(*id, |f| f.title);
                variant.map_or_else(|| t.to_string(), |v| format!("{t} ({v})"))
            }
            Item::File(p) => p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
            Item::Pasted { lang, code } => format!("Pasted {} code ({} lines)", lang.name(), code.lines().count()),
            Item::Online(f) => format!("{} (from {})", f.repo().name, f.repo().site.name()),
        }
    }

    /// True if this replaces the board's program (a board runs one at a time); false for extra
    /// files that sit beside it (Flipper files, Python files on a Python board).
    #[must_use]
    pub fn is_program(&self) -> bool {
        match self {
            Item::Catalog { id, .. } => catalog::find(id).is_none_or(Fun::replaces_program),
            Item::File(p) => {
                let n = p.to_string_lossy().to_lowercase();
                !(n.ends_with(".py") || flipper_dir(&n).is_some())
            }
            Item::Pasted { lang, .. } => *lang == Lang::Arduino,
            Item::Online(f) => !matches!(&**f, crate::online::Found::Release { asset, .. } if asset.name.to_lowercase().ends_with(".fap")),
        }
    }

    /// Checks the item can go on `board`. Err is a sentence for the person.
    pub fn fits(&self, board: Board) -> Result<(), String> {
        match self {
            Item::Catalog { id, .. } => {
                let f = catalog::find(id).ok_or("That project is no longer in the catalogue.")?;
                if f.boards.contains(&board) {
                    Ok(())
                } else {
                    Err(format!("{} runs on {}, not on {}.", f.title, catalog::board_names(f), board.name()))
                }
            }
            Item::Pasted { lang, .. } => lang_fits(*lang, board).map_err(String::from),
            Item::File(p) => file_fits(p, board),
            Item::Online(f) => match &**f {
                crate::online::Found::No { why, .. } => Err(format!("This one can't be installed automatically: {why}")),
                _ => Ok(()),
            },
        }
    }
}

/// Which files can go on which board, by extension.
pub fn file_fits(p: &Path, board: Board) -> Result<(), String> {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
    let ok = match board {
        Board::Pico | Board::Pico2 => matches!(ext.as_str(), "uf2" | "ino" | "py"),
        Board::Uno => matches!(ext.as_str(), "hex" | "ino"),
        Board::FlipperZero => flipper_dir(&name).is_some() || name.ends_with(".tgz"),
        _ => matches!(ext.as_str(), "bin" | "ino" | "py"),
    };
    if ok {
        Ok(())
    } else {
        let want = match board {
            Board::Pico | Board::Pico2 => ".uf2, .ino or .py",
            Board::Uno => ".hex or .ino",
            Board::FlipperZero => ".fmf, .ir, .sub, .nfc, .rfid, .ibtn, .fap, .txt (BadUSB) or .tgz (firmware update)",
            _ => ".bin (a complete image), .ino or .py",
        };
        Err(format!("A {} takes {want} files.", board.name()))
    }
}

/// The list of what's going on one board. Building the list writes nothing.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    pub program: Option<Item>,
    pub extras: Vec<Item>,
}

impl Queue {
    /// Adds an item. Returns the program it replaced, if any, so the page can say so.
    pub fn add(&mut self, board: Board, item: Item) -> Result<Option<Item>, String> {
        item.fits(board)?;
        if item.is_program() {
            Ok(self.program.replace(item))
        } else {
            if !self.extras.contains(&item) {
                self.extras.push(item);
            }
            Ok(None)
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index == 0 && self.program.is_some() {
            self.program = None;
        } else {
            let i = index - usize::from(self.program.is_some());
            if i < self.extras.len() {
                self.extras.remove(i);
            }
        }
    }

    #[must_use]
    pub fn items(&self) -> Vec<&Item> {
        self.program.iter().chain(self.extras.iter()).collect()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.program.is_none() && self.extras.is_empty()
    }
}

/// When a hands-on step counts as done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// The plug-in guide says the board is ready (ESP, Uno, Flipper).
    BoardReady,
    /// The Pico's BOOTSEL drive (RPI-RP2 or RP2350) has appeared.
    PicoDrive,
    /// The CIRCUITPY drive has appeared.
    CircuitPyDrive,
    /// Only the Done button.
    Clicked,
}

/// One step of a write.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Something only the person can do. Skipped if `until` is already true.
    Hands { text: String, highlight: Highlight, until: Until },
    /// Outside programs that must be installed first (asks once, then installs them).
    NeedTools(Vec<&'static str>),
    /// A program to run (never through a shell). `{port}` in an argument becomes the board's port.
    Run { what: String, program: String, args: Vec<String>, cwd: Option<PathBuf> },
    /// Download to `to`, checking size and SHA-256 when known. Kept in the cache.
    Download { what: String, url: String, sha256: Option<String>, size: Option<u64>, to: PathBuf },
    /// Write files shipped in the app (or pasted) into a work folder.
    WriteFiles { dir: PathBuf, files: Vec<(String, String)> },
    /// The fetched source must be exactly this commit.
    CheckCommit { dir: PathBuf, commit: String },
    /// Pick the build matching the board's flash size: (flash MB, PlatformIO env).
    PickBuild { choices: Vec<(Option<u32>, String)>, dir: PathBuf },
    /// Copy a .uf2 onto the Pico's BOOTSEL drive (it restarts by itself).
    CopyUf2 { file: PathBuf },
    /// Copy a file onto the CIRCUITPY drive.
    CopyToCircuitPy { file: PathBuf, name: String },
    /// Copy files onto a Flipper's SD card over its USB serial port.
    FlipperFiles { files: Vec<(String, Vec<u8>)> },
    /// Check a .bin is a complete ESP32 image before writing it from address 0.
    CheckEspImage { file: PathBuf, board: Board },
    /// Ask once before using something Mix Flasher hasn't checked (a project found online).
    Trust { text: String },
    /// Build a found PlatformIO project inside a container and write it.
    ContainerBuild { dir: PathBuf, env: String },
    /// Build and write a found Arduino sketch folder.
    OnlineSketch { dir: PathBuf, board: Board },
    /// Take one file out of a downloaded .zip, checking its size and SHA-256.
    Unzip { zip: PathBuf, member: String, sha256: String, size: u64, to: PathBuf },
    /// Check a Flipper update package, copy it to the SD card and tell the Flipper to install it.
    FlipperUpdate { package: PathBuf },
    /// Copy one downloaded file to a path on the Flipper's SD card.
    FlipperFileFrom { file: PathBuf, dest: String },
}

/// Where things are kept.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// Downloads, kept by hash so a second write doesn't download again.
    pub cache: PathBuf,
    /// Work folders for builds.
    pub work: PathBuf,
    /// ESP32 backups made before writing.
    pub backups: PathBuf,
}

/// The app's folder name under ~/.cache and ~/.local/share.
pub const APP_DIR: &str = "mix-flasher";
/// The folder name before the app was renamed: moved to the new name once.
pub const OLD_APP_DIR: &str = "flash-buddy";

impl Dirs {
    /// ~/.cache/<app> (downloads and work) and ~/.local/share/<app> (backups, room, learned data).
    #[must_use]
    pub fn roots() -> (PathBuf, PathBuf) {
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
        let cache = std::env::var_os("XDG_CACHE_HOME").map_or_else(|| home.join(".cache"), PathBuf::from).join(APP_DIR);
        let data = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from).join(APP_DIR);
        (cache, data)
    }

    #[must_use]
    pub fn standard() -> Dirs {
        let (cache, data) = Dirs::roots();
        Dirs { cache: cache.join("downloads"), work: cache.join("work"), backups: data.join("backups") }
    }

    /// The data folder (room plan, learned data, programmer checks).
    #[must_use]
    pub fn data() -> PathBuf {
        Dirs::roots().1
    }

    /// Makes both app folders private (only you can open them), so everything inside stays
    /// yours: BIOS backups, what the live view learned about your home, downloads, builds.
    /// Called when the app starts; fixes folders an older version left open.
    pub fn make_private() -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let (cache, data) = Dirs::roots();
        for d in [cache, data] {
            // Folders from before the rename keep their backups and learned data.
            let old = d.with_file_name(OLD_APP_DIR);
            if !d.exists() && std::fs::symlink_metadata(&old).is_ok_and(|m| m.is_dir()) {
                let _ = std::fs::rename(&old, &d);
            }
            std::fs::create_dir_all(&d)?;
            let meta = std::fs::symlink_metadata(&d)?;
            if !meta.is_dir() {
                return Err(std::io::Error::other(format!("{} isn't a folder", d.display())));
            }
            std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
}

const ESP32_INDEX: &str = "https://espressif.github.io/arduino-esp32/package_esp32_index.json";
const PICO_INDEX: &str = "https://github.com/earlephilhower/arduino-pico/releases/download/global/package_rp2040_index.json";

fn run(what: &str, program: &str, args: &[&str], cwd: Option<&Path>) -> Op {
    Op::Run { what: what.into(), program: program.into(), args: args.iter().map(|s| (*s).to_string()).collect(), cwd: cwd.map(Path::to_path_buf) }
}

fn is_esp(b: Board) -> bool {
    b.esptool_chip().is_some()
}

fn is_pico(b: Board) -> bool {
    matches!(b, Board::Pico | Board::Pico2)
}

fn plug_in(board: Board) -> Op {
    Op::Hands { text: format!("Plug the {} into this computer.", board.name()), highlight: Highlight::Port, until: Until::BoardReady }
}

pub(crate) fn bootsel(board: Board) -> Op {
    let drive = if board == Board::Pico2 { "RP2350" } else { "RPI-RP2" };
    Op::Hands {
        text: format!("Unplug the Pico. Hold its white BOOTSEL button, plug it back in, then let go. (Mix Flasher carries on when the {drive} drive appears.)"),
        highlight: Highlight::Bootsel,
        until: Until::PicoDrive,
    }
}

/// The backup every ESP32 gets before anything is written to it.
fn esp_backup(board: Board, dirs: &Dirs, stamp: &str) -> Vec<Op> {
    let chip = board.esptool_arg().unwrap_or_else(|| "auto".into());
    let out = dirs.backups.join(format!("{}-{stamp}.bin", board.name().split_whitespace().next().unwrap_or("esp32").to_lowercase()));
    vec![
        Op::NeedTools(vec!["esptool"]),
        Op::Run {
            what: "Saving a backup of what's on the board now (about a minute)".into(),
            program: "esptool".into(),
            args: vec!["--chip".into(), chip, "--port".into(), "{port}".into(), "read_flash".into(), "0".into(), "ALL".into(), out.display().to_string()],
            cwd: None,
        },
    ]
}

fn arduino_core(board: Board) -> Vec<Op> {
    let mut ops = vec![Op::NeedTools(vec!["arduino-cli"])];
    let (core, url) = match board {
        Board::Uno => ("arduino:avr", None),
        Board::Pico | Board::Pico2 => ("rp2040:rp2040", Some(PICO_INDEX)),
        _ => ("esp32:esp32", Some(ESP32_INDEX)),
    };
    let mut args = vec!["core", "install", core];
    let mut idx = vec!["core", "update-index"];
    if let Some(u) = url {
        args.extend(["--additional-urls", u]);
        idx.extend(["--additional-urls", u]);
    }
    ops.push(run("Updating the list of board support", "arduino-cli", &idx, None));
    ops.push(run(&format!("Setting up {} support (first time only, can take a few minutes)", board.name()), "arduino-cli", &args, None));
    ops
}

/// The steps for a sketch (from the catalogue, a file or pasted) in `dir/<name>/<name>.ino`.
fn sketch_ops(board: Board, name: &str, files: Vec<(String, String)>, libs: &[catalog::Lib], wifi: bool, dirs: &Dirs) -> Result<Vec<Op>, String> {
    let fqbn = catalog::sketch_fqbn(board, wifi, files.iter().map(|(p, b)| (p.as_str(), b.as_str()))).ok_or("This board doesn't take Arduino sketches.")?;
    let dir = dirs.work.join(name);
    let mut ops = arduino_core(board);
    for l in libs {
        ops.push(run(&format!("Getting the {} library", l.name), "arduino-cli", &["lib", "install", &format!("{}@{}", l.name, l.version)], None));
    }
    ops.push(Op::WriteFiles { dir: dir.clone(), files });
    let sketch = dir.join(name);
    let out = dir.join("build");
    ops.push(Op::Run {
        what: "Building it".into(),
        program: "arduino-cli".into(),
        args: vec!["compile".into(), "--fqbn".into(), fqbn.clone(), "--output-dir".into(), out.display().to_string(), sketch.display().to_string()],
        cwd: None,
    });
    if is_pico(board) {
        ops.push(bootsel(board));
        ops.push(Op::CopyUf2 { file: out.join(format!("{name}.ino.uf2")) });
    } else {
        ops.push(Op::Run {
            what: "Writing it to the board".into(),
            program: "arduino-cli".into(),
            args: vec!["upload".into(), "--fqbn".into(), fqbn, "-p".into(), "{port}".into(), "--input-dir".into(), out.display().to_string(), sketch.display().to_string()],
            cwd: None,
        });
    }
    Ok(ops)
}

/// The steps for a sketch folder already on disk (a found project): set up, build, write.
pub fn sketch_dir_ops(board: Board, sketch: &Path, dirs: &Dirs) -> Result<Vec<Op>, String> {
    let fqbn = catalog::fqbn(board, false).ok_or("This board doesn't take Arduino sketches.")?;
    let name = sketch.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = dirs.work.join("online-build").join(safe_name(&name));
    let mut ops = arduino_core(board);
    for lib in needed_libraries(sketch) {
        ops.push(Op::Run { what: format!("Getting the {lib} library"), program: "arduino-cli".into(), args: vec!["lib".into(), "install".into(), lib.into()], cwd: None });
    }
    ops.push(Op::Run {
        what: "Building it".into(),
        program: "arduino-cli".into(),
        args: vec!["compile".into(), "--fqbn".into(), fqbn.into(), "--output-dir".into(), out.display().to_string(), sketch.display().to_string()],
        cwd: None,
    });
    if is_pico(board) {
        ops.push(bootsel(board));
        ops.push(Op::CopyUf2 { file: out.join(format!("{name}.ino.uf2")) });
    } else {
        ops.push(Op::Run {
            what: "Writing it to the board".into(),
            program: "arduino-cli".into(),
            args: vec!["upload".into(), "--fqbn".into(), fqbn.into(), "-p".into(), "{port}".into(), "--input-dir".into(), out.display().to_string(), sketch.display().to_string()],
            cwd: None,
        });
    }
    Ok(ops)
}

/// Common libraries, by the header a sketch includes. Headers that come with the board (Wire,
/// SPI, WiFi, EEPROM…) aren't listed, so they're never downloaded.
const LIBRARY_FOR_HEADER: &[(&str, &[&str])] = &[
    ("FastLED.h", &["FastLED"]),
    ("Adafruit_NeoPixel.h", &["Adafruit NeoPixel"]),
    ("LiquidCrystal.h", &["LiquidCrystal"]),
    ("LiquidCrystal_I2C.h", &["LiquidCrystal I2C"]),
    ("Servo.h", &["Servo"]),
    ("Stepper.h", &["Stepper"]),
    ("DHT.h", &["DHT sensor library", "Adafruit Unified Sensor"]),
    ("SimpleDHT.h", &["SimpleDHT"]),
    ("Adafruit_GFX.h", &["Adafruit GFX Library"]),
    ("Adafruit_SSD1306.h", &["Adafruit SSD1306"]),
    ("Adafruit_BME280.h", &["Adafruit BME280 Library", "Adafruit Unified Sensor"]),
    ("U8g2lib.h", &["U8g2"]),
    ("IRremote.h", &["IRremote"]),
    ("IRremote.hpp", &["IRremote"]),
    ("MFRC522.h", &["MFRC522"]),
    ("LedControl.h", &["LedControl"]),
    ("ArduinoJson.h", &["ArduinoJson"]),
    ("PubSubClient.h", &["PubSubClient"]),
    ("OneWire.h", &["OneWire"]),
    ("DallasTemperature.h", &["DallasTemperature", "OneWire"]),
    ("TM1637Display.h", &["TM1637"]),
    ("Keypad.h", &["Keypad"]),
    ("RTClib.h", &["RTClib"]),
    ("NewPing.h", &["NewPing"]),
    ("TFT_eSPI.h", &["TFT_eSPI"]),
];

/// The libraries known to provide `header`.
pub(crate) fn libraries_for(header: &str) -> Option<&'static [&'static str]> {
    LIBRARY_FOR_HEADER.iter().find(|(h, _)| *h == header).map(|(_, l)| *l)
}

/// The libraries a sketch folder includes that Mix Flasher knows how to get.
#[must_use]
pub fn needed_libraries(sketch: &Path) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let Ok(rd) = fs::read_dir(sketch) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| matches!(x.to_str(), Some("ino" | "h" | "hpp" | "c" | "cpp"))) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&p) else { continue };
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix("#include") else { continue };
            let header = rest.trim().trim_matches(|c| c == '<' || c == '>' || c == '"');
            // A header the sketch carries itself isn't a library.
            if sketch.join(header).is_file() {
                continue;
            }
            if let Some(libs) = libraries_for(header) {
                for l in libs {
                    if !out.contains(l) {
                        out.push(l);
                    }
                }
            }
        }
    }
    out
}

/// Every step to write `queue` to `board`. `stamp` names the backup (e.g. a date and time).
pub fn plan(board: Board, queue: &Queue, dirs: &Dirs, stamp: &str) -> Result<Vec<Op>, String> {
    if queue.is_empty() {
        return Err("Nothing has been added for this board yet.".into());
    }
    let mut ops = Vec::new();
    if board == Board::FlipperZero {
        ops.push(Op::Hands { text: "Turn the Flipper on and plug it in. Close qFlipper if it's open (it holds the port).".into(), highlight: Highlight::Port, until: Until::BoardReady });
        let mut files = Vec::new();
        let mut online = Vec::new();
        let update = queue.program.as_ref().filter(|p| is_flipper_update(p));
        for item in queue.items().into_iter().filter(|i| Some(*i) != update) {
            if let Item::Online(f) = item {
                // Its own steps, minus a second "plug it in".
                online.extend(crate::online::plan(board, f, dirs)?.into_iter().filter(|o| !matches!(o, Op::Hands { .. })));
            } else {
                files.extend(flipper_files(item)?);
            }
        }
        if !files.is_empty() {
            ops.push(Op::FlipperFiles { files });
        }
        ops.extend(online);
        // Last, because the Flipper restarts to install it.
        if let Some(u) = update {
            ops.extend(flipper_update_ops(u, dirs)?);
        }
        return Ok(ops);
    }
    if !is_pico(board) {
        ops.push(plug_in(board));
    }
    if let Some(p) = &queue.program {
        if is_esp(board) {
            ops.extend(esp_backup(board, dirs, stamp));
        }
        ops.extend(program_ops(board, p, dirs)?);
    }
    let py: Vec<&Item> = queue.extras.iter().collect();
    if !py.is_empty() {
        ops.extend(python_ops(board, &py, queue.program.as_ref(), dirs)?);
    }
    Ok(ops)
}

fn is_flipper_update(item: &Item) -> bool {
    match item {
        Item::Catalog { id, .. } => catalog::find(id).is_some_and(|f| matches!(f.how, How::FlipperUpdate { .. })),
        Item::File(p) => p.to_string_lossy().to_lowercase().ends_with(".tgz"),
        _ => false,
    }
}

fn flipper_update_ops(item: &Item, dirs: &Dirs) -> Result<Vec<Op>, String> {
    let mut ops = Vec::new();
    let package = match item {
        Item::Catalog { id, .. } => {
            let f = catalog::find(id).ok_or("That project is no longer in the catalogue.")?;
            let How::FlipperUpdate { url, sha256, size } = f.how else {
                return Err(format!("{} isn't a firmware update.", f.title));
            };
            let to = cached(dirs, sha256, url);
            ops.push(Op::Download { what: format!("Downloading {}", f.title), url: url.into(), sha256: Some(sha256.into()), size: Some(size), to: to.clone() });
            to
        }
        Item::File(p) => p.clone(),
        _ => return Err("That isn't a firmware update.".into()),
    };
    ops.push(Op::Hands {
        text: "Before the firmware update: charge the Flipper (at least half full) and check its SD card is in. Once you press Done, don't unplug it or press its buttons until it's back to its normal screen.".into(),
        highlight: Highlight::Port,
        until: Until::Clicked,
    });
    ops.push(Op::FlipperUpdate { package });
    ops.push(Op::Hands {
        text: "The Flipper is now installing the update by itself; its screen shows the progress. Leave it plugged in until it's back to its normal screen (a few minutes), then press Done.".into(),
        highlight: Highlight::None,
        until: Until::Clicked,
    });
    Ok(ops)
}

/// Where a download with this SHA-256 is kept.
fn cached(dirs: &Dirs, sha256: &str, name_from: &str) -> PathBuf {
    let file = name_from.rsplit('/').next().unwrap_or("firmware");
    dirs.cache.join(format!("{}-{file}", &sha256[..12]))
}

fn program_ops(board: Board, item: &Item, dirs: &Dirs) -> Result<Vec<Op>, String> {
    match item {
        Item::Catalog { id, variant } => {
            let f = catalog::find(id).ok_or("That project is no longer in the catalogue.")?;
            catalog_ops(board, f, *variant, dirs)
        }
        Item::Pasted { code, lang: Lang::Arduino } => sketch_ops(board, "pasted_sketch", vec![("pasted_sketch/pasted_sketch.ino".into(), code.clone())], &[], false, dirs),
        Item::Pasted { .. } => Err("Python code goes beside a Python program, not in place of one.".into()),
        Item::File(p) => file_ops(board, p, dirs),
        Item::Online(f) => crate::online::plan(board, f, dirs),
    }
}

fn catalog_ops(board: Board, f: &Fun, variant: Option<&str>, dirs: &Dirs) -> Result<Vec<Op>, String> {
    match f.how {
        How::Sketch { name, files, libs, wifi } => {
            let files = files.iter().map(|s| (s.path.to_string(), s.body.to_string())).collect();
            sketch_ops(board, name, files, libs, wifi, dirs)
        }
        How::Images(imgs) => {
            let mut fit: Vec<_> = imgs.iter().filter(|i| i.board == board).collect();
            if fit.len() > 1 {
                let v = variant.ok_or("Choose which one you have first.")?;
                fit.retain(|i| i.variant == v);
            }
            let img = fit.first().ok_or("There's no download of this for that board.")?;
            let mut to = cached(dirs, img.sha256, img.url);
            let mut ops = vec![Op::Download { what: format!("Downloading {}", f.title), url: img.url.into(), sha256: Some(img.sha256.into()), size: Some(img.size), to: to.clone() }];
            if let Some(m) = img.inside {
                let out = cached(dirs, m.sha256, m.name);
                ops.push(Op::Unzip { zip: to, member: m.name.into(), sha256: m.sha256.into(), size: m.size, to: out.clone() });
                to = out;
            }
            match img.kind {
                ImageKind::Uf2 => {
                    ops.push(bootsel(board));
                    ops.push(Op::CopyUf2 { file: to });
                }
                ImageKind::EspFull => {
                    ops.push(Op::CheckEspImage { file: to.clone(), board });
                    ops.push(esp_write(board, &to));
                }
            }
            Ok(ops)
        }
        How::Source { repo, tag, commit, envs } => {
            let dir = dirs.work.join(format!("{}-{tag}", f.id));
            let choices: Vec<(Option<u32>, String)> = envs.iter().filter(|e| e.board == board).map(|e| (e.flash_mb, e.env.to_string())).collect();
            if choices.is_empty() {
                return Err(format!("{} has no build for {}.", f.title, board.name()));
            }
            Ok(vec![
                Op::NeedTools(vec!["git", "PlatformIO"]),
                run(&format!("Fetching {} {tag}", f.title), "git", &["clone", "--depth", "1", "--branch", tag, repo, &dir.display().to_string()], None),
                Op::CheckCommit { dir: dir.clone(), commit: commit.into() },
                Op::PickBuild { choices, dir },
            ])
        }
        How::FlipperUpdate { .. } | How::FlipperFiles { .. } => Err("That's for a Flipper.".into()),
        How::LiveView => Err("Set this one up with \u{201c}Set up a sensor board\u{2026}\u{201d}.".into()),
        How::Info => Err("That one is just information: there's nothing to write.".into()),
    }
}

fn esp_write(board: Board, file: &Path) -> Op {
    Op::Run {
        what: "Writing it to the board".into(),
        program: "esptool".into(),
        args: vec![
            "--chip".into(),
            board.esptool_arg().unwrap_or_else(|| "auto".into()),
            "--port".into(),
            "{port}".into(),
            "write_flash".into(),
            "0x0".into(),
            file.display().to_string(),
        ],
        cwd: None,
    }
}

fn file_ops(board: Board, p: &Path, dirs: &Dirs) -> Result<Vec<Op>, String> {
    file_fits(p, board)?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "uf2" => Ok(vec![bootsel(board), Op::CopyUf2 { file: p.to_path_buf() }]),
        "bin" => Ok(vec![Op::NeedTools(vec!["esptool"]), Op::CheckEspImage { file: p.to_path_buf(), board }, esp_write(board, p)]),
        "hex" => Ok(vec![
            Op::NeedTools(vec!["avrdude"]),
            Op::Run {
                what: "Writing it to the board".into(),
                program: "avrdude".into(),
                args: vec!["-c".into(), "arduino".into(), "-p".into(), "m328p".into(), "-P".into(), "{port}".into(), "-b".into(), "115200".into(), "-U".into(), format!("flash:w:{}:i", p.display())],
                cwd: None,
            },
        ]),
        "ino" => {
            let body = fs::read_to_string(p).map_err(|e| format!("Couldn't read {name}: {e}"))?;
            let stem: String = name.trim_end_matches(".ino").chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
            sketch_ops(board, &stem, vec![(format!("{stem}/{stem}.ino"), body)], &[], false, dirs)
        }
        _ => Err(format!("{name} can't be the board's program.")),
    }
}

/// Python files: onto CIRCUITPY (CircuitPython) or with mpremote (MicroPython).
fn python_ops(board: Board, extras: &[&Item], program: Option<&Item>, dirs: &Dirs) -> Result<Vec<Op>, String> {
    let mut ops = Vec::new();
    let cp_program = matches!(program, Some(Item::Catalog { id: "circuitpython", .. }));
    for (n, item) in extras.iter().enumerate() {
        let (body, lang, name) = match item {
            Item::Pasted { code, lang } => (code.clone(), *lang, None),
            Item::File(p) => {
                let body = fs::read_to_string(p).map_err(|e| format!("Couldn't read {}: {e}", p.display()))?;
                let lang = detect_lang(&body).unwrap_or(if cp_program { Lang::CircuitPython } else { Lang::MicroPython });
                (body, lang, p.file_name().map(|s| s.to_string_lossy().into_owned()))
            }
            Item::Catalog { .. } | Item::Online(_) => continue,
        };
        lang_fits(lang, board)?;
        let dir = dirs.work.join("python");
        let file = name.unwrap_or_else(|| if lang == Lang::CircuitPython { "code.py".into() } else { "main.py".into() });
        let local = format!("{n}-{file}");
        ops.push(Op::WriteFiles { dir: dir.clone(), files: vec![(local.clone(), body)] });
        if lang == Lang::CircuitPython {
            ops.push(Op::Hands {
                text: "Plug the board in while it runs CircuitPython (it shows a CIRCUITPY drive). If it doesn't, add CircuitPython from the catalogue first.".into(),
                highlight: Highlight::Port,
                until: Until::CircuitPyDrive,
            });
            ops.push(Op::CopyToCircuitPy { file: dir.join(&local), name: file });
        } else {
            ops.push(Op::NeedTools(vec!["mpremote"]));
            ops.push(Op::Run {
                what: format!("Copying {file} to the board (it needs MicroPython on it)"),
                program: "mpremote".into(),
                args: vec!["connect".into(), "{port}".into(), "cp".into(), dir.join(&local).display().to_string(), format!(":{file}"), "+".into(), "reset".into()],
                cwd: None,
            });
        }
    }
    Ok(ops)
}

fn flipper_files(item: &Item) -> Result<Vec<(String, Vec<u8>)>, String> {
    match item {
        Item::Catalog { id, .. } => {
            let f = catalog::find(id).ok_or("That project is no longer in the catalogue.")?;
            match f.how {
                How::FlipperFiles { dir, files } => Ok(files.iter().map(|s| (format!("{dir}/{}", s.path), s.body.as_bytes().to_vec())).collect()),
                _ => Err(format!("{} isn't for the Flipper.", f.title)),
            }
        }
        Item::File(p) => {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = flipper_dir(&name).ok_or_else(|| format!("The Flipper doesn't know what to do with {name}."))?;
            let body = fs::read(p).map_err(|e| format!("Couldn't read {name}: {e}"))?;
            Ok(vec![(format!("{dir}/{}", safe_name(&name)), body)])
        }
        Item::Pasted { .. } => Err("The Flipper doesn't run pasted code.".into()),
        Item::Online(_) => Ok(Vec::new()),
    }
}

/// A file name that can't climb out of its folder or confuse the Flipper's command line.
#[must_use]
pub fn safe_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    let n = n.trim_start_matches('.').to_string();
    if n.is_empty() {
        "file".into()
    } else {
        n
    }
}

/// Reads a flash size in MB from esptool's output ("Detected flash size: 8MB").
#[must_use]
pub fn parse_flash_size(out: &str) -> Option<u32> {
    let line = out.lines().find(|l| l.contains("flash size"))?;
    let tail = line.rsplit(':').next()?.trim();
    tail.trim_end_matches("MB").trim().parse().ok()
}

/// Picks the build for a flash size: the exact match, else the only one, else the largest that fits.
#[must_use]
pub fn pick_build(choices: &[(Option<u32>, String)], flash_mb: Option<u32>) -> Option<String> {
    if choices.len() == 1 {
        return Some(choices[0].1.clone());
    }
    let mb = flash_mb?;
    choices
        .iter()
        .filter(|(need, _)| need.is_none_or(|n| n <= mb))
        .max_by_key(|(need, _)| need.unwrap_or(0))
        .map(|(_, env)| env.clone())
}

/// Checks a .bin is a complete ESP32 image (bootloader and partition table where they belong),
/// so writing it from address 0 can't leave the board without a bootloader.
pub fn check_esp_image(bytes: &[u8], board: Board) -> Result<(), String> {
    let boot_at = if board == Board::Esp32 { 0x1000 } else { 0 };
    let ok_boot = bytes.get(boot_at) == Some(&0xE9);
    let ok_parts = bytes.get(0x8000..0x8002) == Some(&[0xAA, 0x50][..]);
    if ok_boot && ok_parts {
        Ok(())
    } else {
        Err("This .bin is only part of a firmware (no bootloader or partition table at the start). Writing it alone would stop the board starting. Use the project's \"factory\" or \"merged\" .bin instead.".into())
    }
}

/// SHA-256 of a file, as lowercase hex.
pub fn sha256_file(p: &Path) -> io::Result<String> {
    let mut f = fs::File::open(p)?;
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h)?;
    let mut s = String::with_capacity(64);
    for b in h.finalize() {
        let _ = write!(s, "{b:02x}");
    }
    Ok(s)
}

/// Swaps `{port}` for the board's port in a step's arguments.
#[must_use]
pub fn with_port(args: &[String], port: &str) -> Vec<String> {
    args.iter().map(|a| a.replace("{port}", port)).collect()
}

/// A plain sentence for a step, for the progress list.
#[must_use]
pub fn describe(op: &Op) -> String {
    match op {
        Op::Hands { text, .. } => text.clone(),
        Op::NeedTools(t) => format!("Make sure {} installed", t.join(", ") + if t.len() == 1 { " is" } else { " are" }),
        Op::Run { what, .. } | Op::Download { what, .. } => what.clone(),
        Op::WriteFiles { .. } => "Preparing the files".into(),
        Op::CheckCommit { .. } => "Checking it's exactly the version Mix Flasher checked".into(),
        Op::PickBuild { .. } => "Building it for your board and writing it (first time can take 10 minutes)".into(),
        Op::CopyUf2 { .. } => "Copying it to the Pico".into(),
        Op::CopyToCircuitPy { name, .. } => format!("Copying {name} to the CIRCUITPY drive"),
        Op::FlipperFiles { files } => format!("Copying {} file(s) to the Flipper's SD card", files.len()),
        Op::CheckEspImage { .. } => "Checking it's a complete firmware".into(),
        Op::Trust { .. } => "Checking you want this project".into(),
        Op::ContainerBuild { .. } => "Building it in a sealed container and writing it (first time can take 10 minutes)".into(),
        Op::OnlineSketch { .. } => "Building the sketch and writing it".into(),
        Op::Unzip { .. } => "Unpacking the firmware and checking it".into(),
        Op::FlipperUpdate { .. } => "Copying the update to the Flipper and starting it (several minutes)".into(),
        Op::FlipperFileFrom { dest, .. } => format!("Copying it to {dest} on the Flipper"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sketch_gets_the_libraries_it_includes() {
        let d = std::env::temp_dir().join(format!("fb-libs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("s.ino"), "#include <FastLED.h>\n#include <Wire.h>\n #include \"DHT.h\"\n#include \"pins.h\"\n").unwrap();
        std::fs::write(d.join("pins.h"), "").unwrap();
        assert_eq!(super::needed_libraries(&d), vec!["FastLED", "DHT sensor library", "Adafruit Unified Sensor"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    use super::*;

    fn dirs() -> Dirs {
        Dirs { cache: "/c".into(), work: "/w".into(), backups: "/b".into() }
    }

    fn cat(id: &'static str) -> Item {
        Item::Catalog { id, variant: None }
    }

    #[test]
    fn adding_writes_nothing_and_a_second_program_replaces_the_first() {
        let mut q = Queue::default();
        assert_eq!(q.add(Board::Uno, cat("uno-snake")), Ok(None));
        let old = q.add(Board::Uno, cat("uno-dice")).unwrap();
        assert_eq!(old, Some(cat("uno-snake")));
        assert_eq!(q.items().len(), 1);
        assert!(q.add(Board::Uno, cat("wled")).unwrap_err().contains("runs on"));
    }

    #[test]
    fn flipper_files_stack_up() {
        let mut q = Queue::default();
        q.add(Board::FlipperZero, cat("flipper-songs")).unwrap();
        q.add(Board::FlipperZero, cat("flipper-christmas")).unwrap();
        q.add(Board::FlipperZero, Item::File("/x/tv remote.ir".into())).unwrap();
        assert!(q.program.is_none());
        assert_eq!(q.extras.len(), 3);
        q.remove(0);
        assert_eq!(q.extras.len(), 2);
    }

    #[test]
    fn pasted_code_is_recognised() {
        assert_eq!(detect_lang("void setup() {}\nvoid loop() {}"), Some(Lang::Arduino));
        assert_eq!(detect_lang("import board\nimport digitalio\n"), Some(Lang::CircuitPython));
        assert_eq!(detect_lang("from machine import Pin\n"), Some(Lang::MicroPython));
        assert_eq!(detect_lang("print('hi')"), None);
        assert!(lang_fits(Lang::MicroPython, Board::Uno).is_err());
        assert!(lang_fits(Lang::Arduino, Board::FlipperZero).is_err());
        assert!(lang_fits(Lang::CircuitPython, Board::Esp32S3).is_ok());
    }

    #[test]
    fn files_must_suit_the_board() {
        assert!(file_fits(Path::new("a.uf2"), Board::Pico).is_ok());
        assert!(file_fits(Path::new("a.uf2"), Board::Uno).is_err());
        assert!(file_fits(Path::new("a.hex"), Board::Uno).is_ok());
        assert!(file_fits(Path::new("song.FMF"), Board::FlipperZero).is_ok());
        assert!(file_fits(Path::new("a.exe"), Board::Esp32).is_err());
    }

    #[test]
    fn an_esp_sketch_backs_up_first_then_builds_and_uploads() {
        let mut q = Queue::default();
        q.add(Board::Esp32S3, cat("esp-reaction-game")).unwrap();
        let ops = plan(Board::Esp32S3, &q, &dirs(), "2026-12-19").unwrap();
        assert!(matches!(&ops[0], Op::Hands { until: Until::BoardReady, .. }));
        let backup = ops.iter().position(|o| matches!(o, Op::Run { args, .. } if args.contains(&"read_flash".to_string()))).unwrap();
        let upload = ops.iter().position(|o| matches!(o, Op::Run { args, .. } if args.first().is_some_and(|a| a == "upload"))).unwrap();
        assert!(backup < upload, "the backup must come before anything is written");
        assert!(ops.iter().any(|o| matches!(o, Op::Run { args, .. } if args.iter().any(|a| a == "esp32:esp32:esp32s3"))));
        // esptool only accepts its own chip names.
        assert!(ops.iter().any(|o| matches!(o, Op::Run { args, .. } if args.windows(2).any(|w| w[0] == "--chip" && w[1] == "esp32s3"))));
        assert!(ops.iter().any(|o| matches!(o, Op::WriteFiles { files, .. } if files.iter().any(|(p, _)| p == "reaction-game/board_light.h"))));
    }

    #[test]
    fn a_pico_download_is_checked_then_copied_in_bootsel() {
        let mut q = Queue::default();
        q.add(Board::Pico, Item::Catalog { id: "circuitpython", variant: Some("Pico W (with Wi-Fi)") }).unwrap();
        let ops = plan(Board::Pico, &q, &dirs(), "t").unwrap();
        match &ops[0] {
            Op::Download { sha256, url, .. } => {
                assert!(url.contains("pico_w"));
                assert_eq!(sha256.as_deref(), Some("c8c117622ce73a8d9ff665b635a8a6d968c9868b51b8fed6cbf448416bafa75a"));
            }
            o => panic!("{o:?}"),
        }
        assert!(matches!(ops[1], Op::Hands { until: Until::PicoDrive, .. }));
        assert!(matches!(ops[2], Op::CopyUf2 { .. }));
        // Without the Pico / Pico W choice it asks instead of guessing.
        let mut q = Queue::default();
        q.add(Board::Pico, cat("circuitpython")).unwrap();
        assert!(plan(Board::Pico, &q, &dirs(), "t").is_err());
    }

    #[test]
    fn source_builds_check_the_commit_and_pick_by_flash_size() {
        let mut q = Queue::default();
        q.add(Board::Esp32S3, cat("wled")).unwrap();
        let ops = plan(Board::Esp32S3, &q, &dirs(), "t").unwrap();
        assert!(ops.iter().any(|o| matches!(o, Op::CheckCommit { commit, .. } if commit.len() == 40)));
        let Some(Op::PickBuild { choices, .. }) = ops.last() else { panic!() };
        assert_eq!(pick_build(choices, Some(8)).as_deref(), Some("esp32s3dev_8MB_opi"));
        assert_eq!(pick_build(choices, Some(16)).as_deref(), Some("esp32s3dev_16MB_opi"));
        assert_eq!(pick_build(choices, Some(4)).as_deref(), Some("esp32s3_4M_qspi"));
        assert_eq!(pick_build(choices, None), None);
        assert_eq!(parse_flash_size("Manufacturer: c8\nDetected flash size: 8MB\n"), Some(8));
    }

    #[test]
    fn partial_esp_images_are_refused() {
        let mut full = vec![0xFFu8; 0x9000];
        full[0] = 0xE9;
        full[0x8000] = 0xAA;
        full[0x8001] = 0x50;
        assert!(check_esp_image(&full, Board::Esp32S3).is_ok());
        assert!(check_esp_image(&full, Board::Esp32).is_err(), "the original ESP32's bootloader sits at 0x1000");
        full[0x1000] = 0xE9;
        assert!(check_esp_image(&full, Board::Esp32).is_ok());
        assert!(check_esp_image(&[0xE9; 100], Board::Esp32C3).is_err());
    }

    #[test]
    fn flipper_plan_copies_into_the_right_folders() {
        let mut q = Queue::default();
        q.add(Board::FlipperZero, cat("flipper-songs")).unwrap();
        let ops = plan(Board::FlipperZero, &q, &dirs(), "t").unwrap();
        let Op::FlipperFiles { files } = &ops[1] else { panic!() };
        assert!(files.iter().all(|(p, _)| p.starts_with("/ext/music_player/") && p.ends_with(".fmf")));
        assert_eq!(safe_name("../../evil name.fmf"), "_.._evil_name.fmf");
        assert_eq!(flipper_dir("x.sub"), Some("/ext/subghz"));
    }

    #[test]
    fn a_zipped_download_is_unpacked_before_it_is_copied() {
        let mut q = Queue::default();
        q.add(Board::Pico2, Item::Catalog { id: "meshtastic", variant: Some("Pico 2 W (with Wi-Fi)") }).unwrap();
        let ops = plan(Board::Pico2, &q, &dirs(), "t").unwrap();
        assert!(matches!(&ops[0], Op::Download { url, .. } if url.ends_with(".zip")));
        let Op::Unzip { member, to, .. } = &ops[1] else { panic!("{:?}", ops[1]) };
        assert!(member.contains("pico2w"));
        assert!(matches!(&ops[3], Op::CopyUf2 { file } if file == to));
    }

    #[test]
    fn a_flipper_update_is_downloaded_then_asks_about_the_battery_and_goes_last() {
        let mut q = Queue::default();
        q.add(Board::FlipperZero, cat("flipper-songs")).unwrap();
        q.add(Board::FlipperZero, cat("flipper-unleashed")).unwrap();
        // A second firmware takes the first one's place.
        assert!(q.add(Board::FlipperZero, cat("flipper-momentum")).unwrap().is_some());
        let ops = plan(Board::FlipperZero, &q, &dirs(), "t").unwrap();
        let at = |f: fn(&Op) -> bool| ops.iter().position(f).unwrap();
        let songs = at(|o| matches!(o, Op::FlipperFiles { .. }));
        let download = at(|o| matches!(o, Op::Download { url, .. } if url.contains("mntm-012")));
        let ask = at(|o| matches!(o, Op::Hands { text, until: Until::Clicked, .. } if text.contains("charge") && text.contains("unplug")));
        let update = at(|o| matches!(o, Op::FlipperUpdate { .. }));
        assert!(songs < download && download < ask && ask < update);
        // An update file the person downloaded themselves works the same way.
        let mut q = Queue::default();
        q.add(Board::FlipperZero, Item::File("/d/flipper-z-f7-update-1.tgz".into())).unwrap();
        let ops = plan(Board::FlipperZero, &q, &dirs(), "t").unwrap();
        assert!(ops.iter().any(|o| matches!(o, Op::FlipperUpdate { package } if package.ends_with("flipper-z-f7-update-1.tgz"))));
        assert!(q.add(Board::Pico, Item::File("/d/x.tgz".into())).is_err());
    }

    #[test]
    fn pasted_arduino_code_builds_and_python_goes_beside_the_program() {
        let mut q = Queue::default();
        q.add(Board::Pico, Item::Pasted { code: "void setup(){}\nvoid loop(){}".into(), lang: Lang::Arduino }).unwrap();
        let ops = plan(Board::Pico, &q, &dirs(), "t").unwrap();
        assert!(ops.iter().any(|o| matches!(o, Op::CopyUf2 { file } if file.ends_with("pasted_sketch.ino.uf2"))));
        let mut q = Queue::default();
        q.add(Board::Pico, Item::Pasted { code: "import board\n".into(), lang: Lang::CircuitPython }).unwrap();
        assert!(q.program.is_none());
        let ops = plan(Board::Pico, &q, &dirs(), "t").unwrap();
        assert!(ops.iter().any(|o| matches!(o, Op::CopyToCircuitPy { name, .. } if name == "code.py")));
    }

    #[test]
    fn port_goes_in_as_one_argument() {
        let a = with_port(&["--port".into(), "{port}".into()], "/dev/ttyUSB0; rm -rf ~");
        assert_eq!(a[1], "/dev/ttyUSB0; rm -rf ~");
        assert!(plan(Board::Uno, &Queue::default(), &dirs(), "t").is_err());
    }
}
