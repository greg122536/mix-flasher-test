//! Fun things to put on each board: the catalogue behind the Projects page.
//!
//! Three kinds of entry:
//! - built-in projects written for Mix Flasher (compiled into the app, built on this computer);
//! - ready-made firmware from the project's official download, pinned to one version and checked
//!   against the SHA-256 recorded here before anything is written;
//! - open-source projects built from their source at a pinned version (the commit is checked).
//!
//! Nothing here writes to a board by itself: entries are picked by the person, put on the
//! "going on this board" list, and only written when they press Write.

use crate::connect::Board;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Games,
    Lights,
    Sound,
    Sensors,
    Wireless,
    Tools,
    /// Tools for poking at your own devices and networks: scanners, sniffers, debuggers.
    Hacking,
    Python,
}

impl Category {
    pub const ALL: [Category; 8] = [Category::Games, Category::Lights, Category::Sound, Category::Sensors, Category::Wireless, Category::Tools, Category::Hacking, Category::Python];
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Category::Games => "Games",
            Category::Lights => "Lights",
            Category::Sound => "Sound and music",
            Category::Sensors => "Sensors",
            Category::Wireless => "Wireless",
            Category::Tools => "Tools",
            Category::Hacking => "Hacking tools",
            Category::Python => "Python on the board",
        }
    }
}

/// An Arduino library, by its name in the Arduino library list, at a fixed version.
#[derive(Debug, Clone, Copy)]
pub struct Lib {
    pub name: &'static str,
    pub version: &'static str,
}

/// A file shipped inside the app.
#[derive(Debug, Clone, Copy)]
pub struct SrcFile {
    pub path: &'static str,
    pub body: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// Copied to the Pico's BOOTSEL drive.
    Uf2,
    /// A complete ESP32 image written from address 0.
    EspFull,
}

/// A ready-made firmware file for one board (and one variant of it, when there are several).
#[derive(Debug, Clone, Copy)]
pub struct Image {
    pub board: Board,
    /// Empty when the board has only one choice; otherwise what to ask ("Pico W", ...).
    pub variant: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
    pub kind: ImageKind,
    /// Set when `url` is a .zip: the firmware file to take out of it. `sha256` and `size` are
    /// then the .zip's.
    pub inside: Option<Member>,
}

