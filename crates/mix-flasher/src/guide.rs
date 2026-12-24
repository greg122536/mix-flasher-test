//! "How to build it": the dialog with the parts, the wiring picture and the steps.
//!
//! The picture is drawn here from the data in `fb_core::wiring`; nothing is downloaded.

use adw::prelude::*;
use fb_core::catalog::Fun;
use fb_core::connect::Board;
use fb_core::wiring::{self, Color, Guide, Layout, Start};
use gtk::{cairo, gdk, glib};
use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const BOARD_X: f64 = 24.0;
const BOARD_W: f64 = 170.0;
const PART_W: f64 = 390.0;
const ROW: f64 = 30.0;
const HEAD: f64 = 28.0;
const GAP: f64 = 14.0;
const CHANNEL: f64 = 13.0;
const TOP: f64 = 58.0;

struct PartBox {
    name: String,
    y: f64,
    /// (leg, note, y of the wire's end)
    rows: Vec<(String, String, f64)>,
}

impl PartBox {
    fn height(&self) -> f64 {
        HEAD + ROW * self.rows.len().max(1) as f64 + 6.0
    }
}

/// Where everything goes, in picture units (scaled to fit when drawn).
struct Picture {
    title: String,
    width: f64,
    height: f64,
    part_x: f64,
    parts: Vec<PartBox>,
    /// (label, y)
    pins: Vec<(String, f64)>,
    /// (start x, start y, channel x, end y, colour)
    wires: Vec<(f64, f64, f64, f64, Color)>,
    board_name: &'static str,
}

fn arrange(f: &Fun, board: Board, g: &Guide, layout: &Layout) -> Picture {
    // Parts and their legs, in the order the wires mention them.
    let mut legs: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    let mut add = |part: &'static str, pin: &'static str, note: &'static str| {
        let i = legs.iter().position(|(p, _)| *p == part).unwrap_or_else(|| {
            legs.push((part, Vec::new()));
            legs.len() - 1
        });
        match legs[i].1.iter_mut().find(|(l, _)| *l == pin) {
            Some(row) if row.1.is_empty() => row.1 = note,
            Some(_) => {}
            None => legs[i].1.push((pin, note)),
        }
    };
    for w in layout.wires {
        if let Start::Part(part, pin) = w.from {
            add(part, pin, "");
        }
        add(w.part, w.pin, w.note);
    }
    if layout.wires.is_empty() {
        legs = g.parts.iter().map(|p| (*p, Vec::new())).collect();
    }
    let channels = layout.wires.len().max(3) as f64;
    let part_x = BOARD_X + BOARD_W + 40.0 + channels * CHANNEL;
    let mut y = TOP;
    let parts: Vec<PartBox> = legs
        .into_iter()
        .map(|(name, rows)| {
            let rows = rows.iter().enumerate().map(|(i, (l, n))| ((*l).to_string(), (*n).to_string(), y + HEAD + ROW * i as f64 + ROW / 2.0)).collect();
            let b = PartBox { name: name.to_string(), y, rows };
            y += b.height() + GAP;
            b
        })
        .collect();
    let row_y = |part: &str, pin: &str| parts.iter().find(|p| p.name == part).and_then(|p| p.rows.iter().find(|r| r.0 == pin)).map_or(TOP, |r| r.2);

    // Board pins down its right edge, each near the first thing it goes to.
    let mut pins: Vec<(String, f64)> = Vec::new();
    for w in layout.wires {
        if let Start::Board(p) = w.from {
            if !pins.iter().any(|(l, _)| l == p) {
                let want = row_y(w.part, w.pin) - 7.0;
                let at = pins.last().map_or(TOP + 50.0, |(_, y)| (y + 24.0).max(want));
                pins.push((p.to_string(), at));
            }
        }
    }
    let mut ends: Vec<(f64, f64, f64, Color)> = layout
        .wires
        .iter()
        .map(|w| {
            let (x, y) = match w.from {
                Start::Board(p) => (BOARD_X + BOARD_W, pins.iter().find(|(l, _)| l == p).map_or(TOP, |(_, y)| *y)),
                Start::Part(part, pin) => (part_x, row_y(part, pin)),
            };
            (x, y, row_y(w.part, w.pin), w.color)
        })
        .collect();
    // Lower destinations turn down nearer the board, which keeps most wires from crossing.
    ends.sort_by(|a, b| a.2.total_cmp(&b.2));
    let n = ends.len();
    let wires = ends.into_iter().enumerate().map(|(i, (x, y, to, c))| (x, y, part_x - 20.0 - CHANNEL * (i.min(n)) as f64, to, c)).collect();
    let bottom = pins.last().map_or(0.0, |(_, y)| *y + 30.0).max(y).max(TOP + 160.0);
    Picture { title: format!("{} \u{2014} {}", f.title, board.name()), width: part_x + PART_W + 24.0, height: bottom + 34.0, part_x, parts, pins, wires, board_name: board.name() }
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    cr.close_path();
}

