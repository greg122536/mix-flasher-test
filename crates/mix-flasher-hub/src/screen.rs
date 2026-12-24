//! The Linux framebuffer: which one the little screen is, and writing the picture to it.

use fb_core::render::Canvas;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// What the screen is like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub w: usize,
    pub h: usize,
    /// 16 (RGB565) or 32 (XRGB8888).
    pub bits: u32,
    /// Bytes from the start of one row to the next.
    pub stride: usize,
}

impl Geometry {
    /// From the texts of /sys/class/graphics/fbN/virtual_size ("480,320"), bits_per_pixel and
    /// stride (which may be missing).
    pub fn parse(virtual_size: &str, bits: &str, stride: Option<&str>) -> Result<Geometry, String> {
        let (w, h) = virtual_size.trim().split_once(',').ok_or("the screen size isn't readable")?;
        let w: usize = w.trim().parse().map_err(|_| "the screen width isn't a number")?;
        let h: usize = h.trim().parse().map_err(|_| "the screen height isn't a number")?;
        let bits: u32 = bits.trim().parse().map_err(|_| "bits per pixel isn't a number")?;
        Geometry::new(w, h, bits, stride.and_then(|s| s.trim().parse().ok()))
    }

    pub fn new(w: usize, h: usize, bits: u32, stride: Option<usize>) -> Result<Geometry, String> {
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
            return Err(format!("a {w}x{h} screen isn't supported"));
        }
        if bits != 16 && bits != 32 {
            return Err(format!("{bits} bits per pixel isn't supported (16 or 32 are)"));
        }
        let row = w * (bits as usize / 8);
        Ok(Geometry { w, h, bits, stride: stride.filter(|s| (row..=row + 4096).contains(s)).unwrap_or(row) })
    }

    /// The size to draw at: the 480x320 the screen is made for, turned if the screen is upright.
    pub fn canvas_size(&self) -> (usize, usize) {
        if self.h > self.w {
            (320, 480)
        } else {
            (480, 320)
        }
    }
}

