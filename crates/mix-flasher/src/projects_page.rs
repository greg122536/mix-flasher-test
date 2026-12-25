//! The Projects page: find fun things for a board, put them on its list, then press Write.
//!
//! Choosing never writes anything. Write runs every computer-side step by itself and only stops
//! for hands-on steps (with a picture) or to ask before installing a tool or using a project
//! Mix Flasher hasn't checked.

use adw::prelude::*;
use fb_core::catalog::{self, Category, Fun, How};
use fb_core::connect::{self, Board, Highlight, Status};
use fb_core::devices::Device;
use fb_core::install::{self, Dirs, Item, Lang, Queue, Until};
use fb_core::opening::{self, Record, Seen};
use fb_core::online::{self, Found, Repo};
use fb_core::pictures::board_svg;
use fb_core::runner::{self, Host};
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// From the write thread to the page.
enum Msg {
    Say(String),
    Step(usize, usize, String),
    Hands(String, Highlight),
    HandsDone,
    Confirm(String),
    /// What the board said about its web page.
    Board(Seen),
    Finished(Result<(), String>),
}

/// From the page to the write thread.
enum Reply {
    Yes,
    No,
}

/// The Host the runner talks to, living on the write thread.
struct GuiHost {
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Reply>,
    port: Arc<Mutex<Option<String>>>,
    cancel: Arc<AtomicBool>,
}

impl Host for GuiHost {
    fn say(&mut self, line: &str) {
        let _ = self.tx.send(Msg::Say(line.to_string()));
    }
    fn step(&mut self, i: usize, n: usize, text: &str) {
        let _ = self.tx.send(Msg::Step(i, n, text.to_string()));
    }
    fn hands(&mut self, text: &str, h: Highlight, until: Until) -> bool {
        let _ = self.tx.send(Msg::Hands(text.to_string(), h));
        loop {
            if self.cancelled() {
                return false;
            }
            if self.met(until) {
                let _ = self.tx.send(Msg::HandsDone);
                return true;
            }
            match self.rx.try_recv() {
                Ok(Reply::Yes) => {
                    let _ = self.tx.send(Msg::HandsDone);
                    return true;
                }
                Ok(Reply::No) | Err(mpsc::TryRecvError::Disconnected) => return false,
                Err(mpsc::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(300)),
            }
        }
    }
    fn confirm(&mut self, q: &str) -> bool {
        let _ = self.tx.send(Msg::Confirm(q.to_string()));
        matches!(self.rx.recv(), Ok(Reply::Yes))
    }
    fn port(&self) -> Option<String> {
        self.port.lock().ok().and_then(|p| p.clone())
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    fn exec(&mut self, program: &str, args: &[String], cwd: Option<&Path>) -> std::io::Result<(i32, String)> {
        let tx = self.tx.clone();
        let _ = tx.send(Msg::Say(format!("$ {program} {}", args.join(" "))));
        runner::exec_streaming(program, args, cwd, |l| {
            let _ = tx.send(Msg::Say(l.to_string()));
        })
    }
}

struct State {
    /// None: every board.
    board: Option<Board>,
    category: Option<Category>,
    query: String,
    queues: HashMap<Board, Queue>,
    devices: Vec<Device>,
    online: Vec<Repo>,
    running: bool,
}

pub struct ProjectsPage {
    pub widget: gtk::Paned,
    state: RefCell<State>,
    results: gtk::ListBox,
    online_list: gtk::ListBox,
    online_note: gtk::Label,
    queue_title: gtk::Label,
    queue_list: gtk::ListBox,
    /// "Things you've set up".
    set_up: gtk::ListBox,
    note: gtk::Label,
    write: gtk::Button,
    /// "Check my Flipper", shown when the Flipper is the chosen board.
    check_flipper: gtk::Button,
    board_pick: gtk::DropDown,
    folds: Rc<crate::fold::Folds>,
    // Progress
    progress: gtk::Box,
    step_label: gtk::Label,
    bar: gtk::ProgressBar,
    hands_card: gtk::Box,
    hands_picture: gtk::Picture,
    hands_text: gtk::Label,
    ask_card: gtk::Box,
    ask_text: gtk::Label,
    log: gtk::TextView,
    reply: RefCell<Option<mpsc::Sender<Reply>>>,
    port: Arc<Mutex<Option<String>>>,
    cancel: Arc<AtomicBool>,
}

fn texture(board: Board, h: Highlight) -> Option<gdk::Texture> {
    gdk::Texture::from_bytes(&glib::Bytes::from_owned(board_svg(board, h).into_bytes())).ok()
}

/// Board types for the "every board" view, in a fixed order.
fn family_list() -> Vec<(&'static str, Vec<Board>)> {
    vec![
        ("ESP32 boards", Board::ALL.into_iter().filter(|b| b.esptool_chip().is_some()).collect()),
        ("Raspberry Pi Pico", vec![Board::Pico, Board::Pico2]),
        ("Arduino Uno and Nano", vec![Board::Uno]),
        ("Flipper Zero", vec![Board::FlipperZero]),
    ]
}

fn boxed() -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    l.add_css_class("boxed-list");
    l
}

fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("title-4");
    l
}

fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

/// Opens the same sensor setup as the Live view.
fn sensor_button() -> gtk::Button {
    let b = gtk::Button::with_label("Set up a sensor board\u{2026}");
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(|b| {
        if let Some(w) = b.root().and_downcast::<gtk::Window>() {
            crate::sensor_setup::open(&w);
        }
    });
    b
}

/// A button that does one thing, or a menu when there are several choices.
fn choice_button(label: &str, choices: Vec<(String, Rc<dyn Fn()>)>) -> gtk::Widget {
    if choices.len() == 1 {
        let b = gtk::Button::with_label(label);
        b.set_valign(gtk::Align::Center);
        let f = choices[0].1.clone();
        b.connect_clicked(move |_| f());
        return b.upcast();
    }
    let pop = gtk::Popover::new();
    let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    for (text, f) in choices {
        let b = gtk::Button::with_label(&text);
        b.add_css_class("flat");
        let pop2 = pop.clone();
        b.connect_clicked(move |_| {
            pop2.popdown();
            f();
        });
        col.append(&b);
    }
    pop.set_child(Some(&col));
    let m = gtk::MenuButton::builder().label(label).popover(&pop).valign(gtk::Align::Center).build();
    m.upcast()
}

/// The board's port, when the plug-in check says it's ready.
fn port_for(board: Board, devs: &[Device]) -> Option<String> {
    match connect::assess(board, devs, 0.0, false) {
        Status::Ready { port, .. } | Status::ReadyToCheck { port, .. } => port.map(|p| if p.starts_with("/dev/") { p } else { format!("/dev/{p}") }),
        _ => None,
    }
}

impl ProjectsPage {
    pub fn new() -> Rc<ProjectsPage> {
        let mut names = vec!["Every board"];
        names.extend(Board::ALL.iter().map(|b| b.name()));
        let board_pick = gtk::DropDown::from_strings(&names);
        board_pick.set_selected(1 + Board::ALL.iter().position(|b| *b == Board::Uno).unwrap_or(0) as u32);
        let mut cats = vec!["Every kind"];
        cats.extend(Category::ALL.iter().map(|c| c.name()));
        let cat_pick = gtk::DropDown::from_strings(&cats);
        let search = gtk::SearchEntry::builder().placeholder_text("Search projects: snake, led, music, wifi...").hexpand(true).build();

        let pickers = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        board_pick.set_hexpand(true);
        pickers.append(&board_pick);
        pickers.append(&cat_pick);
        let top = gtk::Box::new(gtk::Orientation::Vertical, 8);
        top.append(&pickers);
        top.append(&search);

        let results = boxed();
        let online_btn = gtk::Button::with_label("Also search GitHub, GitLab and Codeberg");
        online_btn.set_halign(gtk::Align::Start);
        let online_note = dim("");
        let online_list = boxed();

        let left = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(16).margin_bottom(16).margin_start(16).margin_end(12).build();
        left.append(&top);
        left.append(&results);
        left.append(&heading("More from the internet"));
        left.append(&dim("Projects other people have shared. Mix Flasher finds the right download or builds it for you, and asks before using one it hasn't checked."));
        left.append(&online_btn);
        left.append(&online_note);
        left.append(&online_list);
        let left_scroll = gtk::ScrolledWindow::builder().child(&left).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();

        // Right: what's going on this board.
        let queue_title = heading("");
        let queue_list = boxed();
        let add_file = gtk::Button::with_label("Add a file\u{2026}");
        let paste_btn = gtk::ToggleButton::with_label("Paste code");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&add_file);
        row.append(&paste_btn);
        let paste = gtk::TextView::builder().monospace(true).wrap_mode(gtk::WrapMode::None).top_margin(8).left_margin(8).build();
        let paste_scroll = gtk::ScrolledWindow::builder().child(&paste).height_request(170).build();
        paste_scroll.add_css_class("card");
        let lang_label = dim("Paste an Arduino sketch, CircuitPython or MicroPython code.");
        let lang_pick = gtk::DropDown::from_strings(&["Arduino (C++)", "CircuitPython", "MicroPython"]);
        let paste_add = gtk::Button::with_label("Add this code");
        let paste_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        paste_row.append(&lang_pick);
        paste_row.append(&paste_add);
        let paste_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        paste_box.append(&paste_scroll);
        paste_box.append(&lang_label);
        paste_box.append(&paste_row);
        let paste_rev = gtk::Revealer::builder().child(&paste_box).build();
        let note = dim("");
        note.add_css_class("warning");
        note.set_visible(false);
        let write = gtk::Button::with_label("Write to board");
        write.add_css_class("suggested-action");
        write.add_css_class("pill");