fn text(cr: &cairo::Context, x: f64, y: f64, size: f64, bold: bool, grey: f64, s: &str) -> f64 {
    cr.select_font_face("Sans", cairo::FontSlant::Normal, if bold { cairo::FontWeight::Bold } else { cairo::FontWeight::Normal });
    cr.set_font_size(size);
    cr.set_source_rgb(grey, grey, grey);
    cr.move_to(x, y);
    let _ = cr.show_text(s);
    cr.text_extents(s).map_or(0.0, |e| e.x_advance())
}

fn paint(cr: &cairo::Context, p: &Picture) {
    cr.set_source_rgb(0.11, 0.115, 0.13);
    let _ = cr.paint();
    text(cr, BOARD_X, 30.0, 18.0, true, 0.97, &p.title);

    // The board.
    rounded(cr, BOARD_X, TOP, BOARD_W, p.height - TOP - 34.0, 12.0);
    cr.set_source_rgb(0.08, 0.27, 0.25);
    let _ = cr.fill_preserve();
    cr.set_source_rgb(0.35, 0.75, 0.68);
    cr.set_line_width(2.0);
    let _ = cr.stroke();
    // Long names go on two lines, so they stay inside the board.
    let (name, more) = p.board_name.split_once(" (").map_or((p.board_name, None), |(a, b)| (a, Some(b.trim_end_matches(')'))));
    text(cr, BOARD_X + 12.0, TOP + 20.0, 13.0, true, 1.0, name);
    if let Some(more) = more {
        text(cr, BOARD_X + 12.0, TOP + 35.0, 10.0, false, 0.85, more);
    }

    for part in &p.parts {
        rounded(cr, p.part_x, part.y, PART_W, part.height(), 10.0);
        cr.set_source_rgb(0.21, 0.22, 0.27);
        let _ = cr.fill_preserve();
        cr.set_source_rgb(0.55, 0.58, 0.68);
        cr.set_line_width(1.5);
        let _ = cr.stroke();
        text(cr, p.part_x + 14.0, part.y + 19.0, 14.0, true, 1.0, &part.name);
    }

    for &(x, y, cx, to, color) in &p.wires {
        let dark = matches!(color, Color::Black | Color::Brown | Color::Blue);
        // An edge round every wire, light round dark ones, so black shows on the dark page.
        for (width, rgb) in [(6.5, if dark { (0.82, 0.82, 0.85) } else { (0.02, 0.02, 0.03) }), (3.5, color.rgb())] {
            cr.set_source_rgb(rgb.0, rgb.1, rgb.2);
            cr.set_line_width(width);
            cr.set_line_join(cairo::LineJoin::Round);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.move_to(x, y);
            cr.line_to(cx, y);
            cr.line_to(cx, to);
            cr.line_to(p.part_x, to);
            let _ = cr.stroke();
        }
        for (px, py) in [(x, y), (p.part_x, to)] {
            cr.arc(px, py, 4.5, 0.0, std::f64::consts::TAU);
            cr.set_source_rgb(0.95, 0.85, 0.45);
            let _ = cr.fill();
        }
    }

    for part in &p.parts {
        for (leg, note, y) in &part.rows {
            let used = text(cr, p.part_x + 14.0, y + 4.0, 13.0, false, 0.95, leg);
            if !note.is_empty() {
                text(cr, p.part_x + 24.0 + used, y + 4.0, 11.0, false, 0.68, note);
            }
        }
    }
    for (label, y) in &p.pins {
        let label = wiring::pin_text(label);
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(13.0);
        let w = cr.text_extents(&label).map_or(30.0, |e| e.x_advance());
        text(cr, BOARD_X + BOARD_W - 12.0 - w, y + 4.5, 13.0, true, 1.0, &label);
    }
    text(cr, BOARD_X, p.height - 12.0, 12.0, false, 0.75, "Unplug the board before wiring. Colours are suggestions: any wire works.");
}

/// The picture as a PNG, twice the size for printing.
fn png(p: &Picture) -> Result<glib::Bytes, String> {
    let oops = |e: &dyn std::fmt::Display| format!("Couldn\u{2019}t draw the picture: {e}");
    let (w, h) = ((p.width * 2.0).ceil() as i32, (p.height * 2.0).ceil() as i32);
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).map_err(|e| oops(&e))?;
    {
        let cr = cairo::Context::new(&surface).map_err(|e| oops(&e))?;
        cr.scale(2.0, 2.0);
        paint(&cr, p);
    }
    let stride = surface.stride() as usize;
    let data = glib::Bytes::from_owned(surface.data().map_err(|e| oops(&e))?.to_vec());
    Ok(gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8a8Premultiplied, &data, stride).save_to_png_bytes())
}

/// Writes a new file (never over an existing one, never through a link).
fn save_new(folder: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("Couldn\u{2019}t make {}: {e}", folder.display()))?;
    for n in 1..1000 {
        let file = folder.join(if n == 1 { format!("{name}.png") } else { format!("{name}-{n}.png") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(mut f) => return f.write_all(bytes).map(|()| file.clone()).map_err(|e| format!("Couldn\u{2019}t save {}: {e}", file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Couldn\u{2019}t save {}: {e}", file.display())),
        }
    }
    Err("There are too many saved copies of this picture already.".into())
}

fn pictures_folder() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Pictures).unwrap_or_else(|| glib::home_dir().join("Pictures"))
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).wrap(true).selectable(false).build()
}