pub fn rgb565(p: u32) -> u16 {
    let (r, g, b) = ((p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF);
    #[allow(clippy::cast_possible_truncation)]
    let v = (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16;
    v
}

/// The picture as the screen's own bytes, stretched (nearest pixel) if the sizes differ.
pub fn convert(cv: &Canvas, g: Geometry, out: &mut Vec<u8>) {
    out.clear();
    out.resize(g.stride * g.h, 0);
    for (y, row) in out.chunks_exact_mut(g.stride).enumerate() {
        let sy = y * cv.h / g.h;
        let src = &cv.px[sy * cv.w..(sy + 1) * cv.w];
        if g.bits == 16 {
            for (x, o) in row.as_chunks_mut::<2>().0.iter_mut().take(g.w).enumerate() {
                o.copy_from_slice(&rgb565(src[x * cv.w / g.w]).to_le_bytes());
            }
        } else {
            for (x, o) in row.as_chunks_mut::<4>().0.iter_mut().take(g.w).enumerate() {
                o.copy_from_slice(&src[x * cv.w / g.w].to_le_bytes());
            }
        }
    }
}

/// Which framebuffer to use, given each one's number and driver name: a small SPI screen's driver
/// if one is there, else fb1 (where these screens usually appear beside HDMI), else fb0.
pub fn choose(found: &[(u32, String)]) -> Option<u32> {
    let spi = |name: &str| ["ili9", "hx8357", "waveshare", "piscreen", "mipi-dbi"].iter().any(|s| name.to_ascii_lowercase().contains(s));
    found
        .iter()
        .find(|(_, name)| spi(name))
        .or_else(|| found.iter().find(|(n, _)| *n == 1))
        .or_else(|| found.iter().find(|(n, _)| *n == 0))
        .map(|(n, _)| *n)
}

fn sys(n: &str, what: &str) -> Option<String> {
    fs::read_to_string(Path::new("/sys/class/graphics").join(n).join(what)).ok()
}

pub struct Screen {
    file: fs::File,
    pub geometry: Geometry,
    pub path: PathBuf,
    next: Vec<u8>,
    shown: Vec<u8>,
}

impl Screen {
    pub fn open(path: Option<&Path>, size: Option<(usize, usize)>, bits: Option<u32>) -> Result<Screen, String> {
        let path = match path {
            Some(p) => p.to_path_buf(),
            None => {
                let found: Vec<(u32, String)> = (0..8).filter(|n| Path::new(&format!("/dev/fb{n}")).exists()).map(|n| (n, sys(&format!("fb{n}"), "name").unwrap_or_default())).collect();
                let n = choose(&found).ok_or("No screen found (/dev/fb0 or /dev/fb1). Is the display driver turned on? See the README.")?;
                PathBuf::from(format!("/dev/fb{n}"))
            }
        };
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let geometry = match (size, bits) {
            (Some((w, h)), Some(bits)) => Geometry::new(w, h, bits, None)?,
            _ => {
                let read = |what: &str| sys(name, what).ok_or_else(|| format!("Can't read the {what} of {}. Set size and bits in the settings file.", path.display()));
                let vs = match size {
                    Some((w, h)) => format!("{w},{h}"),
                    None => read("virtual_size")?,
                };
                let b = match bits {
                    Some(b) => b.to_string(),
                    None => read("bits_per_pixel")?,
                };
                Geometry::parse(&vs, &b, sys(name, "stride").as_deref())?
            }
        };
        let file = fs::OpenOptions::new().write(true).open(&path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
        Ok(Screen { file, geometry, path, next: Vec::new(), shown: Vec::new() })
    }

    /// Writes the picture, unless it's the same as last time (`force`: write it anyway, in case
    /// something else drew over it).
    pub fn show(&mut self, cv: &Canvas, force: bool) -> std::io::Result<()> {
        convert(cv, self.geometry, &mut self.next);
        if !force && self.next == self.shown {
            return Ok(());
        }
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&self.next)?;
        std::mem::swap(&mut self.next, &mut self.shown);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_become_rgb565() {
        assert_eq!(rgb565(0xFF00_0000), 0);
        assert_eq!(rgb565(0xFFFF_FFFF), 0xFFFF);
        assert_eq!(rgb565(0xFFFF_0000), 0xF800);
        assert_eq!(rgb565(0xFF00_FF00), 0x07E0);
        assert_eq!(rgb565(0xFF00_00FF), 0x001F);
    }

    #[test]
    fn pictures_are_converted_for_16_and_32_bit_screens() {
        let mut cv = Canvas::new(2, 2);
        cv.px = vec![0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF, 0xFFFF_FFFF];
        let mut out = Vec::new();
        convert(&cv, Geometry::new(2, 2, 16, Some(6)).unwrap(), &mut out);
        assert_eq!(out, [0x00, 0xF8, 0xE0, 0x07, 0, 0, 0x1F, 0x00, 0xFF, 0xFF, 0, 0]);
        convert(&cv, Geometry::new(2, 2, 32, None).unwrap(), &mut out);
        assert_eq!(&out[..8], &[0, 0, 0xFF, 0xFF, 0, 0xFF, 0, 0xFF]);
        convert(&cv, Geometry::new(4, 4, 16, None).unwrap(), &mut out);
        assert_eq!(out.len(), 32);
        assert_eq!(&out[..8], &[0x00, 0xF8, 0x00, 0xF8, 0xE0, 0x07, 0xE0, 0x07]);
    }

    #[test]
    fn the_screen_description_is_read_and_checked() {
        assert_eq!(Geometry::parse("480,320\n", "16\n", Some("960\n")).unwrap(), Geometry { w: 480, h: 320, bits: 16, stride: 960 });
        assert_eq!(Geometry::parse("320,480", "32", None).unwrap().canvas_size(), (320, 480));
        assert_eq!(Geometry::parse("480,320", "16", Some("7")).unwrap().stride, 960);
        for (s, b) in [("480", "16"), ("0,320", "16"), ("99999,99999", "16"), ("480,320", "24")] {
            assert!(Geometry::parse(s, b, None).is_err(), "{s} {b}");
        }
    }

    #[test]
    fn the_little_screen_is_preferred() {
        let f = |v: &[(u32, &str)]| choose(&v.iter().map(|(n, s)| (*n, (*s).to_string())).collect::<Vec<_>>());
        assert_eq!(f(&[(0, "vc4drmfb"), (1, "fb_ili9486")]), Some(1));
        assert_eq!(f(&[(0, "ili9486drmfb"), (1, "vc4drmfb")]), Some(0));
        assert_eq!(f(&[(0, "a"), (1, "b")]), Some(1));
        assert_eq!(f(&[(0, "a")]), Some(0));
        assert_eq!(f(&[]), None);
    }
}