        let check_flipper = gtk::Button::with_label("Check my Flipper\u{2026}");
        check_flipper.set_halign(gtk::Align::Start);
        check_flipper.set_visible(false);
        // Progress area.
        let step_label = gtk::Label::builder().xalign(0.0).wrap(true).build();
        step_label.add_css_class("heading");
        let bar = gtk::ProgressBar::new();
        let hands_picture = gtk::Picture::builder().can_shrink(true).content_fit(gtk::ContentFit::Contain).height_request(220).build();
        let hands_text = gtk::Label::builder().wrap(true).xalign(0.0).build();
        hands_text.add_css_class("title-4");
        let hands_done = gtk::Button::with_label("Done");
        hands_done.add_css_class("suggested-action");
        let hands_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        hands_card.add_css_class("card");
        for w in [hands_text.upcast_ref::<gtk::Widget>(), hands_picture.upcast_ref(), dim("Mix Flasher carries on by itself when it sees you've done it.").upcast_ref(), hands_done.upcast_ref()] {
            hands_card.append(w);
        }
        hands_card.set_visible(false);
        let ask_text = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let yes = gtk::Button::with_label("Yes, do it");
        yes.add_css_class("suggested-action");
        let no = gtk::Button::with_label("No");
        let ask_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        ask_btns.append(&yes);
        ask_btns.append(&no);
        let ask_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        ask_card.add_css_class("card");
        ask_card.append(&ask_text);
        ask_card.append(&ask_btns);
        ask_card.set_visible(false);
        let log = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).build();
        let log_scroll = gtk::ScrolledWindow::builder().child(&log).height_request(160).build();
        let stop = gtk::Button::with_label("Stop");
        stop.set_halign(gtk::Align::Start);
        let progress = gtk::Box::new(gtk::Orientation::Vertical, 8);
        for w in [step_label.upcast_ref::<gtk::Widget>(), bar.upcast_ref(), hands_card.upcast_ref(), ask_card.upcast_ref(), log_scroll.upcast_ref(), stop.upcast_ref()] {
            progress.append(w);
        }
        progress.set_visible(false);

        let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(16).margin_bottom(16).margin_start(12).margin_end(16).build();
        right.append(&queue_title);
        right.append(&check_flipper);
        right.append(&dim("Nothing is written until you press Write. Plugging a board in never writes to it."));
        right.append(&queue_list);
        right.append(&row);
        right.append(&paste_rev);
        right.append(&note);
        right.append(&write);
        right.append(&progress);
        let set_up = boxed();
        right.append(&heading("Things you\u{2019}ve set up"));
        right.append(&set_up);
        let right_scroll = gtk::ScrolledWindow::builder().child(&right).hscrollbar_policy(gtk::PolicyType::Never).build();

        let widget = gtk::Paned::builder().orientation(gtk::Orientation::Horizontal).start_child(&left_scroll).end_child(&right_scroll).position(560).build();

        let page = Rc::new(ProjectsPage {
            widget,
            state: RefCell::new(State { board: Some(Board::Uno), category: None, query: String::new(), queues: HashMap::new(), devices: vec![], online: vec![], running: false }),
            results,
            online_list,
            folds: Rc::default(),
            online_note,
            queue_title,
            queue_list,
            set_up,
            note,
            write: write.clone(),
            check_flipper: check_flipper.clone(),
            board_pick: board_pick.clone(),
            progress,
            step_label,
            bar,
            hands_card,
            hands_picture,
            hands_text,
            ask_card,
            ask_text,
            log,
            reply: RefCell::new(None),
            port: Arc::new(Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
        });

        {
            let p = page.clone();
            board_pick.connect_selected_notify(move |d| {
                let i = d.selected() as usize;
                p.state.borrow_mut().board = if i == 0 { None } else { Board::ALL.get(i - 1).copied() };
                p.state.borrow_mut().online.clear();
                p.refresh();
            });
        }
        {
            let p = page.clone();
            cat_pick.connect_selected_notify(move |d| {
                let i = d.selected() as usize;
                p.state.borrow_mut().category = if i == 0 { None } else { Category::ALL.get(i - 1).copied() };
                p.refresh();
            });
        }
        {
            let p = page.clone();
            search.connect_search_changed(move |e| {
                p.state.borrow_mut().query = e.text().to_string();
                p.refresh();
            });
        }
        {
            let p = page.clone();
            online_btn.connect_clicked(move |_| p.search_online());
        }
        {
            let p = page.clone();
            add_file.connect_clicked(move |b| p.pick_file(b));
        }
        {
            let rev = paste_rev.clone();
            paste_btn.connect_toggled(move |t| rev.set_reveal_child(t.is_active()));
        }
        {
            let (lang_label, lang_pick) = (lang_label.clone(), lang_pick.clone());
            paste.buffer().connect_changed(move |buf| {
                let code = buf.text(&buf.start_iter(), &buf.end_iter(), false);
                match install::detect_lang(&code) {
                    Some(l) => {
                        lang_label.set_text(&format!("Looks like {}.", l.name()));
                        lang_pick.set_selected(match l {
                            Lang::Arduino => 0,
                            Lang::CircuitPython => 1,
                            Lang::MicroPython => 2,
                        });
                    }
                    None if code.trim().is_empty() => lang_label.set_text("Paste an Arduino sketch, CircuitPython or MicroPython code."),
                    None => lang_label.set_text("Couldn't tell which language this is: choose it below."),
                }
            });
        }
        {
            let p = page.clone();
            let paste = paste.clone();
            paste_add.connect_clicked(move |_| {
                let buf = paste.buffer();
                let code = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
                if code.trim().is_empty() {
                    return;
                }
                let lang = [Lang::Arduino, Lang::CircuitPython, Lang::MicroPython][lang_pick.selected() as usize % 3];
                if p.add(Item::Pasted { code, lang }) {
                    buf.set_text("");
                }
            });
        }
        {
            let p = page.clone();
            check_flipper.connect_clicked(move |b| crate::flipper_page::open(p.clone(), b));
        }
        {
            let p = page.clone();
            write.connect_clicked(move |_| p.start_write());
        }
        {
            let p = page.clone();
            hands_done.connect_clicked(move |_| p.answer(Reply::Yes));
        }
        {
            let p = page.clone();
            yes.connect_clicked(move |_| p.answer(Reply::Yes));
        }
        {
            let p = page.clone();
            no.connect_clicked(move |_| p.answer(Reply::No));
        }
        {
            let p = page.clone();
            stop.connect_clicked(move |_| {
                p.cancel.store(true, Ordering::Relaxed);
                p.answer(Reply::No);
            });
        }
        page.refresh();
        page.refresh_set_up();
        page
    }

    fn refresh_set_up(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        let port: Rc<dyn Fn(Board) -> Option<String>> = Rc::new(move |b| {
            let p = me.upgrade()?;
            let st = p.state.borrow();
            // Not while a write is using the port.
            if st.running {
                None
            } else {
                port_for(b, &st.devices)
            }
        });
        crate::opened::fill(&self.set_up, &port);
    }

    /// After a good write: keeps and shows what's needed to open each new thing.
    fn show_how_to_open(self: &Rc<Self>, board: Board, ids: &[&'static str], seen: &Seen) {
        let date: String = glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default();
        let mut problem = None;
        let mut items = Vec::new();
        for id in ids.iter().filter(|id| opening::find(id).is_some()) {
            let record = Record::new(id, board, &date, seen);
            if let Err(e) = opening::remember(&Dirs::data(), record.clone()) {
                problem = Some(e);
            }
            items.push((record, seen.password.clone()));
        }
        if !items.is_empty() {
            self.refresh_set_up();
            crate::opened::finished(&self.widget, &items, problem.as_deref());
        }
    }

    /// Called every second with what's plugged in.
    pub fn set_devices(&self, devs: &[Device]) {
        let mut st = self.state.borrow_mut();
        st.devices = devs.to_vec();
        if let Some(b) = st.board {
            if let Ok(mut p) = self.port.lock() {
                *p = port_for(b, devs);
            }
        }
    }

    /// The Flipper's serial port, if one is plugged in and ready.
    pub(crate) fn flipper_port(&self) -> Option<String> {
        port_for(Board::FlipperZero, &self.state.borrow().devices)
    }

    /// Keeps Write off while something else is using a port. False if something already is.
    pub(crate) fn set_busy(self: &Rc<Self>, busy: bool) -> bool {
        if busy && self.state.borrow().running {
            return false;
        }
        self.state.borrow_mut().running = busy;
        self.refresh_queue();
        true
    }

    fn answer(&self, r: Reply) {
        if let Some(tx) = self.reply.borrow().as_ref() {
            let _ = tx.send(r);
        }
        self.ask_card.set_visible(false);
    }

    fn say(&self, line: &str) {
        let buf = self.log.buffer();
        let mut end = buf.end_iter();
        buf.insert(&mut end, &format!("{line}\n"));
        // Keep the log a sensible size.
        if buf.line_count() > 2000 {
            let mut s = buf.start_iter();
            let mut cut = buf.iter_at_line(500).unwrap_or(buf.start_iter());
            buf.delete(&mut s, &mut cut);
        }
        let mark = buf.create_mark(None, &buf.end_iter(), false);
        self.log.scroll_mark_onscreen(&mark);
    }

    pub(crate) fn set_note(&self, text: &str) {
        self.note.set_text(text);
        self.note.set_visible(!text.is_empty());
    }

    /// Adds an item to the current board's list. False if it doesn't fit.
    pub(crate) fn add(self: &Rc<Self>, item: Item) -> bool {
        let Some(board) = self.state.borrow().board else {
            self.set_note("Choose a board at the top first.");
            return false;
        };
        let res = self.state.borrow_mut().queues.entry(board).or_default().add(board, item);
        match res {
            Ok(Some(old)) => self.set_note(&format!("A board runs one program at a time, so this replaces {}.", old.title())),
            Ok(None) => self.set_note(""),
            Err(e) => {
                self.set_note(&e);
                return false;
            }
        }
        self.refresh_queue();
        true
    }

    pub fn add_to(self: &Rc<Self>, board: Board, item: Item) {
        let pos = Board::ALL.iter().position(|b| *b == board).unwrap_or(0) as u32 + 1;
        if self.board_pick.selected() != pos {
            self.board_pick.set_selected(pos);
        }
        self.add(item);
    }

    fn fun_row(self: &Rc<Self>, f: &'static Fun, every_board: bool) -> gtk::Widget {
        let mut sub = f.summary.to_string();
        if matches!(f.how, How::LiveView | How::Info) {
        } else if f.parts.is_empty() {
            sub.push_str("\nNothing to wire.");
        } else {
            sub.push_str(&format!("\nNeeds: {}.", f.parts.join(", ")));
        }
        if every_board {
            sub.push_str(&format!("\nBoard: {}.", catalog::board_names(f)));
        }
        if let catalog::Source::Project { by, licence, .. } = f.source {
            sub.push_str(&format!("\nBy {by} ({licence})."));
        }
        let row = adw::ActionRow::builder().title(f.title).subtitle(sub).subtitle_lines(0).use_markup(false).build();
        let boards: Vec<Board> = match self.state.borrow().board {
            Some(b) => vec![b],
            None => f.boards.to_vec(),
        };
        let mut choices: Vec<(String, Rc<dyn Fn()>)> = Vec::new();
        for b in boards {
            let vs = f.variants(b);
            if vs.is_empty() {
                let p = self.clone();
                choices.push((format!("Add to {}", b.name()), Rc::new(move || p.add_to(b, Item::Catalog { id: f.id, variant: None }))));
            } else {
                for v in vs {
                    let p = self.clone();
                    choices.push((format!("{} ({v})", b.name()), Rc::new(move || p.add_to(b, Item::Catalog { id: f.id, variant: Some(v) }))));
                }
            }
        }
        if fb_core::wiring::guide_for(f).is_some() {
            let b = gtk::Button::with_label("How to build it");
            b.set_valign(gtk::Align::Center);
            let chosen = self.state.borrow().board;
            b.connect_clicked(move |b| crate::guide::open(b, f, chosen));
            row.add_suffix(&b);
        }
        if let Some(extra) = crate::owner_page::extra(f.id) {
            row.add_suffix(&extra);
        }
        match f.how {
            How::Info => {}
            How::LiveView => row.add_suffix(&sensor_button()),
            _ => row.add_suffix(&choice_button(if every_board { "Add to\u{2026}" } else { "Add" }, choices)),
        }
        row.upcast()
    }

    fn refresh(self: &Rc<Self>) {
        while let Some(c) = self.results.first_child() {
            self.results.remove(&c);
        }
        let (board, query, cat) = {
            let st = self.state.borrow();
            (st.board, st.query.clone(), st.category)
        };
        let hits = catalog::search(board, &query, cat);
        if hits.is_empty() {
            let r = adw::ActionRow::builder().title("Nothing here matches").subtitle("Try other words, every board, or search the internet below.").build();
            self.results.append(&r);
        }
        // Folded by project kind for one board, or by board type for every board. Sorted
        // automatically, so anything added to the catalogue lands in the right place.
        let searching = !query.trim().is_empty();
        if let Some(_b) = board {
            let groups = fb_core::sorting::group(hits, &Category::ALL, |c| c.name().to_string(), |f| f.categories.first().copied().unwrap_or(Category::Tools), |f| f.title.to_string());
            let first = groups.first().map(|(c, _)| *c);
            for (cat, list) in groups {
                let fold = self.folds.make(cat.name(), list.len(), Some(cat) == first, searching);
                for f in list {
                    fold.add_row(&self.fun_row(f, false));
                }
                self.results.append(&fold);
            }
        } else {
            let families: Vec<(&str, Vec<Board>)> = family_list();
            for (fam, boards) in families {
                let list: Vec<&'static Fun> = hits.iter().copied().filter(|f| f.boards.iter().any(|b| boards.contains(b))).collect();
                if list.is_empty() {
                    continue;
                }
                let groups = fb_core::sorting::group(list, &Category::ALL, |c| c.name().to_string(), |f| f.categories.first().copied().unwrap_or(Category::Tools), |f| f.title.to_string());
                let n: usize = groups.iter().map(|(_, v)| v.len()).sum();
                let fold = self.folds.make(fam, n, false, searching);
                for (cat, list) in groups {
                    fold.add_row(&gtk::Label::builder().label(cat.name()).xalign(0.0).margin_start(12).margin_top(8).margin_bottom(2).css_classes(["caption-heading", "accent"]).build());
                    for f in list {
                        fold.add_row(&self.fun_row(f, true));
                    }
                }
                self.results.append(&fold);
            }
        }
        self.refresh_online();
        self.refresh_queue();
    }

    fn refresh_queue(self: &Rc<Self>) {
        while let Some(c) = self.queue_list.first_child() {
            self.queue_list.remove(&c);
        }
        let st = self.state.borrow();
        self.check_flipper.set_visible(st.board == Some(Board::FlipperZero));
        self.check_flipper.set_sensitive(!st.running);
        let Some(board) = st.board else {
            self.queue_title.set_text("Choose a board to see what's going on it");
            self.write.set_sensitive(false);
            self.write.set_label("Write to board");
            return;
        };
        self.queue_title.set_text(&format!("Going on the {}", board.name()));
        let items: Vec<Item> = st.queues.get(&board).map(|q| q.items().into_iter().cloned().collect()).unwrap_or_default();
        if items.is_empty() {
            self.queue_list.append(&adw::ActionRow::builder().title("Nothing yet").subtitle("Add a project from the list, a file, or pasted code.").build());
        }
        // Sorted automatically however they were added: the program first, then extras by name.
        // Each keeps its place in the real list so removing still removes the right one.
        let mut order: Vec<(usize, &Item)> = items.iter().enumerate().collect();
        order.sort_by(|(_, a), (_, b)| b.is_program().cmp(&a.is_program()).then_with(|| fb_core::sorting::natural_cmp(&a.title(), &b.title())));
        for (i, it) in order {
            let kind = if it.is_program() { "Program (replaces what's on the board)" } else { "Extra file" };
            let sub = match it {
                Item::Online(f) => format!("{kind}. {}", f.summary()),
                _ => kind.to_string(),
            };
            let row = adw::ActionRow::builder().title(it.title()).subtitle(sub).subtitle_lines(0).use_markup(false).build();
            let rm = gtk::Button::from_icon_name("user-trash-symbolic");
            rm.set_valign(gtk::Align::Center);
            rm.set_tooltip_text(Some("Take it off the list"));
            let p = self.clone();
            rm.connect_clicked(move |_| {
                if let Some(q) = p.state.borrow_mut().queues.get_mut(&board) {
                    q.remove(i);
                }
                p.refresh_queue();
            });
            row.add_suffix(&rm);
            self.queue_list.append(&row);
        }
        self.write.set_sensitive(!items.is_empty() && !st.running);
        // Short on the button (long names pushed the page wider than the window); full in the tooltip.
        let name = board.name();
        let short = name.split(" (").next().unwrap_or(name);
        self.write.set_label(&format!("Write to the {short}"));
        self.write.set_tooltip_text(Some(&format!("Write to the {name}")));
    }

    fn refresh_online(self: &Rc<Self>) {
        while let Some(c) = self.online_list.first_child() {
            self.online_list.remove(&c);
        }
        let (repos, board) = {
            let st = self.state.borrow();
            (st.online.clone(), st.board)
        };
        let searching = true;
        let groups = fb_core::sorting::group(repos.into_iter().take(30).collect(), &Category::ALL, |c| c.name().to_string(), |r: &Repo| fb_core::sorting::guess(&r.name, &r.description, &r.topics), |r| r.name.rsplit('/').next().unwrap_or(&r.name).to_string());
        for (cat, list) in groups {
        let fold = self.folds.make(&format!("Found online: {}", cat.name()), list.len(), true, !searching);
        for r in list {
            let boards = if r.boards.is_empty() { "says Arduino, board not named".to_string() } else { r.boards.iter().map(|b| b.name()).collect::<Vec<_>>().join(", ") };
            let sub = format!("{}\n\u{2605} {} \u{b7} {} \u{b7} {} \u{b7} {}", r.description, r.stars, r.site.name(), boards, r.licence.clone().unwrap_or_else(|| "licence not stated".into()));
            let row = adw::ActionRow::builder().title(&r.name).subtitle(sub).subtitle_lines(0).use_markup(false).build();
            let link = gtk::LinkButton::builder().uri(&r.url).icon_name("web-browser-symbolic").valign(gtk::Align::Center).tooltip_text("Open its page").build();
            row.add_suffix(&link);
            let targets: Vec<Board> = match board {
                Some(b) => vec![b],
                None => r.boards.clone(),
            };
            let mut choices: Vec<(String, Rc<dyn Fn()>)> = Vec::new();
            for b in targets {
                let p = self.clone();
                let r2 = r.clone();
                choices.push((format!("Add to {}", b.name()), Rc::new(move || p.add_online(b, r2.clone()))));
            }
            if !choices.is_empty() {
                row.add_suffix(&choice_button(if board.is_none() { "Add to\u{2026}" } else { "Add" }, choices));
            }
            fold.add_row(&row);
        }
        self.online_list.append(&fold);
        }
    }

    fn search_online(self: &Rc<Self>) {
        let (query, board) = {
            let st = self.state.borrow();
            (st.query.clone(), st.board)
        };
        if query.trim().is_empty() {
            self.online_note.set_text("Type what you're looking for in the search box first.");
            return;
        }
        self.online_note.set_text("Searching\u{2026}");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(online::search_all(&query, board));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || match rx.try_recv() {
            Ok((found, notes)) => {
                let n = found.len();
                p.state.borrow_mut().online = found;
                let mut text = if n == 0 { "Nothing found for this board.".to_string() } else { format!("{n} found.") };
                if !notes.is_empty() {
                    text.push_str(&format!(" ({})", notes.join("; ")));
                }
                p.online_note.set_text(&text);
                p.refresh_online();
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }

    /// Works out how to install a found project (in the background), then adds it.
    fn add_online(self: &Rc<Self>, board: Board, repo: Repo) {
        self.set_note(&format!("Looking at {} for the right download\u{2026}", repo.name));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(online::resolve(repo, board, &Dirs::standard()));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || match rx.try_recv() {
            Ok(found) => {
                if let Found::No { .. } = found {
                    p.set_note(&found.summary());
                } else {
                    p.add_to(board, Item::Online(Box::new(found)));
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }

    fn pick_file(self: &Rc<Self>, anchor: &gtk::Button) {
        let dialog = gtk::FileDialog::builder().title("Add a file for the board").build();
        let win = anchor.root().and_downcast::<gtk::Window>();
        let p = self.clone();
        dialog.open(win.as_ref(), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    p.add(Item::File(path));
                }
            }
        });
    }

    fn start_write(self: &Rc<Self>) {
        let (board, queue) = {
            let st = self.state.borrow();
            let Some(b) = st.board else { return };
            (b, st.queues.get(&b).cloned().unwrap_or_default())
        };
        let stamp = glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d-%H%M%S").ok()).map(|s| s.to_string()).unwrap_or_else(|| "backup".into());
        let ops = match install::plan(board, &queue, &Dirs::standard(), &stamp) {
            Ok(o) => o,
            Err(e) => {
                self.set_note(&e);
                return;
            }
        };
        self.set_note("");
        let ids: Vec<&'static str> = queue.items().into_iter().filter_map(|i| if let Item::Catalog { id, .. } = i { Some(*id) } else { None }).collect();
        let mut seen = Seen::default();
        self.state.borrow_mut().running = true;
        self.refresh_queue();
        self.log.buffer().set_text("");
        self.progress.set_visible(true);
        self.cancel.store(false, Ordering::Relaxed);
        if let Ok(mut p) = self.port.lock() {
            *p = port_for(board, &self.state.borrow().devices);
        }
        let (tx, rx) = mpsc::channel::<Msg>();
        let (rtx, rrx) = mpsc::channel::<Reply>();
        *self.reply.borrow_mut() = Some(rtx);
        let (port, cancel) = (self.port.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let mut host = GuiHost { tx: tx.clone(), rx: rrx, port, cancel };
            let res = runner::run(board, &ops, &mut host);
            // Show what the board says for a few seconds (e.g. a Wi-Fi password it made).
            if res.is_ok() && board != Board::FlipperZero {
                std::thread::sleep(Duration::from_secs(3));
                if let Some(p) = host.port() {
                    let _ = tx.send(Msg::Say("--- The board says: ---".into()));
                    let t2 = tx.clone();
                    let mut seen = Seen::default();
                    let _ = runner::read_lines(&p, 8, |l| {
                        opening::read_line(&mut seen, l);
                        let _ = t2.send(Msg::Say(l.to_string()));
                    });
                    let _ = tx.send(Msg::Board(seen));
                }
            }
            let _ = tx.send(Msg::Finished(res));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(100), move || {
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Say(l) => p.say(&l),
                    Msg::Step(i, n, t) => {
                        p.step_label.set_text(&format!("Step {} of {n}: {t}", i + 1));
                        p.bar.set_fraction(i as f64 / n.max(1) as f64);
                    }
                    Msg::Hands(text, h) => {
                        p.hands_text.set_text(&text);
                        p.hands_picture.set_paintable(texture(board, h).as_ref());
                        p.hands_card.set_visible(true);
                    }
                    Msg::HandsDone => p.hands_card.set_visible(false),
                    Msg::Confirm(q) => {
                        p.ask_text.set_text(&q);
                        p.ask_card.set_visible(true);
                    }
                    Msg::Board(s) => seen = s,
                    Msg::Finished(res) => {
                        let ok = res.is_ok();
                        p.hands_card.set_visible(false);
                        p.ask_card.set_visible(false);
                        p.bar.set_fraction(1.0);
                        match res {
                            Ok(()) => p.step_label.set_text(&format!("Done! Everything is on the {}.", board.name())),
                            Err(e) => p.step_label.set_text(&e),
                        }
                        p.state.borrow_mut().running = false;
                        *p.reply.borrow_mut() = None;
                        p.refresh_queue();
                        if ok {
                            p.show_how_to_open(board, &ids, &seen);
                        }
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
}
