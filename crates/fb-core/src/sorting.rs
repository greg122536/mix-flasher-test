//! Automatic sorting for every list in the app: anything added later (a project found online,
//! a file, one of your repositories, a new system) is put in the right category and in order
//! without anyone arranging it by hand.
//!
//! - Category: the one an entry states; otherwise guessed from its name, description and tags by
//!   keyword scores (the category with the most matching words wins; a name match counts double).
//! - Order inside a category: by name, ignoring case, with numbers compared as numbers
//!   ("Pico 2" before "Pico 10").
//! - Order of categories: a fixed order for the known ones, then any others by name.

use crate::catalog::Category;
use std::cmp::Ordering;

/// Words that point to each kind of project.
const WORDS: &[(Category, &[&str])] = &[
    (Category::Games, &["game", "games", "snake", "tetris", "pong", "simon", "dice", "reaction", "quiz", "maze", "arcade", "play", "player", "score", "chess", "breakout", "flappy", "dino"]),
    (Category::Lights, &["led", "leds", "light", "lights", "lamp", "neopixel", "ws2812", "ws2812b", "rgb", "strip", "wled", "matrix", "glow", "blink", "christmas", "fastled", "night-light"]),
    (Category::Sound, &["sound", "music", "song", "songs", "buzzer", "piano", "theremin", "audio", "speaker", "tone", "melody", "synth", "midi", "radio", "fmf", "beep"]),
    (Category::Sensors, &["sensor", "sensors", "temperature", "humidity", "weather", "distance", "ultrasonic", "dht", "bme280", "thermometer", "motion", "pir", "gas", "air", "soil", "light-sensor", "accelerometer", "gps", "heart"]),
    (Category::Wireless, &["wifi", "wi-fi", "bluetooth", "ble", "lora", "meshtastic", "mqtt", "network", "web", "server", "esp-now", "espnow", "remote", "ir", "infrared", "nfc", "rfid", "zigbee", "matter", "notifier", "chat", "home-assistant"]),
    (Category::Hacking, &["hacking", "hacker", "pentest", "security", "sniffer", "ctf", "flipper", "marauder", "jtag", "swd", "uart", "reverse", "scanner"]),
    (Category::Python, &["micropython", "circuitpython", "python", ".py"]),
    (Category::Tools, &["tool", "tools", "clock", "timer", "display", "oled", "keyboard", "macro", "mouse", "debug", "logger", "monitor", "button", "switch", "lock", "servo", "motor", "badapple", "bootloader", "firmware", "test"]),
];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '.')).filter(|w| !w.is_empty()).map(|w| w.trim_matches('.').to_string()).collect()
}

/// The best category for something with this name and description (and tags).
#[must_use]
pub fn guess(name: &str, description: &str, tags: &[String]) -> Category {
    let name_w = words(&name.replace(['_', '/', '-'], " "));
    let mut rest = words(description);
    for t in tags {
        rest.extend(words(t));
    }
    let mut best = (Category::Tools, 0u32);
    for (cat, list) in WORDS {
        let score: u32 = name_w.iter().filter(|w| list.contains(&w.as_str())).count() as u32 * 2 + rest.iter().filter(|w| list.contains(&w.as_str())).count() as u32;
        // Ties keep the earlier category in WORDS, so the result never depends on luck.
        if score > best.1 {
            best = (*cat, score);
        }
    }
    best.0
}

/// Compares names the way people expect: case ignored, numbers by value.
#[must_use]
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    n.push(c);
                    x.next();
                }
                let mut m = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    m.push(d);
                    y.next();
                }
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Groups `items` by `group` (in the order of `known`, then other groups by name) and sorts
/// each group by `name`.
pub fn group<T, G: PartialEq + Clone>(items: Vec<T>, known: &[G], label: impl Fn(&G) -> String, group: impl Fn(&T) -> G, name: impl Fn(&T) -> String) -> Vec<(G, Vec<T>)> {
    let mut out: Vec<(G, Vec<T>)> = Vec::new();
    for it in items {
        let g = group(&it);
        match out.iter_mut().find(|(x, _)| *x == g) {
            Some((_, v)) => v.push(it),
            None => out.push((g, vec![it])),
        }
    }
    for (_, v) in &mut out {
        v.sort_by(|a, b| natural_cmp(&name(a), &name(b)));
    }
    out.sort_by(|(a, _), (b, _)| {
        let pa = known.iter().position(|k| k == a).unwrap_or(usize::MAX);
        let pb = known.iter().position(|k| k == b).unwrap_or(usize::MAX);
        pa.cmp(&pb).then_with(|| natural_cmp(&label(a), &label(b)))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_things_land_in_the_right_category() {
        assert_eq!(guess("snake-game", "Snake on an 8x8 LED matrix", &[]), Category::Games);
        assert_eq!(guess("led-strip-fx", "Effects for WS2812B strips", &[]), Category::Lights);
        assert_eq!(guess("pico-synth", "A tiny MIDI synth with a buzzer", &[]), Category::Sound);
        assert_eq!(guess("weather-station", "BME280 temperature and humidity", &[]), Category::Sensors);
        assert_eq!(guess("esp32-notifier", "Shows chat messages", &["mqtt".into()]), Category::Wireless);
        assert_eq!(guess("hello", "MicroPython examples", &[]), Category::Python);
        assert_eq!(guess("thing", "", &[]), Category::Tools, "nothing to go on: Tools");
    }

    #[test]
    fn names_sort_like_people_expect() {
        let mut v = vec!["Pico 10", "pico 2", "ESP32-S3", "esp32", "Arduino"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Arduino", "esp32", "ESP32-S3", "pico 2", "Pico 10"]);
        assert_eq!(natural_cmp("a", "a"), Ordering::Equal);
    }

    #[test]
    fn groups_come_out_in_order_and_sorted() {
        let items = vec![("zap", "b"), ("Apple", "a"), ("moon", "c"), ("ball", "b")];
        let g = group(items, &["a", "b"], |s| (*s).to_string(), |i| i.1, |i| i.0.to_string());
        assert_eq!(g.iter().map(|(k, _)| *k).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(g[1].1.iter().map(|i| i.0).collect::<Vec<_>>(), ["ball", "zap"]);
    }
}