/// One file in a downloaded .zip, checked again after it's taken out.
#[derive(Debug, Clone, Copy)]
pub struct Member {
    pub name: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// One PlatformIO build of a source project.
#[derive(Debug, Clone, Copy)]
pub struct PioEnv {
    pub board: Board,
    pub env: &'static str,
    /// Flash size in MB this build needs, if it matters (checked on the board first).
    pub flash_mb: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub enum How {
    /// An Arduino sketch built with arduino-cli. `wifi` picks the Pico W build.
    Sketch { name: &'static str, files: &'static [SrcFile], libs: &'static [Lib], wifi: bool },
    /// Ready-made firmware files.
    Images(&'static [Image]),
    /// A PlatformIO project fetched at a pinned commit and built here.
    Source { repo: &'static str, tag: &'static str, commit: &'static str, envs: &'static [PioEnv] },
    /// A Flipper firmware update package (.tgz), copied to the SD card and installed by the
    /// Flipper itself.
    FlipperUpdate { url: &'static str, sha256: &'static str, size: u64 },
    /// Files copied onto a Flipper's SD card.
    FlipperFiles { dir: &'static str, files: &'static [SrcFile] },
    /// Nothing to write from the list: the Live view's "Set up a sensor board" does it.
    LiveView,
    /// Help text only: nothing to write or install.
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Written for Mix Flasher.
    BuiltIn,
    /// Someone else's project: shown with its name, home page and licence.
    Project { by: &'static str, home: &'static str, licence: &'static str },
}

#[derive(Debug, Clone, Copy)]
pub struct Fun {
    pub id: &'static str,
    pub title: &'static str,
    pub categories: &'static [Category],
    pub boards: &'static [Board],
    pub summary: &'static str,
    /// Parts needed besides the board and cable. Empty: nothing to wire.
    pub parts: &'static [&'static str],
    /// Extra words the search matches.
    pub keywords: &'static str,
    pub source: Source,
    pub how: How,
}

impl Fun {
    /// True if this is the board's whole program (it replaces what's there). Flipper files and
    /// Python files sit next to what's there instead.
    #[must_use]
    pub fn replaces_program(&self) -> bool {
        !matches!(self.how, How::FlipperFiles { .. } | How::LiveView | How::Info)
    }

    /// The choices to ask about for `board` (e.g. "Pico" / "Pico W"). Empty: nothing to ask.
    #[must_use]
    pub fn variants(&self, board: Board) -> Vec<&'static str> {
        match self.how {
            How::Images(imgs) => imgs.iter().filter(|i| i.board == board && !i.variant.is_empty()).map(|i| i.variant).collect(),
            _ => Vec::new(),
        }
    }
}

const CP_HOME: Source = Source::Project { by: "Adafruit", home: "https://circuitpython.org", licence: "MIT" };

/// Every catalogue entry.
pub static FUN: &[Fun] = &[
    Fun { id: "uno-simon-says", title: "Simon says", categories: &[Category::Games], boards: &[Board::Uno], summary: "Watch the lights, then press the buttons in the same order. It gets faster every level.", parts: &["4 LEDs", "4 buttons", "passive buzzer", "4 x 220 Ω resistors"], keywords: "simon memory game buttons leds buzzer", source: Source::BuiltIn,
        how: How::Sketch { name: "simon-says", files: &[SrcFile { path: "simon-says/simon-says.ino", body: include_str!("../../../projects/fun/uno/simon-says/simon-says.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-reaction-timer", title: "Reaction timer", categories: &[Category::Games], boards: &[Board::Uno], summary: "Wait for the light, then hit the button. Shows your time and your best.", parts: &["1 button"], keywords: "reflex speed game button", source: Source::BuiltIn,
        how: How::Sketch { name: "reaction-timer", files: &[SrcFile { path: "reaction-timer/reaction-timer.ino", body: include_str!("../../../projects/fun/uno/reaction-timer/reaction-timer.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-distance-display", title: "Distance meter", categories: &[Category::Sensors], boards: &[Board::Uno], summary: "The ultrasonic sensor measures distance and the LCD shows centimetres and a bar.", parts: &["HC-SR04 ultrasonic sensor", "LCD1602", "10k potentiometer"], keywords: "ultrasonic sonar lcd ruler measure", source: Source::BuiltIn,
        how: How::Sketch { name: "distance-display", files: &[SrcFile { path: "distance-display/distance-display.ino", body: include_str!("../../../projects/fun/uno/distance-display/distance-display.ino") }], libs: &[Lib { name: "LiquidCrystal", version: "1.0.7" }], wifi: false } },
    Fun { id: "uno-theremin", title: "Hand theremin", categories: &[Category::Sound], boards: &[Board::Uno], summary: "Wave your hand over the ultrasonic sensor to play notes, like a theremin.", parts: &["HC-SR04 ultrasonic sensor", "passive buzzer"], keywords: "music instrument ultrasonic buzzer", source: Source::BuiltIn,
        how: How::Sketch { name: "theremin", files: &[SrcFile { path: "theremin/theremin.ino", body: include_str!("../../../projects/fun/uno/theremin/theremin.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-wall-wire-finder", title: "Wall wire finder", categories: &[Category::Sensors, Category::Tools], boards: &[Board::Uno], summary: "Senses the hum of live mains cables in a wall, without touching them. Use it with the wall scan in the Live view. A hint only: never drill because of it.", parts: &["10 cm piece of wire", "10 megohm resistor"], keywords: "mains cable wire wall detector live voltage stud scan", source: Source::BuiltIn,
        how: How::Sketch { name: "wall-wire-finder", files: &[SrcFile { path: "wall-wire-finder/wall-wire-finder.ino", body: include_str!("../../../projects/fun/uno/wall-wire-finder/wall-wire-finder.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-servo-radar", title: "Servo radar", categories: &[Category::Sensors], boards: &[Board::Uno], summary: "A servo sweeps the ultrasonic sensor back and forth and draws what it finds.", parts: &["SG90 servo", "HC-SR04 ultrasonic sensor"], keywords: "radar sonar servo scan", source: Source::BuiltIn,
        how: How::Sketch { name: "servo-radar", files: &[SrcFile { path: "servo-radar/servo-radar.ino", body: include_str!("../../../projects/fun/uno/servo-radar/servo-radar.ino") }], libs: &[Lib { name: "Servo", version: "1.3.0" }], wifi: false } },
    Fun { id: "uno-dice", title: "Electronic dice", categories: &[Category::Games], boards: &[Board::Uno], summary: "Press the button: the digit rolls, slows down and lands on 1 to 6.", parts: &["1-digit 7-segment display", "button", "7 x 220 Ω resistors"], keywords: "dice random seven segment display", source: Source::BuiltIn,
        how: How::Sketch { name: "dice", files: &[SrcFile { path: "dice/dice.ino", body: include_str!("../../../projects/fun/uno/dice/dice.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-snake", title: "Snake on an LED matrix", categories: &[Category::Games], boards: &[Board::Uno], summary: "The classic snake game on the 8x8 LED matrix, steered with the joystick.", parts: &["MAX7219 8x8 LED matrix", "joystick"], keywords: "snake game matrix joystick max7219", source: Source::BuiltIn,
        how: How::Sketch { name: "snake", files: &[SrcFile { path: "snake/snake.ino", body: include_str!("../../../projects/fun/uno/snake/snake.ino") }], libs: &[Lib { name: "LedControl", version: "1.0.6" }], wifi: false } },
    Fun { id: "uno-card-lock", title: "Card lock light", categories: &[Category::Sensors], boards: &[Board::Uno], summary: "The first RFID card you scan becomes the key: green for the key, red for anything else.", parts: &["RC522 RFID reader (3.3 V only)", "card or tag", "green and red LEDs"], keywords: "rfid nfc card lock access", source: Source::BuiltIn,
        how: How::Sketch { name: "card-lock", files: &[SrcFile { path: "card-lock/card-lock.ino", body: include_str!("../../../projects/fun/uno/card-lock/card-lock.ino") }], libs: &[Lib { name: "MFRC522", version: "1.4.12" }], wifi: false } },
    Fun { id: "uno-remote-lights", title: "Remote-control lights", categories: &[Category::Wireless], boards: &[Board::Uno], summary: "Use the kit's IR remote to switch three LEDs on and off.", parts: &["IR receiver", "IR remote", "3 LEDs"], keywords: "infrared ir remote control leds", source: Source::BuiltIn,
        how: How::Sketch { name: "remote-lights", files: &[SrcFile { path: "remote-lights/remote-lights.ino", body: include_str!("../../../projects/fun/uno/remote-lights/remote-lights.ino") }], libs: &[Lib { name: "IRremote", version: "4.7.1" }], wifi: false } },
    Fun { id: "uno-weather-station", title: "Weather station", categories: &[Category::Sensors], boards: &[Board::Uno], summary: "Temperature and humidity on the LCD, with the day's high and low.", parts: &["DHT11 sensor", "LCD1602", "10k potentiometer"], keywords: "temperature humidity dht11 lcd weather", source: Source::BuiltIn,
        how: How::Sketch { name: "weather-station", files: &[SrcFile { path: "weather-station/weather-station.ino", body: include_str!("../../../projects/fun/uno/weather-station/weather-station.ino") }], libs: &[Lib { name: "LiquidCrystal", version: "1.0.7" }, Lib { name: "SimpleDHT", version: "1.0.15" }], wifi: false } },
    Fun { id: "uno-buzzer-songs", title: "Song box", categories: &[Category::Sound], boards: &[Board::Uno], summary: "Plays tunes on the passive buzzer; press the button for the next song.", parts: &["passive buzzer", "button"], keywords: "music songs melody buzzer", source: Source::BuiltIn,
        how: How::Sketch { name: "buzzer-songs", files: &[SrcFile { path: "buzzer-songs/buzzer-songs.ino", body: include_str!("../../../projects/fun/uno/buzzer-songs/buzzer-songs.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-night-light", title: "Night light", categories: &[Category::Lights], boards: &[Board::Uno], summary: "The darker the room gets, the brighter the LED glows.", parts: &["photoresistor", "10k resistor", "LED"], keywords: "light sensor ldr photoresistor led", source: Source::BuiltIn,
        how: How::Sketch { name: "night-light", files: &[SrcFile { path: "night-light/night-light.ino", body: include_str!("../../../projects/fun/uno/night-light/night-light.ino") }], libs: &[], wifi: false } },
    Fun { id: "esp-wifi-light-switch", title: "Wi-Fi light switch", categories: &[Category::Wireless, Category::Lights], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "The board makes its own Wi-Fi network: join it with your phone and pick a colour for its light.", parts: &[], keywords: "wifi web phone remote led colour hotspot", source: Source::BuiltIn,
        how: How::Sketch { name: "wifi-light-switch", files: &[SrcFile { path: "wifi-light-switch/wifi-light-switch.ino", body: include_str!("../../../projects/fun/esp32/wifi-light-switch/wifi-light-switch.ino") }, SrcFile { path: "wifi-light-switch/board_light.h", body: include_str!("../../../projects/fun/esp32/wifi-light-switch/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-reaction-game", title: "Reaction game", categories: &[Category::Games], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "When the light turns green, press BOOT as fast as you can. Nothing to wire.", parts: &[], keywords: "reflex speed game button", source: Source::BuiltIn,
        how: How::Sketch { name: "reaction-game", files: &[SrcFile { path: "reaction-game/reaction-game.ino", body: include_str!("../../../projects/fun/esp32/reaction-game/reaction-game.ino") }, SrcFile { path: "reaction-game/board_light.h", body: include_str!("../../../projects/fun/esp32/reaction-game/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-air-busyness", title: "How busy is the air?", categories: &[Category::Wireless, Category::Sensors], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Counts the Wi-Fi networks around you and shows which channels are crowded. Only listens.", parts: &[], keywords: "wifi scanner channels signal", source: Source::BuiltIn,
        how: How::Sketch { name: "air-busyness", files: &[SrcFile { path: "air-busyness/air-busyness.ino", body: include_str!("../../../projects/fun/esp32/air-busyness/air-busyness.ino") }, SrcFile { path: "air-busyness/board_light.h", body: include_str!("../../../projects/fun/esp32/air-busyness/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-wall-wire-finder", title: "Wall wire finder", categories: &[Category::Sensors, Category::Tools], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Senses the hum of live mains cables in a wall, without touching them. Use it with the wall scan in the Live view. A hint only: never drill because of it.", parts: &["10 cm piece of wire (GPIO 34 on the original ESP32, GPIO 1 on the others)", "10 megohm resistor"], keywords: "mains cable wire wall detector live voltage stud scan", source: Source::BuiltIn,
        how: How::Sketch { name: "wall-wire-finder", files: &[SrcFile { path: "wall-wire-finder/wall-wire-finder.ino", body: include_str!("../../../projects/fun/esp32/wall-wire-finder/wall-wire-finder.ino") }, SrcFile { path: "wall-wire-finder/board_light.h", body: include_str!("../../../projects/fun/esp32/wall-wire-finder/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-bluetooth-name-tag", title: "Bluetooth name tag", categories: &[Category::Wireless], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "The board shows up in your phone's Bluetooth list with a name you choose.", parts: &[], keywords: "bluetooth ble beacon name", source: Source::BuiltIn,
        how: How::Sketch { name: "bluetooth-name-tag", files: &[SrcFile { path: "bluetooth-name-tag/bluetooth-name-tag.ino", body: include_str!("../../../projects/fun/esp32/bluetooth-name-tag/bluetooth-name-tag.ino") }, SrcFile { path: "bluetooth-name-tag/board_light.h", body: include_str!("../../../projects/fun/esp32/bluetooth-name-tag/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-touch-piano", title: "Touch piano", categories: &[Category::Sound], boards: &[Board::Esp32, Board::Esp32S3], summary: "Touch wires to play notes. Needs a board with touch pins: the original ESP32 or the S3.", parts: &["8 short wires", "passive buzzer"], keywords: "music touch piano capacitive", source: Source::BuiltIn,
        how: How::Sketch { name: "touch-piano", files: &[SrcFile { path: "touch-piano/touch-piano.ino", body: include_str!("../../../projects/fun/esp32/touch-piano/touch-piano.ino") }, SrcFile { path: "touch-piano/board_light.h", body: include_str!("../../../projects/fun/esp32/touch-piano/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "pico-morse-blinker", title: "Morse code blinker", categories: &[Category::Lights], boards: &[Board::Pico, Board::Pico2], summary: "Type a message and the Pico blinks it in Morse code.", parts: &[], keywords: "morse code led message", source: Source::BuiltIn,
        how: How::Sketch { name: "morse-blinker", files: &[SrcFile { path: "morse-blinker/morse-blinker.ino", body: include_str!("../../../projects/fun/pico/morse-blinker/morse-blinker.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-bootsel-reaction", title: "BOOTSEL reaction game", categories: &[Category::Games], boards: &[Board::Pico, Board::Pico2], summary: "When the LED comes on, press the BOOTSEL button. Nothing to wire.", parts: &[], keywords: "reflex speed game button", source: Source::BuiltIn,
        how: How::Sketch { name: "bootsel-reaction", files: &[SrcFile { path: "bootsel-reaction/bootsel-reaction.ino", body: include_str!("../../../projects/fun/pico/bootsel-reaction/bootsel-reaction.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-thermometer", title: "Chip thermometer", categories: &[Category::Sensors], boards: &[Board::Pico, Board::Pico2], summary: "Reads the chip's own temperature sensor and blinks faster as it warms up.", parts: &[], keywords: "temperature sensor", source: Source::BuiltIn,
        how: How::Sketch { name: "thermometer", files: &[SrcFile { path: "thermometer/thermometer.ino", body: include_str!("../../../projects/fun/pico/thermometer/thermometer.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-mute-button", title: "Mute button", categories: &[Category::Tools], boards: &[Board::Pico, Board::Pico2], summary: "A big button that mutes and unmutes this computer's sound, like a media key.", parts: &["button"], keywords: "usb keyboard media key mute macro", source: Source::BuiltIn,
        how: How::Sketch { name: "mute-button", files: &[SrcFile { path: "mute-button/mute-button.ino", body: include_str!("../../../projects/fun/pico/mute-button/mute-button.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-picow-light-switch", title: "Wi-Fi light switch (Pico W)", categories: &[Category::Wireless, Category::Lights], boards: &[Board::Pico, Board::Pico2], summary: "The Pico W makes its own Wi-Fi network: switch its LED from your phone.", parts: &[], keywords: "wifi web phone remote led hotspot", source: Source::BuiltIn,
        how: How::Sketch { name: "picow-light-switch", files: &[SrcFile { path: "picow-light-switch/picow-light-switch.ino", body: include_str!("../../../projects/fun/pico/picow-light-switch/picow-light-switch.ino") }], libs: &[], wifi: true } },
    Fun { id: "flipper-songs", title: "Song pack for Music Player", categories: &[Category::Sound], boards: &[Board::FlipperZero], summary: "Five classic tunes (Ode to Joy, Für Elise, Twinkle Twinkle, Korobeiniki, When the Saints) for the Flipper's built-in Music Player.", parts: &[], keywords: "music songs melody player fmf", source: Source::BuiltIn,
        how: How::FlipperFiles { dir: "/ext/music_player", files: &[SrcFile { path: "fur_elise.fmf", body: include_str!("../../../projects/fun/flipper/songs/fur_elise.fmf") }, SrcFile { path: "korobeiniki.fmf", body: include_str!("../../../projects/fun/flipper/songs/korobeiniki.fmf") }, SrcFile { path: "ode_to_joy.fmf", body: include_str!("../../../projects/fun/flipper/songs/ode_to_joy.fmf") }, SrcFile { path: "twinkle_twinkle.fmf", body: include_str!("../../../projects/fun/flipper/songs/twinkle_twinkle.fmf") }, SrcFile { path: "when_the_saints.fmf", body: include_str!("../../../projects/fun/flipper/songs/when_the_saints.fmf") }] } },
    Fun { id: "flipper-christmas", title: "Christmas song pack", categories: &[Category::Sound], boards: &[Board::FlipperZero], summary: "Jingle Bells, We Wish You a Merry Christmas, Deck the Halls and Silent Night for the Flipper's built-in Music Player.", parts: &[], keywords: "music songs christmas holiday carols fmf", source: Source::BuiltIn,
        how: How::FlipperFiles { dir: "/ext/music_player", files: &[SrcFile { path: "deck_the_halls.fmf", body: include_str!("../../../projects/fun/flipper/christmas/deck_the_halls.fmf") }, SrcFile { path: "jingle_bells.fmf", body: include_str!("../../../projects/fun/flipper/christmas/jingle_bells.fmf") }, SrcFile { path: "silent_night.fmf", body: include_str!("../../../projects/fun/flipper/christmas/silent_night.fmf") }, SrcFile { path: "we_wish_you.fmf", body: include_str!("../../../projects/fun/flipper/christmas/we_wish_you.fmf") }] } },
    Fun { id: "s3-voice-recorder", title: "Voice recorder", categories: &[Category::Sound, Category::Tools], boards: &[Board::Esp32S3], summary: "Press BOOT to record, press again to stop. Saves WAV files to a microSD card; without a card it keeps up to 2 minutes in memory and sends it to this computer (run python3 ~/.cache/mix-flasher/work/s3-voice-recorder/s3-voice-recorder/listen.py). Record people only if they agree.", parts: &["INMP441 I2S microphone", "microSD card module (3.3 V) and card (optional)", "jumper wires"], keywords: "record audio wav microphone inmp441 sd card dictaphone", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-voice-recorder", files: &[SrcFile { path: "s3-voice-recorder/s3-voice-recorder.ino", body: include_str!("../../../projects/fun/esp32s3/s3-voice-recorder/s3-voice-recorder.ino") }, SrcFile { path: "s3-voice-recorder/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-recorder/board_light.h") }, SrcFile { path: "s3-voice-recorder/mic.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-recorder/mic.h") }, SrcFile { path: "s3-voice-recorder/audiolink.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-recorder/audiolink.h") }, SrcFile { path: "s3-voice-recorder/listen.py", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/listen.py") }, SrcFile { path: "s3-voice-recorder/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-recorder/link.h") }, SrcFile { path: "s3-voice-recorder/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-voice-recorder/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-push-to-talk", title: "Push to talk to this computer", categories: &[Category::Sound, Category::Tools], boards: &[Board::Esp32S3], summary: "Hold BOOT and speak: this computer saves the sound and writes down the words with whisper.cpp or Whisper, offline, over the USB cable. After writing, run python3 ~/.cache/mix-flasher/work/s3-push-to-talk/s3-push-to-talk/listen.py (the top of that file says how to install the speech-to-text).", parts: &["INMP441 I2S microphone", "jumper wires"], keywords: "speech to text dictation whisper transcribe microphone inmp441 voice", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-push-to-talk", files: &[SrcFile { path: "s3-push-to-talk/s3-push-to-talk.ino", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/s3-push-to-talk.ino") }, SrcFile { path: "s3-push-to-talk/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/board_light.h") }, SrcFile { path: "s3-push-to-talk/mic.h", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/mic.h") }, SrcFile { path: "s3-push-to-talk/audiolink.h", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/audiolink.h") }, SrcFile { path: "s3-push-to-talk/listen.py", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/listen.py") }, SrcFile { path: "s3-push-to-talk/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/link.h") }, SrcFile { path: "s3-push-to-talk/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-push-to-talk/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-voice-commands", title: "Voice commands (on the board)", categories: &[Category::Sound, Category::Lights], boards: &[Board::Esp32S3], summary: "Teach the board up to 5 words in your own voice, then say one to change its light. All on the board, no computer or internet. Set up in a serial monitor at 115200: teach 1 lamp.", parts: &["INMP441 I2S microphone", "jumper wires"], keywords: "ai wake word speech recognition voice command offline microphone inmp441", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-voice-commands", files: &[SrcFile { path: "s3-voice-commands/s3-voice-commands.ino", body: include_str!("../../../projects/fun/esp32s3/s3-voice-commands/s3-voice-commands.ino") }, SrcFile { path: "s3-voice-commands/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-commands/board_light.h") }, SrcFile { path: "s3-voice-commands/mic.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-commands/mic.h") }, SrcFile { path: "s3-voice-commands/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-voice-commands/link.h") }, SrcFile { path: "s3-voice-commands/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-voice-commands/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-gesture-trainer", title: "Gesture trainer (neural network on the board)", categories: &[Category::Sensors, Category::Games], boards: &[Board::Esp32S3], summary: "Show it 3 movements and a small neural network learns them, trained on the board itself. Then it names the movement you make. Use a serial monitor at 115200.", parts: &["MPU6050 (GY-521) motion sensor", "jumper wires"], keywords: "ai machine learning tensor gesture motion accelerometer train", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-gesture-trainer", files: &[SrcFile { path: "s3-gesture-trainer/s3-gesture-trainer.ino", body: include_str!("../../../projects/fun/esp32s3/s3-gesture-trainer/s3-gesture-trainer.ino") }, SrcFile { path: "s3-gesture-trainer/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-gesture-trainer/board_light.h") }, SrcFile { path: "s3-gesture-trainer/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-gesture-trainer/link.h") }, SrcFile { path: "s3-gesture-trainer/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-gesture-trainer/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-own-network-capture", title: "Capture your own Wi-Fi for Wireshark", categories: &[Category::Hacking, Category::Wireless, Category::Tools], boards: &[Board::Esp32S3], summary: "Joins your own network with its password and saves what its access point sends and receives to a .pcap file (message headers only for data, never contents). Only for a network that is yours. After writing, run python3 ~/.cache/mix-flasher/work/s3-own-network-capture/s3-own-network-capture/capture.py.", parts: &[], keywords: "pcap wireshark packet capture sniffer network analysis", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-own-network-capture", files: &[SrcFile { path: "s3-own-network-capture/s3-own-network-capture.ino", body: include_str!("../../../projects/fun/esp32s3/s3-own-network-capture/s3-own-network-capture.ino") }, SrcFile { path: "s3-own-network-capture/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-own-network-capture/board_light.h") }, SrcFile { path: "s3-own-network-capture/capture.py", body: include_str!("../../../projects/fun/esp32s3/s3-own-network-capture/capture.py") }, SrcFile { path: "s3-own-network-capture/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-own-network-capture/link.h") }, SrcFile { path: "s3-own-network-capture/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-own-network-capture/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-usb-macro", title: "USB macro button", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Esp32S3], summary: "The S3 acts as a USB keyboard: press the button and it types your phrase or presses your shortcut on your own computer. Plug into the socket marked USB. Set it in a serial monitor at 115200. US keyboard layout.", parts: &["push button (optional; BOOT works too)"], keywords: "usb keyboard hid macro shortcut type", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-usb-macro", files: &[SrcFile { path: "s3-usb-macro/s3-usb-macro.ino", body: include_str!("../../../projects/fun/esp32s3/s3-usb-macro/s3-usb-macro.ino") }, SrcFile { path: "s3-usb-macro/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-usb-macro/board_light.h") }, SrcFile { path: "s3-usb-macro/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-usb-macro/link.h") }, SrcFile { path: "s3-usb-macro/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-usb-macro/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-ir-remote", title: "Infrared remote learner", categories: &[Category::Hacking, Category::Wireless, Category::Tools], boards: &[Board::Esp32S3], summary: "Learns buttons from your own TV, fan or light remote and plays them back. Up to 8, set up in a serial monitor at 115200.", parts: &["IR receiver (VS1838B)", "IR LED", "NPN transistor (2N2222 or S8050)", "1 kΩ and 100 Ω resistors"], keywords: "ir infrared remote tv learn replay", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-ir-remote", files: &[SrcFile { path: "s3-ir-remote/s3-ir-remote.ino", body: include_str!("../../../projects/fun/esp32s3/s3-ir-remote/s3-ir-remote.ino") }, SrcFile { path: "s3-ir-remote/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-ir-remote/board_light.h") }, SrcFile { path: "s3-ir-remote/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-ir-remote/link.h") }, SrcFile { path: "s3-ir-remote/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-ir-remote/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-i2c-scanner", title: "I2C scanner", categories: &[Category::Hacking, Category::Tools, Category::Sensors], boards: &[Board::Esp32S3], summary: "Lists the address of every chip on the I2C pins and guesses what it is. Results in a serial monitor at 115200.", parts: &["the I2C module to check (3.3 V)", "jumper wires"], keywords: "i2c scanner address sensor debug", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-i2c-scanner", files: &[SrcFile { path: "s3-i2c-scanner/s3-i2c-scanner.ino", body: include_str!("../../../projects/fun/esp32s3/s3-i2c-scanner/s3-i2c-scanner.ino") }, SrcFile { path: "s3-i2c-scanner/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-i2c-scanner/board_light.h") }, SrcFile { path: "s3-i2c-scanner/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-i2c-scanner/link.h") }, SrcFile { path: "s3-i2c-scanner/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-i2c-scanner/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-pin-meter", title: "Pin meter (voltage and logic levels)", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Esp32S3], summary: "Shows the voltage and HIGH or LOW on six pins, a rough voltmeter for your own circuits. 0 to 3.3 V only. Results in a serial monitor at 115200.", parts: &["jumper wires"], keywords: "multimeter voltmeter logic levels probe adc", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-pin-meter", files: &[SrcFile { path: "s3-pin-meter/s3-pin-meter.ino", body: include_str!("../../../projects/fun/esp32s3/s3-pin-meter/s3-pin-meter.ino") }, SrcFile { path: "s3-pin-meter/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-pin-meter/board_light.h") }, SrcFile { path: "s3-pin-meter/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-pin-meter/link.h") }, SrcFile { path: "s3-pin-meter/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-pin-meter/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "s3-serial-bridge", title: "Serial bridge", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Esp32S3], summary: "A USB-to-serial adapter for your own boards and devices (3.3 V): GPIO 17 sends, GPIO 18 receives. BOOT changes the speed.", parts: &["jumper wires to the other device"], keywords: "uart serial adapter console ttl bridge", source: Source::BuiltIn,
        how: How::Sketch { name: "s3-serial-bridge", files: &[SrcFile { path: "s3-serial-bridge/s3-serial-bridge.ino", body: include_str!("../../../projects/fun/esp32s3/s3-serial-bridge/s3-serial-bridge.ino") }, SrcFile { path: "s3-serial-bridge/board_light.h", body: include_str!("../../../projects/fun/esp32s3/s3-serial-bridge/board_light.h") }, SrcFile { path: "s3-serial-bridge/link.h", body: include_str!("../../../projects/fun/esp32s3/s3-serial-bridge/link.h") }, SrcFile { path: "s3-serial-bridge/board-options.txt", body: include_str!("../../../projects/fun/esp32s3/s3-serial-bridge/board-options.txt") }], libs: &[], wifi: false } },
    Fun { id: "esp-ble-scanner", title: "Bluetooth scanner", categories: &[Category::Hacking, Category::Wireless, Category::Tools], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Lists nearby Bluetooth LE devices with their names and signal strength. Only listens. Results in a serial monitor at 115200.", parts: &[], keywords: "bluetooth ble scan nearby devices signal", source: Source::BuiltIn,
        how: How::Sketch { name: "ble-scanner", files: &[SrcFile { path: "ble-scanner/ble-scanner.ino", body: include_str!("../../../projects/fun/esp32/ble-scanner/ble-scanner.ino") }, SrcFile { path: "ble-scanner/board_light.h", body: include_str!("../../../projects/fun/esp32/ble-scanner/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-wifi-channel-counter", title: "Wi-Fi channel counter", categories: &[Category::Hacking, Category::Wireless, Category::Tools], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Counts the packets on each Wi-Fi channel so you can see how busy each really is. Only counts, stores nothing. Results in a serial monitor at 115200.", parts: &[], keywords: "wifi packet channel monitor busy", source: Source::BuiltIn,
        how: How::Sketch { name: "wifi-channel-counter", files: &[SrcFile { path: "wifi-channel-counter/wifi-channel-counter.ino", body: include_str!("../../../projects/fun/esp32/wifi-channel-counter/wifi-channel-counter.ino") }, SrcFile { path: "wifi-channel-counter/board_light.h", body: include_str!("../../../projects/fun/esp32/wifi-channel-counter/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-wifi-scanner", title: "Wi-Fi network scanner", categories: &[Category::Hacking, Category::Wireless], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Lists the Wi-Fi networks around you with channel, signal, security and router address, and flags open or WEP networks. Only listens. Results in a serial monitor at 115200.", parts: &[], keywords: "wifi scanner analyzer networks ssid channel security wardriving", source: Source::BuiltIn,
        how: How::Sketch { name: "wifi-scanner", files: &[SrcFile { path: "wifi-scanner/wifi-scanner.ino", body: include_str!("../../../projects/fun/esp32/wifi-scanner/wifi-scanner.ino") }, SrcFile { path: "wifi-scanner/board_light.h", body: include_str!("../../../projects/fun/esp32/wifi-scanner/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-tracker-finder", title: "Bluetooth tracker finder", categories: &[Category::Hacking, Category::Wireless], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Warns about AirTags and other Find My tags away from their owner, Tiles, Samsung SmartTags and Google Find My tags near you, and how long each has stayed. Carry it with you. Only listens.", parts: &[], keywords: "airtag tile smarttag tracker stalker following bluetooth ble find my", source: Source::BuiltIn,
        how: How::Sketch { name: "tracker-finder", files: &[SrcFile { path: "tracker-finder/tracker-finder.ino", body: include_str!("../../../projects/fun/esp32/tracker-finder/tracker-finder.ino") }, SrcFile { path: "tracker-finder/board_light.h", body: include_str!("../../../projects/fun/esp32/tracker-finder/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-signal-hunter", title: "Wi-Fi hot and cold", categories: &[Category::Hacking, Category::Games, Category::Wireless], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "Type your own Wi-Fi network's name, then walk around: the light blinks faster as you get closer to the router. Finds hidden routers and the best spot for a device.", parts: &[], keywords: "wifi signal strength finder router hunt game fox hunt", source: Source::BuiltIn,
        how: How::Sketch { name: "signal-hunter", files: &[SrcFile { path: "signal-hunter/signal-hunter.ino", body: include_str!("../../../projects/fun/esp32/signal-hunter/signal-hunter.ino") }, SrcFile { path: "signal-hunter/board_light.h", body: include_str!("../../../projects/fun/esp32/signal-hunter/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "esp-ctf-box", title: "Capture the flag box", categories: &[Category::Hacking, Category::Games, Category::Wireless], boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Esp32C5], summary: "The board makes its own Wi-Fi network with a puzzle website: find 5 hidden flags with view-source, robots.txt, decoding, cookies and headers. Safe web-hacking practice. Network name and password appear in a serial monitor at 115200.", parts: &[], keywords: "ctf capture the flag web hacking practice puzzle learn security", source: Source::BuiltIn,
        how: How::Sketch { name: "ctf-box", files: &[SrcFile { path: "ctf-box/ctf-box.ino", body: include_str!("../../../projects/fun/esp32/ctf-box/ctf-box.ino") }, SrcFile { path: "ctf-box/board_light.h", body: include_str!("../../../projects/fun/esp32/ctf-box/board_light.h") }], libs: &[], wifi: false } },
    Fun { id: "pico-debugprobe", title: "Debug probe (SWD and serial)", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Pico, Board::Pico2], summary: "Raspberry Pi's official firmware that turns the Pico into a debugger for other boards: SWD for OpenOCD and a USB serial adapter. Program and debug ARM chips in your own gadgets.", parts: &[], keywords: "swd jtag openocd debugger cmsis-dap picoprobe uart serial adapter", source: Source::Project { by: "Raspberry Pi", home: "https://github.com/raspberrypi/debugprobe", licence: "MIT" },
        how: How::Images(&[
            Image { board: Board::Pico, variant: "", url: "https://github.com/raspberrypi/debugprobe/releases/download/debugprobe-v2.3.1/debugprobe_on_pico.uf2", sha256: "6649ebba11df46cfa6cfa1faec9706bd21303893cf3f1e40067284bd4e3792d4", size: 105_984, kind: ImageKind::Uf2, inside: None },
            Image { board: Board::Pico2, variant: "", url: "https://github.com/raspberrypi/debugprobe/releases/download/debugprobe-v2.3.1/debugprobe_on_pico2.uf2", sha256: "98cbb993872e4bb7bf7ac064cef8986cda171b9e783ef6ce1544873d7b704621", size: 99_840, kind: ImageKind::Uf2, inside: None },
        ]) },
    Fun { id: "pico-mouse-jiggler", title: "Mouse jiggler", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Pico, Board::Pico2], summary: "Nudges your computer's mouse one pixel every 30 seconds so the screen doesn't lock or sleep. BOOTSEL switches it on and off. Nothing to wire.", parts: &[], keywords: "mouse jiggler mover keep awake usb hid", source: Source::BuiltIn,
        how: How::Sketch { name: "mouse-jiggler", files: &[SrcFile { path: "mouse-jiggler/mouse-jiggler.ino", body: include_str!("../../../projects/fun/pico/mouse-jiggler/mouse-jiggler.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-bootsel-macro", title: "Macro button (types a saved line)", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Pico, Board::Pico2], summary: "Press BOOTSEL and the Pico types a line you saved, on your own computer, like a tiny rubber ducky. Set the line in a serial monitor at 115200. Don't save passwords in it.", parts: &[], keywords: "rubber ducky badusb keyboard macro hid typer", source: Source::BuiltIn,
        how: How::Sketch { name: "bootsel-macro", files: &[SrcFile { path: "bootsel-macro/bootsel-macro.ino", body: include_str!("../../../projects/fun/pico/bootsel-macro/bootsel-macro.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-uart-sniffer", title: "Serial sniffer", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Pico, Board::Pico2], summary: "Listens to the serial (UART) wires inside your own gadget, like a router's debug port, and shows both directions. Never sends anything. Results in a serial monitor at 115200.", parts: &["jumper wires", "the gadget's serial pins (3.3 V)"], keywords: "uart serial sniffer debug port router console tx rx reverse engineering", source: Source::BuiltIn,
        how: How::Sketch { name: "uart-sniffer", files: &[SrcFile { path: "uart-sniffer/uart-sniffer.ino", body: include_str!("../../../projects/fun/pico/uart-sniffer/uart-sniffer.ino") }], libs: &[], wifi: false } },
    Fun { id: "pico-i2c-scanner", title: "I2C scanner", categories: &[Category::Hacking, Category::Tools, Category::Sensors], boards: &[Board::Pico, Board::Pico2], summary: "Lists the address of every chip on the I2C wires and guesses what it is. Results in a serial monitor at 115200.", parts: &["the I2C module to check (3.3 V)", "jumper wires"], keywords: "i2c scanner address sensor debug", source: Source::BuiltIn,
        how: How::Sketch { name: "i2c-scanner", files: &[SrcFile { path: "i2c-scanner/i2c-scanner.ino", body: include_str!("../../../projects/fun/pico/i2c-scanner/i2c-scanner.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-arduino-isp", title: "Programmer for other chips (ArduinoISP)", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Uno], summary: "Turns the Uno into a programmer for other AVR chips: burn a bootloader onto a new ATmega328P, fix a bricked Uno, or program an ATtiny85. Use avrdude with -c stk500v1 -b 19200.", parts: &["the board or chip to program", "jumper wires", "10 µF capacitor"], keywords: "isp programmer avr atmega attiny bootloader bricked avrdude stk500", source: Source::BuiltIn,
        how: How::Sketch { name: "arduino-isp", files: &[SrcFile { path: "arduino-isp/arduino-isp.ino", body: include_str!("../../../projects/fun/uno/arduino-isp/arduino-isp.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-logic-probe", title: "Logic probe", categories: &[Category::Hacking, Category::Tools], boards: &[Board::Uno], summary: "Touch the probe to a point in your own 5 V or 3.3 V circuit: it says HIGH, LOW, floating or pulsing, and roughly how fast. Results in a serial monitor at 115200.", parts: &["jumper wire as the probe"], keywords: "logic probe voltage high low pulse frequency debug circuit", source: Source::BuiltIn,
        how: How::Sketch { name: "logic-probe", files: &[SrcFile { path: "logic-probe/logic-probe.ino", body: include_str!("../../../projects/fun/uno/logic-probe/logic-probe.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-i2c-scanner", title: "I2C scanner", categories: &[Category::Hacking, Category::Tools, Category::Sensors], boards: &[Board::Uno], summary: "Lists the address of every chip on the I2C wires (A4 and A5) and guesses what it is. Results in a serial monitor at 115200.", parts: &["the I2C module to check", "jumper wires"], keywords: "i2c scanner address sensor debug", source: Source::BuiltIn,
        how: How::Sketch { name: "i2c-scanner", files: &[SrcFile { path: "i2c-scanner/i2c-scanner.ino", body: include_str!("../../../projects/fun/uno/i2c-scanner/i2c-scanner.ino") }], libs: &[], wifi: false } },
    Fun { id: "uno-safe-cracker", title: "Crack the safe", categories: &[Category::Hacking, Category::Games], boards: &[Board::Uno], summary: "A code-breaking game in a serial monitor at 115200: guess the safe's 4-digit code from clicks and rattles in as few tries as you can. Nothing to wire.", parts: &[], keywords: "code breaking game safe crack puzzle mastermind", source: Source::BuiltIn,
        how: How::Sketch { name: "safe-cracker", files: &[SrcFile { path: "safe-cracker/safe-cracker.ino", body: include_str!("../../../projects/fun/uno/safe-cracker/safe-cracker.ino") }], libs: &[], wifi: false } },
    Fun { id: "s3-speech-tools", title: "Speech and recording tools for this computer", categories: &[Category::Sound, Category::Tools], boards: &[Board::Esp32S3], summary: "Free programs that work offline, to install yourself: whisper.cpp or faster-whisper (speech to text, the latter from Python), Vosk (light live speech to text), Speech Note (an app for dictation, on Flathub) and Audacity (record and edit sound). This is a list only: nothing is installed.", parts: &[], keywords: "speech to text transcribe whisper vosk speech note audacity record", source: Source::BuiltIn,
        how: How::Info },
    Fun { id: "ruview-sensing-node", title: "Wi-Fi sensing node (RuView) for the Live view", categories: &[Category::Wireless, Category::Sensors], boards: &[Board::Esp32S3, Board::Esp32C6, Board::Esp32C5], summary: "Lets the Live view sense movement in your own space. It is not added to the list here: use the \"Set up a sensor board…\" button (also in the Live view). Only with the agreement of everyone who lives there.", parts: &[], keywords: "ruview tracking presence sensing live view csi", source: Source::BuiltIn,
        how: How::LiveView },
    Fun {
        id: "circuitpython",
        title: "CircuitPython",
        categories: &[Category::Python, Category::Tools],
        boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3, Board::Esp32C6, Board::Pico, Board::Pico2],
        summary: "Program the board in Python: it shows up as a drive (on the Pico and S3), and you edit code.py. Version 10.3.2.",
        parts: &[],
        keywords: "python micropython circuitpython code.py repl beginner",
        source: CP_HOME,
        how: How::Images(&[
            Image { board: Board::Pico, variant: "Pico (no Wi-Fi)", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/raspberry_pi_pico/en_US/adafruit-circuitpython-raspberry_pi_pico-en_US-10.3.2.uf2", sha256: "e62df4b66a4f2f68c5920dbca151e1a2caccb66bd1de7545e8d3fe19cfc7b913", size: 1_959_424, kind: ImageKind::Uf2, inside: None },
            Image { board: Board::Pico, variant: "Pico W (with Wi-Fi)", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/raspberry_pi_pico_w/en_US/adafruit-circuitpython-raspberry_pi_pico_w-en_US-10.3.2.uf2", sha256: "c8c117622ce73a8d9ff665b635a8a6d968c9868b51b8fed6cbf448416bafa75a", size: 3_069_952, kind: ImageKind::Uf2, inside: None },
            Image { board: Board::Pico2, variant: "", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/raspberry_pi_pico2/en_US/adafruit-circuitpython-raspberry_pi_pico2-en_US-10.3.2.uf2", sha256: "9d3372b23115977950769363390f2f97dac8b8cc3eb6853be47d5911c988e875", size: 1_834_496, kind: ImageKind::Uf2, inside: None },
            Image { board: Board::Esp32S3, variant: "", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/espressif_esp32s3_devkitc_1_n8r8/en_US/adafruit-circuitpython-espressif_esp32s3_devkitc_1_n8r8-en_US-10.3.2.bin", sha256: "ba4f31ce314f7843b7a7a216e6e7b650b553b445fb67e7b53d08874bc8bb54a8", size: 2_012_544, kind: ImageKind::EspFull, inside: None },
            Image { board: Board::Esp32C3, variant: "", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/espressif_esp32c3_devkitm_1_n4/en_US/adafruit-circuitpython-espressif_esp32c3_devkitm_1_n4-en_US-10.3.2.bin", sha256: "b23fa8a3439bb546c6877907950231a2b58dc0073072bf26b1f407595b665c8c", size: 1_883_280, kind: ImageKind::EspFull, inside: None },
            Image { board: Board::Esp32C6, variant: "", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/espressif_esp32c6_devkitc_1_n8/en_US/adafruit-circuitpython-espressif_esp32c6_devkitc_1_n8-en_US-10.3.2.bin", sha256: "ba689cfb8d1c9dc912cb0bfa21457456fa988e4fcfb5bd87bca20cedfabe41bd", size: 2_047_520, kind: ImageKind::EspFull, inside: None },
            Image { board: Board::Esp32, variant: "", url: "https://adafruit-circuit-python.s3.amazonaws.com/bin/espressif_esp32_devkitc_v4_wroom_32e/en_US/adafruit-circuitpython-espressif_esp32_devkitc_v4_wroom_32e-en_US-10.3.2.bin", sha256: "0b1c7a9b5451b285769b2b9c837f80d64f0996e009fe7e7624a49b74e137dcd5", size: 1_810_976, kind: ImageKind::EspFull, inside: None },
        ]),
    },
    Fun {
        id: "debugprobe",
        title: "Debug probe",
        categories: &[Category::Tools],
        boards: &[Board::Pico, Board::Pico2],
        summary: "Turns the Pico into Raspberry Pi's official debug probe: program and debug other boards (STM32, nRF, another Pico) over SWD, plus a USB serial port. Version 2.2.3.",
        parts: &["jumper wires to the other board's SWD pins"],
        keywords: "swd debugger cmsis-dap openocd probe-rs picoprobe uart",
        source: Source::Project { by: "Raspberry Pi", home: "https://github.com/raspberrypi/debugprobe", licence: "MIT" },
        how: How::Images(&[
            Image { board: Board::Pico, variant: "", url: "https://github.com/raspberrypi/debugprobe/releases/download/debugprobe-v2.2.3/debugprobe_on_pico.uf2", sha256: "a79f2c7889e40eda515a6828ede912e0eb72a08cc811f41c78aa5019dd5a05d6", size: 77_312, kind: ImageKind::Uf2, inside: None },
            Image { board: Board::Pico2, variant: "", url: "https://github.com/raspberrypi/debugprobe/releases/download/debugprobe-v2.2.3/debugprobe_on_pico2.uf2", sha256: "86261312c38b29aaa6a7e534bdfa614588028257c8d720149258ffb0169d52c5", size: 72_704, kind: ImageKind::Uf2, inside: None },
        ]),
    },
    Fun {
        id: "gp2040-ce",
        title: "Game controller (GP2040-CE)",
        categories: &[Category::Games, Category::Tools],
        boards: &[Board::Pico],
        summary: "Turns the Pico into a fast USB game controller for PC, Switch, PlayStation and Xbox: wire arcade buttons to its pins. Version 0.7.12.",
        parts: &["arcade buttons or any push buttons", "wires"],
        keywords: "gamepad controller arcade fightstick hitbox usb xinput switch",
        source: Source::Project { by: "Open Stick Community", home: "https://gp2040-ce.info", licence: "MIT" },
        how: How::Images(&[Image { board: Board::Pico, variant: "", url: "https://github.com/OpenStickCommunity/GP2040-CE/releases/download/v0.7.12/GP2040-CE_0.7.12_Pico.uf2", sha256: "bbbb3dab7e5d1d1ccdb37de12b74e974862381b71e3d3c9a60cc574b9f93d8fe", size: 2_426_880, kind: ImageKind::Uf2, inside: None }]),
    },
    Fun {
        id: "wled",
        title: "WLED light effects",
        categories: &[Category::Lights, Category::Wireless],
        boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3],
        summary: "Hundreds of effects for addressable LED strips (WS2812B / NeoPixel), controlled from your phone. Version 0.15.5, built from source.",
        parts: &["WS2812B LED strip", "5 V power supply big enough for the strip"],
        keywords: "led strip neopixel ws2812 rgb effects ambient lighting",
        source: Source::Project { by: "WLED", home: "https://kno.wled.ge", licence: "EUPL-1.2" },
        how: How::Source {
            repo: "https://github.com/wled/WLED",
            tag: "v0.15.5",
            commit: "c2b968a7019c2dc76b09225ade0dc847946a8cb0",
            envs: &[
                PioEnv { board: Board::Esp32, env: "esp32dev", flash_mb: None },
                PioEnv { board: Board::Esp32C3, env: "esp32c3dev", flash_mb: None },
                PioEnv { board: Board::Esp32S3, env: "esp32s3dev_8MB_opi", flash_mb: Some(8) },
                PioEnv { board: Board::Esp32S3, env: "esp32s3dev_16MB_opi", flash_mb: Some(16) },
                PioEnv { board: Board::Esp32S3, env: "esp32s3_4M_qspi", flash_mb: Some(4) },
            ],
        },
    },
    Fun {
        id: "nerdminer",
        title: "NerdMiner (Bitcoin lottery)",
        categories: &[Category::Games, Category::Wireless],
        boards: &[Board::Esp32, Board::Esp32S3, Board::Esp32C3],
        summary: "A tiny Bitcoin miner: the chance of winning a block is like a lottery ticket, but it's a fun way to learn how mining works. Needs your Wi-Fi and a wallet address, set from your phone after it starts. Version 1.8.3, built from source.",
        parts: &[],
        keywords: "bitcoin crypto miner lottery solo mining",
        source: Source::Project { by: "BitMaker", home: "https://github.com/BitMaker-hub/NerdMiner_v2", licence: "see project" },
        how: How::Source {
            repo: "https://github.com/BitMaker-hub/NerdMiner_v2",
            tag: "nerdminer-release-V1.8.3",
            commit: "a26865f7cdd9ac1a81c5b0a7c355e23cf4a1d568",
            envs: &[
                PioEnv { board: Board::Esp32, env: "ESP32-devKitv1", flash_mb: None },
                PioEnv { board: Board::Esp32S3, env: "ESP32-S3-devKitv1", flash_mb: None },
                PioEnv { board: Board::Esp32C3, env: "ESP32-C3-devKitmv1", flash_mb: None },
            ],
        },
    },
    Fun {
        id: "esp32-bus-pirate",
        title: "ESP32 Bus Pirate",
        categories: &[Category::Tools],
        boards: &[Board::Esp32S3],
        summary: "A hardware hacking multi-tool: talk to I2C, SPI, UART and 1-Wire chips from a web page or terminal. For your own devices. Version 1.8, built from source.",
        parts: &["jumper wires"],
        keywords: "bus pirate i2c spi uart 1-wire jtag logic hardware tool",
        source: Source::Project { by: "geo-tp", home: "https://github.com/geo-tp/ESP32-Bus-Pirate", licence: "MIT" },
        how: How::Source {
            repo: "https://github.com/geo-tp/ESP32-Bus-Pirate",
            tag: "v1.8",
            commit: "8a91778e25b699c59f34542d8ea8d405fa7e4020",
            envs: &[PioEnv { board: Board::Esp32S3, env: "s3-devkit", flash_mb: None }],
        },
    },
    Fun {
        id: "meshtastic",
        title: "Meshtastic (off-grid radio messages)",
        categories: &[Category::Wireless],
        boards: &[Board::Pico, Board::Pico2],
        summary: "Send short text messages without phone signal or internet. It needs a LoRa radio wired to the Pico: without one it starts but can't send or receive anything. Set your region before using the radio. Version 2.8.3.",
        parts: &["SX1262 LoRa radio with antenna (e.g. Waveshare's Pico LoRa SX1262 board: SCK GP10, MOSI GP11, MISO GP12, CS GP3, RESET GP15, DIO1 GP20, BUSY GP2)"],
        keywords: "meshtastic lora mesh radio messenger off-grid sx1262",
        source: Source::Project { by: "Meshtastic", home: "https://meshtastic.org", licence: "GPL-3.0" },
        how: How::Images(&[
            Image { board: Board::Pico, variant: "Pico (no Wi-Fi)", url: "https://github.com/meshtastic/firmware/releases/download/v2.8.3.65961e2/firmware-rp2040-2.8.3.65961e2.zip", sha256: "93af381b12546d675ffd1fc2c019572f45a8558ecdd8236b8446441e0d655c14", size: 3_139_505, kind: ImageKind::Uf2,
                inside: Some(Member { name: "firmware-pico-2.8.3.65961e2.uf2", sha256: "37a66760b397e5072581f1a84b946bb7296ae673e8aa2aa40e285319b77d8d8f", size: 1_560_064 }) },
            Image { board: Board::Pico, variant: "Pico W (with Wi-Fi)", url: "https://github.com/meshtastic/firmware/releases/download/v2.8.3.65961e2/firmware-rp2040-2.8.3.65961e2.zip", sha256: "93af381b12546d675ffd1fc2c019572f45a8558ecdd8236b8446441e0d655c14", size: 3_139_505, kind: ImageKind::Uf2,
                inside: Some(Member { name: "firmware-picow-2.8.3.65961e2.uf2", sha256: "963749093ae3da299905b60bf084eecf4401726b57efdb238ce97842c730a679", size: 2_496_512 }) },
            Image { board: Board::Pico2, variant: "Pico 2 (no Wi-Fi)", url: "https://github.com/meshtastic/firmware/releases/download/v2.8.3.65961e2/firmware-rp2350-2.8.3.65961e2.zip", sha256: "d96c93e9101f655de52a3780a07f59e1ab1713e9bcfe9c33faa8e39f589b0e8e", size: 1_956_400, kind: ImageKind::Uf2,
                inside: Some(Member { name: "firmware-pico2-2.8.3.65961e2.uf2", sha256: "ea900a4238261607968e181704dcd24c21c51cb5b6b9a1d800684c2d488c92a8", size: 1_531_392 }) },
            Image { board: Board::Pico2, variant: "Pico 2 W (with Wi-Fi)", url: "https://github.com/meshtastic/firmware/releases/download/v2.8.3.65961e2/firmware-rp2350-2.8.3.65961e2.zip", sha256: "d96c93e9101f655de52a3780a07f59e1ab1713e9bcfe9c33faa8e39f589b0e8e", size: 1_956_400, kind: ImageKind::Uf2,
                inside: Some(Member { name: "firmware-pico2w-2.8.3.65961e2.uf2", sha256: "8c70e2ff52dbe70cec4816b8d898e78b181fccef707eb9fe0783c3ae24c47961", size: 2_447_872 }) },
        ]),
    },
    Fun {
        id: "flipper-unleashed",
        title: "Unleashed firmware (community-made)",
        categories: &[Category::Hacking, Category::Tools],
        boards: &[Board::FlipperZero],
        summary: "Replaces the Flipper's firmware with Unleashed, made by volunteers, not by Flipper Devices. It adds protocols and features and unlocks radio settings. Use only frequencies and devices that are legal where you live and that you own. To go back, add the official update file (.tgz) as a file, or use qFlipper. Version unlshd-098.",
        parts: &["microSD card in the Flipper"],
        keywords: "firmware update unleashed custom community cfw",
        source: Source::Project { by: "DarkFlippers (community)", home: "https://github.com/DarkFlippers/unleashed-firmware", licence: "GPL-3.0" },
        how: How::FlipperUpdate { url: "https://github.com/DarkFlippers/unleashed-firmware/releases/download/unlshd-098/flipper-z-f7-update-unlshd-098.tgz", sha256: "b219189afcb201671502cdf0fb8ce7e2a40a81d3951caaf2997f57244605d891", size: 5_255_127 },
    },
    Fun {
        id: "flipper-unleashed-clean",
        title: "Unleashed without extra apps (community-made)",
        categories: &[Category::Hacking, Category::Tools],
        boards: &[Board::FlipperZero],
        summary: "The same Unleashed firmware in its small build, without the extra app pack. Made by volunteers, not by Flipper Devices. It unlocks radio settings. Use only frequencies and devices that are legal where you live and that you own. To go back, add the official update file (.tgz) as a file, or use qFlipper. Version unlshd-098.",
        parts: &["microSD card in the Flipper"],
        keywords: "firmware update unleashed clean small custom community cfw",
        source: Source::Project { by: "DarkFlippers (community)", home: "https://github.com/DarkFlippers/unleashed-firmware", licence: "GPL-3.0" },
        how: How::FlipperUpdate { url: "https://github.com/DarkFlippers/unleashed-firmware/releases/download/unlshd-098/flipper-z-f7-update-unlshd-098c.tgz", sha256: "55de4a02fa2c114a2e0504381e84c24565b52687d5ba1bdce406c021c731fff7", size: 3_118_411 },
    },
    Fun {
        id: "flipper-momentum",
        title: "Momentum firmware (community-made)",
        categories: &[Category::Hacking, Category::Tools],
        boards: &[Board::FlipperZero],
        summary: "Replaces the Flipper's firmware with Momentum, made by volunteers, not by Flipper Devices. It adds themes, settings and apps and unlocks radio settings. Some bundled apps can disrupt other people's devices (such as Bluetooth spam): don't. Use only frequencies and devices that are legal where you live and that you own. To go back, add the official update file (.tgz) as a file, or use qFlipper. Version mntm-012.",
        parts: &["microSD card in the Flipper"],
        keywords: "firmware update momentum custom community cfw",
        source: Source::Project { by: "Next-Flip (community)", home: "https://github.com/Next-Flip/Momentum-Firmware", licence: "GPL-3.0" },
        how: How::FlipperUpdate { url: "https://github.com/Next-Flip/Momentum-Firmware/releases/download/mntm-012/flipper-z-f7-update-mntm-012.tgz", sha256: "1d9e1e600c8680172ff6f6913ca0b12484e7d45adbc72a66552e534784c8c1a7", size: 11_956_816 },
    },
    Fun {
        id: "flipper-official",
        title: "Official firmware: go back to stock or repair",
        categories: &[Category::Tools],
        boards: &[Board::FlipperZero],
        summary: "The firmware from Flipper Devices itself, version 1.5.1: use it to go back from a custom firmware or to repair a Flipper that misbehaves. Checked download from Flipper's own update server; needs a microSD card in the Flipper. If the Flipper won't start at all, use qFlipper's Repair instead.",
        parts: &[],
        keywords: "firmware official stock original restore repair recover downgrade",
        source: Source::Project { by: "Flipper Devices", home: "https://flipperzero.one/update", licence: "GPL-3.0" },
        how: How::FlipperUpdate { url: "https://update.flipperzero.one/builds/firmware/1.5.1/flipper-z-f7-update-1.5.1.tgz", sha256: "44d0045d0bfb83c359bb7910c639b869856997bdcda62f4276bde0cb0653fa52", size: 2_197_578 },
    },
    Fun {
        id: "flipper-other-systems",
        title: "Other software and operating systems",
        categories: &[Category::Hacking, Category::Tools],
        boards: &[Board::FlipperZero],
        summary: "The Flipper's chip (STM32WB55) is a small microcontroller: it can't run Linux, Android or any full operating system. \"Jailbroken\" Flippers run the community firmwares in this list. Extra software comes as apps (.fap files), from the official app catalogue (lab.flipper.net/apps) or a firmware's app pack. Another system can run beside it on a board plugged into the top pins, such as a Raspberry Pi or an ESP32 module like the official Wi-Fi devboard.",
        parts: &[],
        keywords: "operating system linux android os jailbreak jailbroken apps fap gpio devboard raspberry esp32",
        source: Source::BuiltIn,
        how: How::Info,
    },
];

/// arduino-cli board name for a sketch.
#[must_use]
pub fn fqbn(board: Board, wifi: bool) -> Option<&'static str> {
    Some(match board {
        Board::Esp32 => "esp32:esp32:esp32",
        Board::Esp32S3 => "esp32:esp32:esp32s3",
        Board::Esp32C3 => "esp32:esp32:esp32c3",
        Board::Esp32C6 => "esp32:esp32:esp32c6",
        Board::Esp32C5 => "esp32:esp32:esp32c5",
        Board::Pico if wifi => "rp2040:rp2040:rpipicow",
        Board::Pico2 if wifi => "rp2040:rp2040:rpipico2w",
        Board::Pico => "rp2040:rp2040:rpipico",
        Board::Pico2 => "rp2040:rp2040:rpipico2",
        Board::Uno => "arduino:avr:uno",
        Board::FlipperZero => return None,
    })
}

/// The arduino-cli board name for a sketch, with the board settings it asks for in its
/// `board-options.txt` (PSRAM, USB mode). The overnight test reads the same file.
#[must_use]
pub fn sketch_fqbn<'a>(board: Board, wifi: bool, files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let base = fqbn(board, wifi)?;
    let options = files.into_iter().find(|(path, _)| path.ends_with("/board-options.txt")).map(|(_, body)| body.trim());
    Some(match options {
        Some(o) if !o.is_empty() => format!("{base}:{o}"),
        _ => base.to_string(),
    })
}

/// Every entry: the built-in ones, then the owner's own.
pub fn all() -> impl Iterator<Item = &'static Fun> {
    FUN.iter().chain(crate::owner::OWN.iter())
}

#[must_use]
pub fn find(id: &str) -> Option<&'static Fun> {
    all().find(|f| f.id == id)
}

/// Everything for one board.
pub fn for_board(board: Board) -> impl Iterator<Item = &'static Fun> {
    all().filter(move |f| f.boards.contains(&board))
}

/// Search the catalogue. With `board`, only entries for that board; without, every board.
/// Every word must match somewhere (title, summary, keywords, category, parts or board name).
/// Title matches rank first. An empty query lists everything.
#[must_use]
pub fn search(board: Option<Board>, query: &str, category: Option<Category>) -> Vec<&'static Fun> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(u32, &'static Fun)> = all()
        .filter(|f| board.is_none_or(|b| f.boards.contains(&b)))
        .filter(|f| category.is_none_or(|c| f.categories.contains(&c)))
        .filter_map(|f| {
            let title = f.title.to_lowercase();
            let rest = format!(
                "{} {} {} {} {}",
                f.summary.to_lowercase(),
                f.keywords,
                f.categories.iter().map(|c| c.name().to_lowercase()).collect::<Vec<_>>().join(" "),
                f.parts.join(" ").to_lowercase(),
                f.boards.iter().map(|b| b.name().to_lowercase()).collect::<Vec<_>>().join(" ")
            );
            let mut score = 0;
            for w in &words {
                if title.contains(w.as_str()) {
                    score += 3;
                } else if rest.contains(w.as_str()) {
                    score += 1;
                } else {
                    return None;
                }
            }
            Some((score, f))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.title.cmp(b.1.title)));
    hits.into_iter().map(|(_, f)| f).collect()
}

/// "Which board do I need?": the boards an entry runs on, as names.
#[must_use]
pub fn board_names(f: &Fun) -> String {
    f.boards.iter().map(|b| b.name()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_every_board_has_something() {
        let mut seen = HashSet::new();
        for f in all() {
            assert!(seen.insert(f.id), "duplicate {}", f.id);
            assert!(!f.boards.is_empty() && !f.categories.is_empty(), "{}", f.id);
        }
        for b in Board::ALL {
            assert!(for_board(b).count() >= 2, "{b:?} has too few projects");
        }
    }

    #[test]
    fn sketches_are_named_after_their_folder_and_have_a_board_name() {
        for f in all() {
            if let How::Sketch { name, files, wifi, .. } = f.how {
                assert_eq!(files[0].path, format!("{name}/{name}.ino"));
                assert!(files.iter().all(|s| s.path.starts_with(&format!("{name}/")) && !s.body.trim().is_empty()));
                for b in f.boards {
                    assert!(fqbn(*b, wifi).is_some(), "{} on {b:?}", f.id);
                }
            }
        }
    }

    /// The projects' own download places.
    fn known_host(url: &str) -> bool {
        [
            "https://adafruit-circuit-python.s3.amazonaws.com/bin/",
            "https://github.com/raspberrypi/debugprobe/releases/download/",
            "https://github.com/OpenStickCommunity/GP2040-CE/releases/download/",
            "https://github.com/meshtastic/firmware/releases/download/",
            "https://github.com/DarkFlippers/unleashed-firmware/releases/download/",
            "https://update.flipperzero.one/builds/firmware/",
            "https://github.com/Next-Flip/Momentum-Firmware/releases/download/",
        ]
        .iter()
        .any(|p| url.starts_with(p))
    }

    #[test]
    fn downloads_are_pinned_and_cover_every_listed_board() {
        for f in all() {
            match f.how {
                How::Images(imgs) => {
                    for i in imgs {
                        assert!(known_host(i.url), "{}", i.url);
                        assert_eq!(i.inside.is_some(), i.url.ends_with(".zip"), "{}", i.url);
                        if let Some(m) = i.inside {
                            assert!(m.size > 0 && m.sha256.len() == 64 && m.sha256.chars().all(|c| c.is_ascii_hexdigit()), "{}", m.name);
                            assert!(crate::install::safe_name(m.name) == m.name && m.name.ends_with(".uf2"), "{}", m.name);
                        }
                        assert_eq!(i.sha256.len(), 64, "{}", i.url);
                        assert!(i.sha256.chars().all(|c| c.is_ascii_hexdigit()));
                        assert!(i.url.starts_with("https://") && i.size > 0);
                        assert!(f.boards.contains(&i.board), "{} lists an image for a board it doesn't name", f.id);
                        let want = if matches!(i.board, Board::Pico | Board::Pico2) { ImageKind::Uf2 } else { ImageKind::EspFull };
                        assert_eq!(i.kind, want, "{}", i.url);
                    }
                    for b in f.boards {
                        assert!(imgs.iter().any(|i| i.board == *b), "{} has no image for {b:?}", f.id);
                    }
                }
                How::FlipperUpdate { url, sha256, size } => {
                    assert!(known_host(url) && url.ends_with(".tgz") && size > 0, "{url}");
                    assert!(sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit()), "{url}");
                    assert_eq!(f.boards, [Board::FlipperZero]);
                    assert!(f.title.contains("community-made") || f.id == "flipper-official", "{}", f.title);
                }
                How::Source { repo, commit, envs, .. } => {
                    assert!(repo.starts_with("https://github.com/") && commit.len() == 40);
                    for b in f.boards {
                        assert!(envs.iter().any(|e| e.board == *b), "{} has no build for {b:?}", f.id);
                    }
                }
                _ => {}
            }
            assert!(!matches!(f.source, Source::Project { .. }) || !matches!(f.how, How::Sketch { .. }));
        }
    }

    #[test]
    fn a_board_only_sees_its_own_projects() {
        for f in search(Some(Board::Pico), "", None) {
            assert!(f.boards.contains(&Board::Pico), "{}", f.id);
        }
        assert!(search(Some(Board::Uno), "snake", None).iter().any(|f| f.id == "uno-snake"));
        assert!(search(Some(Board::Pico), "snake", None).is_empty());
    }

    #[test]
    fn searching_every_board_tells_you_which_board_you_need() {
        let r = search(None, "led strip", None);
        assert_eq!(r[0].id, "wled");
        assert!(board_names(r[0]).contains("ESP32"));
        let r = search(None, "game controller", None);
        assert_eq!(r[0].id, "gp2040-ce");
        assert_eq!(board_names(r[0]), Board::Pico.name());
    }

    #[test]
    fn title_matches_rank_first_and_all_words_must_match() {
        let r = search(None, "reaction", None);
        assert!(r.len() >= 3);
        assert!(r.iter().all(|f| f.title.to_lowercase().contains("reaction")));
        assert!(search(None, "reaction zebra", None).is_empty());
        assert!(search(None, "", Some(Category::Python)).iter().all(|f| f.categories.contains(&Category::Python)));
    }

    #[test]
    fn s3_only_sketches_carry_their_board_settings_and_show_only_for_the_s3() {
        let mut seen = 0;
        for f in all() {
            let How::Sketch { files, .. } = f.how else { continue };
            let pairs = || files.iter().map(|s| (s.path, s.body));
            if files.iter().any(|s| s.path.ends_with("/board-options.txt")) {
                seen += 1;
                assert_eq!(f.boards, [Board::Esp32S3], "{}", f.id);
                let fqbn = sketch_fqbn(Board::Esp32S3, false, pairs()).unwrap();
                assert!(fqbn.starts_with("esp32:esp32:esp32s3:CDCOnBoot=cdc") || fqbn.contains("USBMode=default"), "{fqbn}");
            } else if f.boards.contains(&Board::Esp32S3) {
                assert_eq!(sketch_fqbn(Board::Esp32S3, false, pairs()).as_deref(), Some("esp32:esp32:esp32s3"), "{}", f.id);
            }
        }
        assert!(seen >= 10);
        assert!(!for_board(Board::Esp32).any(|f| f.id.starts_with("s3-")));
    }

    #[test]
    fn pico_w_choice_is_asked_only_where_it_matters() {
        let cp = find("circuitpython").unwrap();
        assert_eq!(cp.variants(Board::Pico).len(), 2);
        assert!(cp.variants(Board::Pico2).is_empty());
        assert!(!find("flipper-songs").unwrap().replaces_program());
        assert!(cp.replaces_program());
    }
}