fn title(text: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class("title-3");
    l
}

/// Numbered or dotted lines, wrapped under their mark.
fn listing(items: impl Iterator<Item = String>, numbered: bool) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for (i, s) in items.enumerate() {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let mark = gtk::Label::builder().label(if numbered { format!("{}.", i + 1) } else { "\u{2022}".into() }).valign(gtk::Align::Start).width_chars(3).xalign(1.0).build();
        row.append(&mark);
        row.append(&label(&s));
        b.append(&row);
    }
    b
}

fn wire_text(w: &wiring::Wire) -> String {
    let from = match w.from {
        Start::Board(p) => format!("Board {}", wiring::pin_text(p)),
        Start::Part(part, pin) => format!("{part}, {pin}"),
    };
    let note = if w.note.is_empty() { String::new() } else { format!(", {}", w.note) };
    format!("{from} \u{2192} {}, {}: {} wire{note}", w.part, w.pin, w.color.name())
}

/// The part of the dialog that changes with the board: picture, save button and wire list.
fn board_part(f: &'static Fun, g: &'static Guide, board: Board) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let Some(layout) = g.layout(board) else {
        b.append(&label(&format!("There's no wiring picture for the {} yet.", board.name())));
        return b;
    };
    let picture = Rc::new(arrange(f, board, g, layout));
    let area = gtk::DrawingArea::builder().hexpand(true).content_width(320).content_height(400).build();
    {
        let p = picture.clone();
        area.set_draw_func(move |_, cr, w, _| {
            let scale = f64::from(w) / p.width;
            cr.scale(scale, scale);
            paint(cr, &p);
        });
    }
    {
        // Keep the picture's shape whatever width it gets.
        let (p, last) = (picture.clone(), Cell::new(0));
        area.connect_resize(move |a, w, _| {
            if last.replace(w) != w {
                let a = a.clone();
                let h = (f64::from(w) * p.height / p.width).ceil() as i32;
                glib::idle_add_local_once(move || a.set_content_height(h));
            }
        });
    }
    b.append(&area);
    let save = gtk::Button::with_label("Save picture");
    save.set_halign(gtk::Align::Start);
    let saved = label("");
    saved.add_css_class("dim-label");
    {
        let (p, saved, name) = (picture.clone(), saved.clone(), format!("mix-flasher-{}-{}", f.id, fb_core::install::safe_name(&board.name().to_lowercase())));
        save.connect_clicked(move |_| match png(&p).and_then(|bytes| save_new(&pictures_folder(), &name, &bytes)) {
            Ok(file) => saved.set_text(&format!("Saved as {}", file.display())),
            Err(e) => saved.set_text(&e),
        });
    }
    b.append(&save);
    b.append(&saved);
    if !layout.wires.is_empty() {
        b.append(&title("Every wire"));
        b.append(&listing(layout.wires.iter().map(wire_text), false));
    }
    b
}

/// Opens the guide for `f`, starting with `board` if the project runs on it.
pub fn open(parent: &impl IsA<gtk::Widget>, f: &'static Fun, board: Option<Board>) {
    let Some(g) = wiring::guide_for(f) else { return };
    let Some(first) = board.filter(|b| f.boards.contains(b)).or_else(|| f.boards.first().copied()) else { return };

    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(16).margin_bottom(24).margin_start(20).margin_end(20).build();
    col.append(&title("Before you start"));
    col.append(&listing(g.safety.iter().map(|s| (*s).to_string()), false));
    col.append(&title("Parts"));
    col.append(&listing(g.parts.iter().map(|s| (*s).to_string()).chain(std::iter::once(format!("{} and its USB cable", first.name()))), false));
    col.append(&title("Steps"));
    col.append(&listing(g.steps.iter().map(|s| (*s).to_string()), true));
    col.append(&title("Picture"));
    let pick = gtk::DropDown::from_strings(&f.boards.iter().map(|b| b.name()).collect::<Vec<_>>());
    pick.set_halign(gtk::Align::Start);
    pick.set_selected(f.boards.iter().position(|b| *b == first).unwrap_or(0) as u32);
    if f.boards.len() > 1 {
        col.append(&pick);
    }
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    holder.append(&board_part(f, g, first));
    col.append(&holder);
    pick.connect_selected_notify(move |d| {
        if let Some(b) = f.boards.get(d.selected() as usize) {
            while let Some(c) = holder.first_child() {
                holder.remove(&c);
            }
            holder.append(&board_part(f, g, *b));
        }
    });

    let scroll = gtk::ScrolledWindow::builder().child(&col).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder().title(format!("How to build it: {}", f.title)).child(&view).content_width(960).content_height(760).build();
    // Start at the top, not scrolled to the first button.
    scroll.set_focusable(true);
    dialog.set_focus(Some(&scroll));
    dialog.present(Some(parent));
}
