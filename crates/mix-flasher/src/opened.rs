//! "How to open it" after a write, and the "Things you've set up" list.

use adw::prelude::*;
use fb_core::catalog;
use fb_core::connect::Board;
use fb_core::install::Dirs;
use fb_core::opening::{self, Line, Record};
use fb_core::runner;
use gtk::{gio, glib};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

fn title_of(r: &Record) -> String {
    catalog::find(&r.id).map_or_else(|| r.id.clone(), |f| f.title.to_string())
}

/// One line with its Copy and Open buttons.
fn line_row(l: &Line) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(&l.title).subtitle(&l.text).subtitle_lines(0).subtitle_selectable(true).use_markup(false).build();
    if let Some(text) = l.copy.clone() {
        let b = gtk::Button::with_label("Copy");
        b.set_valign(gtk::Align::Center);
        b.connect_clicked(move |b| {
            b.clipboard().set_text(&text);
            b.set_label("Copied");
        });
        row.add_suffix(&b);
    }
    if let Some(url) = l.open.clone().filter(|u| opening::may_open(u)) {
        let b = gtk::Button::with_label("Open");
        b.set_valign(gtk::Align::Center);
        let row2 = row.clone();
        b.connect_clicked(move |b| {
            let win = b.root().and_downcast::<gtk::Window>();
            let row = row2.clone();
            gtk::UriLauncher::new(&url).launch(win.as_ref(), gio::Cancellable::NONE, move |res| {
                if res.is_err() {
                    row.set_subtitle("Couldn\u{2019}t open the web browser. Use Copy and paste the address into it.");
                }
            });
        });
        row.add_suffix(&b);
    }
    row
}

/// Shown when a write finishes. `items` pairs each record with the password the board just
/// printed, which is shown here only.
pub fn finished(parent: &impl IsA<gtk::Widget>, items: &[(Record, Option<String>)], problem: Option<&str>) {
    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(16).margin_bottom(20).margin_start(20).margin_end(20).build();
    for (r, password) in items {
        let t = gtk::Label::builder().label(title_of(r)).xalign(0.0).wrap(true).build();
        t.add_css_class("title-3");
        col.append(&t);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("boxed-list");
        for l in opening::lines(r, password.as_deref()) {
            list.append(&line_row(&l));
        }
        col.append(&list);
    }
    let note = problem.map_or_else(|| "This is kept under \u{201c}Things you\u{2019}ve set up\u{201d} on the Projects page.".to_string(), str::to_string);
    col.append(&gtk::Label::builder().label(note).xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
    let scroll = gtk::ScrolledWindow::builder().child(&col).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).propagate_natural_height(true).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    adw::Dialog::builder().title("How to open it").child(&view).content_width(640).content_height(560).build().present(Some(parent));
}

/// Listens to the board for a few seconds for the password it printed.
fn show_password(button: &gtk::Button, port: String, list: &adw::ExpanderRow, r: &Record) {
    button.set_sensitive(false);
    button.set_label("Listening\u{2026}");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut seen = opening::Seen::default();
        let _ = runner::read_lines(&port, 8, |l| opening::read_line(&mut seen, l));
        let _ = tx.send(seen);
    });
    let (button, list, r) = (button.clone(), list.clone(), r.clone());
    glib::timeout_add_local(Duration::from_millis(200), move || match rx.try_recv() {
        Ok(seen) => {
            // Only if it's this board that answered.
            let same = seen.hotspot.is_some() && (r.hotspot.is_none() || r.hotspot == seen.hotspot);
            match seen.password.filter(|_| same) {
                Some(p) => {
                    let line = Line { title: "Wi-Fi password right now".into(), text: format!("{p} (not saved)"), copy: Some(p.clone()), open: None };
                    list.add_row(&line_row(&line));
                    button.set_label("Shown below");
                }
                None => {
                    button.set_label("Try again");
                    button.set_tooltip_text(Some("The board didn\u{2019}t say. Check this is the board you wrote this project to."));
                    button.set_sensitive(true);
                }
            }
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(_) => glib::ControlFlow::Break,
    });
}

/// Fills `list` with what's been set up. `port` finds the port of a plugged-in board.
pub fn fill(list: &gtk::ListBox, port: &Rc<dyn Fn(Board) -> Option<String>>) {
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    let records = match opening::load(&Dirs::data()) {
        Ok(r) => r,
        Err(e) => {
            list.append(&adw::ActionRow::builder().title("The list can\u{2019}t be read").subtitle(e).subtitle_lines(0).use_markup(false).build());
            return;
        }
    };
    if records.is_empty() {
        list.append(&adw::ActionRow::builder().title("Nothing yet").subtitle("Projects with a web page or an app are listed here after you write them.").subtitle_lines(0).build());
    }
    for r in records {
        let lines = opening::lines(&r, None);
        let mut sub = format!("{} \u{b7} {}", r.board.name(), r.date);
        if let Some(a) = lines.iter().find(|l| l.title == "Address") {
            sub.push_str(&format!(" \u{b7} {}", a.text));
        }
        let row = adw::ExpanderRow::builder().title(title_of(&r)).subtitle(sub).use_markup(false).build();
        for l in &lines {
            row.add_row(&line_row(l));
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_margin_top(8);
        buttons.set_margin_bottom(8);
        buttons.set_margin_start(12);
        if opening::find(&r.id).is_some_and(|o| o.serial_password) {
            let b = gtk::Button::with_label("Show its password");
            b.set_tooltip_text(Some("Plug the board into this computer first"));
            let (port, row2, r2) = (port.clone(), row.clone(), r.clone());
            b.connect_clicked(move |b| match port(r2.board) {
                Some(p) => show_password(b, p, &row2, &r2),
                None => b.set_label("Plug the board in, then press again"),
            });
            buttons.append(&b);
        }
        let remove = gtk::Button::with_label("Remove from this list");
        {
            let (list, port, id, board) = (list.clone(), port.clone(), r.id.clone(), r.board);
            remove.connect_clicked(move |_| {
                let _ = opening::forget(&Dirs::data(), &id, board);
                fill(&list, &port);
            });
        }
        buttons.append(&remove);
        row.add_row(&buttons);
        list.append(&row);
    }
}
