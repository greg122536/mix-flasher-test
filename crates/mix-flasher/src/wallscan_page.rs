//! "Wall wire scan": reads the Wall wire finder board and builds a strip along the wall.

use adw::prelude::*;
use fb_core::wallscan::{self, Reading, Scan};
use gtk::glib;
use std::cell::RefCell;
use std::io::BufRead;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

fn label(text: &str, dim: bool) -> gtk::Label {
    let l = gtk::Label::builder().label(text).wrap(true).xalign(0.0).build();
    if dim {
        l.add_css_class("dim-label");
    }
    l
}

fn first_port() -> String {
    let mut v: Vec<String> = std::fs::read_dir("/dev").into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("ttyUSB") || n.starts_with("ttyACM")).collect();
    v.sort();
    v.first().map(|n| format!("/dev/{n}")).unwrap_or_default()
}

enum Msg {
    Reading(Reading),
    Error(String),
}

/// Reads the board until `stop` is set.
fn read_board(port: String, stop: Arc<AtomicBool>, tx: mpsc::Sender<Msg>) {
    let _ = std::process::Command::new("stty").args(["-F", &port, "115200", "raw", "-echo", "min", "0", "time", "2"]).status();
    let f = match std::fs::File::open(&port) {
        Ok(f) => f,
        Err(e) => {
            let _ = tx.send(Msg::Error(format!("Couldn't open {port}: {e}")));
            return;
        }
    };
    let mut r = std::io::BufReader::new(f);
    let mut buf = String::new();
    let mut quiet = 0;
    while !stop.load(Ordering::Relaxed) {
        buf.clear();
        match r.read_line(&mut buf) {
            Ok(0) => {
                quiet += 1;
                if quiet == 25 {
                    let _ = tx.send(Msg::Error("Nothing from the board yet. Is the Wall wire finder project on it?".into()));
                }
            }
            Ok(_) => {
                quiet = 0;
                if let Some(x) = wallscan::parse(buf.trim()) {
                    if tx.send(Msg::Reading(x)).is_err() {
                        return;
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(Msg::Error(format!("The board stopped answering: {e}")));
                return;
            }
        }
    }
}

fn draw_strip(scan: &Scan, cr: &gtk::cairo::Context, w: f64, h: f64) {
    cr.set_source_rgb(0.07, 0.08, 0.12);
    let _ = cr.paint();
    if scan.points.is_empty() {
        return;
    }
    let likely = scan.likely();
    let n = scan.points.len().max(8) as f64;
    let bw = w / n;
    for (i, &(at, v, _)) in scan.points.iter().enumerate() {
        let lv = f64::from(scan.level(v));
        let x = i as f64 * bw;
        let bh = (h - 22.0) * lv.max(0.03);
        cr.set_source_rgb(0.25 + 0.75 * lv, 0.35 * (1.0 - lv) + 0.1, 0.55 * (1.0 - lv) + 0.1);
        cr.rectangle(x + 2.0, h - 18.0 - bh, bw - 4.0, bh);
        let _ = cr.fill();
        if likely.contains(&at) {
            cr.set_source_rgb(1.0, 0.85, 0.2);
            cr.set_line_width(2.0);
            cr.rectangle(x + 1.0, 2.0, bw - 2.0, h - 20.0);
            let _ = cr.stroke();
        }
        cr.set_source_rgb(0.7, 0.7, 0.75);
        cr.set_font_size(10.0);
        cr.move_to(x + 3.0, h - 5.0);
        let _ = cr.show_text(&format!("{at}"));
    }
}

/// Opens the wall scan window.
pub fn open(parent: &gtk::Window) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.set_margin_top(12);
    body.set_margin_bottom(18);
    body.set_margin_start(18);
    body.set_margin_end(18);
    let warn = label(&format!("\u{26a0} {}", wallscan::WARNING), false);
    warn.add_css_class("warning");
    body.append(&warn);
    body.append(&label("You need a board with the \u{201c}Wall wire finder\u{201d} project on it (Projects page: Uno or ESP32, a short wire and one resistor).", true));

    let port = gtk::Entry::builder().text(first_port()).placeholder_text("/dev/ttyACM0").hexpand(true).build();
    let connect = gtk::Button::with_label("Connect");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    top.append(&port);
    top.append(&connect);
    body.append(&top);
    let status = label("Not connected.", true);
    body.append(&status);

    let meter = gtk::LevelBar::builder().min_value(0.0).max_value(1.0).height_request(22).build();
    body.append(&meter);

    let calibrate = gtk::Button::with_label("1. Hold it in the air, away from walls, and press here");
    let step = adw::SpinRow::builder().title("Step between spots (cm)").adjustment(&gtk::Adjustment::new(10.0, 2.0, 50.0, 1.0, 5.0, 0.0)).build();
    let steps = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    steps.append(&step);
    let mark = gtk::Button::with_label("2. Mark this spot, then move along the wall");
    mark.add_css_class("suggested-action");
    let again = gtk::Button::with_label("Start over");
    for w in [calibrate.upcast_ref::<gtk::Widget>(), steps.upcast_ref(), mark.upcast_ref(), again.upcast_ref()] {
        body.append(w);
    }
    mark.set_sensitive(false);
    calibrate.set_sensitive(false);

    let strip = gtk::DrawingArea::builder().content_height(160).hexpand(true).build();
    body.append(&strip);
    let summary = label("", false);
    body.append(&summary);

    let scan = Rc::new(RefCell::new(Scan::new(10)));
    let calibrating = Rc::new(RefCell::new(0u32));
    {
        let scan = scan.clone();
        strip.set_draw_func(move |_, cr, w, h| draw_strip(&scan.borrow(), cr, f64::from(w), f64::from(h)));
    }
    let stop = Arc::new(AtomicBool::new(false));

    {
        let (scan, calibrating, status, mark) = (scan.clone(), calibrating.clone(), status.clone(), mark.clone());
        calibrate.connect_clicked(move |_| {
            *calibrating.borrow_mut() = 30;
            mark.set_sensitive(false);
            let step = scan.borrow().step_cm;
            *scan.borrow_mut() = Scan::new(step);
            status.set_text("Measuring the air for 3 seconds\u{2026} keep it away from walls and cables.");
        });
    }
    {
        let (scan, strip, summary) = (scan.clone(), strip.clone(), summary.clone());
        mark.connect_clicked(move |_| {
            scan.borrow_mut().mark();
            summary.set_text(&scan.borrow().summary());
            strip.queue_draw();
        });
    }
    {
        let (scan, strip, summary, step) = (scan.clone(), strip.clone(), summary.clone(), step.clone());
        again.connect_clicked(move |_| {
            scan.borrow_mut().restart(step.value() as u32);
            summary.set_text("");
            strip.queue_draw();
        });
    }
    {
        let (scan, step) = (scan.clone(), step.clone());
        step.connect_value_notify(move |r| {
            let mut s = scan.borrow_mut();
            if s.points.is_empty() {
                s.step_cm = r.value() as u32;
            }
        });
    }
    {
        let (port, status, meter, scan, calibrating, calibrate, mark, stop) = (port.clone(), status.clone(), meter.clone(), scan.clone(), calibrating.clone(), calibrate.clone(), mark.clone(), stop.clone());
        connect.connect_clicked(move |b| {
            let p = port.text().to_string();
            if !(p.starts_with("/dev/ttyUSB") || p.starts_with("/dev/ttyACM")) || p.len() > 16 || !std::path::Path::new(&p).exists() {
                status.set_text("Choose the board's port (like /dev/ttyACM0). Is it plugged in?");
                return;
            }
            b.set_sensitive(false);
            status.set_text("Connected. Waiting for readings\u{2026}");
            let (tx, rx) = mpsc::channel();
            let stop2 = stop.clone();
            std::thread::spawn(move || read_board(p, stop2, tx));
            let (status, meter, scan, calibrating, calibrate, mark, b, stop) = (status.clone(), meter.clone(), scan.clone(), calibrating.clone(), calibrate.clone(), mark.clone(), b.clone(), stop.clone());
            glib::timeout_add_local(Duration::from_millis(50), move || {
                if stop.load(Ordering::Relaxed) {
                    return glib::ControlFlow::Break;
                }
                loop {
                    match rx.try_recv() {
                        Ok(Msg::Reading(r)) => {
                            calibrate.set_sensitive(true);
                            let mut s = scan.borrow_mut();
                            let mut c = calibrating.borrow_mut();
                            if *c > 0 {
                                s.calibrate(r);
                                *c -= 1;
                                if *c == 0 {
                                    status.set_text("Ready. Put the wire against the wall at the start and mark each spot.");
                                }
                            } else if s.calibrated() {
                                s.add(r);
                                mark.set_sensitive(true);
                                meter.set_value(f64::from(s.level(r.strength())));
                            } else {
                                status.set_text("Readings are coming in. Now measure the air (step 1).");
                            }
                        }
                        Ok(Msg::Error(e)) => status.set_text(&e),
                        Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            b.set_sensitive(true);
                            return glib::ControlFlow::Break;
                        }
                    }
                }
            });
        });
    }

    let scroller = gtk::ScrolledWindow::builder().child(&body).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroller));
    let d = adw::Dialog::builder().title("Wall wire scan").content_width(640).content_height(760).child(&view).build();
    d.connect_closed(move |_| stop.store(true, Ordering::Relaxed));
    d.present(Some(parent));
}
