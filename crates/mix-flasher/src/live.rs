//! The Live view window: what the sensors see, in the room you've laid out.
//!
//! Sensors send to this computer over the home network (UDP 5005, home addresses only). The picture
//! comes from fb-core's renderer, the same one the Raspberry Pi hub uses.

use adw::prelude::*;
use fb_core::render::{draw, Canvas, PersonView};
use fb_core::tomography::Detail;
use fb_core::room::{self, Item, Kind, Node, Preset, Room, View, V3};
use fb_core::ruview::{sender_allowed, UDP_PORT};
use fb_core::learn::{self, Learner};
use fb_core::sensing::{demo_packets, Hub};
use gtk::{cairo, gdk, glib};
use std::cell::RefCell;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Sel {
    None,
    Item(usize),
    Node(usize),
}

struct State {
    room: Room,
    view: View,
    /// The last orbit view, to return to from plan or walk.
    orbit: View,
    hub: Hub,
    demo: bool,
    socket: Option<UdpSocket>,
    socket_note: String,
    sel: Sel,
    drag_from_view: View,
    drag_from_pos: (f32, f32),
    start: Instant,
    size: (f32, f32),
    /// Who was drawn last frame, for the sidebar.
    people: Vec<PersonView>,
    /// What's been learned about the space from people using it.
    learner: Learner,
    last_learn: f64,
    last_save: f64,
    /// Build the room from what's learned (size and furniture) without asking.
    auto_build: bool,
    /// Guessed items taken off by hand: not added again.
    dismissed: Vec<Item>,
    /// Which tracked person is you, and where you were last seen.
    me: Option<u32>,
    me_at: Option<room::Estimate>,
    /// True while the "That's me" list is being refilled, so that doesn't count as a pick.
    syncing: bool,
}

fn room_file() -> PathBuf {
    fb_core::install::Dirs::data().join("room.txt")
}

fn load_room() -> Room {
    std::fs::read_to_string(room_file()).map(|t| Room::from_text(&t)).unwrap_or_else(|_| {
        // No made-up furniture: the room is learned from how it's used (see learn.rs).
        let mut r = Room { width: 6.0, depth: 5.0, ..Room::default() };
        for (id, x, z, h) in [(1u8, 0.15, 0.15, 45.0), (2, 5.85, 0.15, 315.0), (3, 0.15, 4.85, 135.0)] {
            r.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: h });
        }
        r
    })
}

fn learned_file() -> PathBuf {
    room_file().with_file_name("learned.txt")
}

fn save_text(path: &std::path::Path, text: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Saves by writing a new file and renaming it over the old one, so a crash never leaves half a file.
fn save_room(r: &Room) {
    let path = room_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, r.to_text()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn open_socket() -> (Option<UdpSocket>, String) {
    match UdpSocket::bind(("0.0.0.0", UDP_PORT)) {
        Ok(s) => {
            let _ = s.set_nonblocking(true);
            (Some(s), format!("Listening for sensors on port {UDP_PORT} (home network only)."))
        }
        Err(e) => (None, format!("Can't listen on port {UDP_PORT}: {e}. Is another sensing program running?")),
    }
}

impl State {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn poll(&mut self) {
        let now = self.now();
        if let Some(s) = &self.socket {
            let mut buf = [0u8; 4096];
            for _ in 0..2000 {
                match s.recv_from(&mut buf) {
                    Ok((n, from)) if sender_allowed(from.ip()) => self.hub.ingest_from(&buf[..n], now, from.ip()),
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
        if self.demo {
            for p in demo_packets(&self.room, now) {
                self.hub.ingest(&p, now, "demo");
            }
        }
    }

    fn render(&mut self, w: i32, h: i32) -> Canvas {
        let (wu, hu) = (usize::try_from(w.max(1)).unwrap_or(1), usize::try_from(h.max(1)).unwrap_or(1));
        let now = self.now();
        let mut live = self.hub.live(&self.room, now);
        self.people.clone_from(&live.people);
        if self.demo {
            live.banner = Some("DEMO (pretend sensors)".into());
        } else {
            self.learn(now);
        }
        // If your label disappears (the tracker lost you for a moment), stay with whoever is now
        // closest to where you were.
        if let Some(id) = self.me {
            if let Some(p) = live.people.iter().find(|p| p.id == id) {
                self.me_at = Some(p.at);
            } else if let Some(last) = self.me_at {
                if let Some(p) = live.people.iter().filter(|p| (p.at.x - last.x).hypot(p.at.z - last.z) < 2.5).min_by(|a, b| (a.at.x - last.x).hypot(a.at.z - last.z).total_cmp(&(b.at.x - last.x).hypot(b.at.z - last.z))) {
                    self.me = Some(p.id);
                    self.me_at = Some(p.at);
                }
            }
        }
        live.me = self.me;
        let mut cv = Canvas::new(wu, hu);
        #[allow(clippy::cast_possible_truncation)]
        draw(&mut cv, &self.room, self.view, &live, now as f32);
        cv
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
            save_text(&learned_file(), &self.learner.to_text());
            if self.auto_build {
                self.build_from_learned(0.6);
            }
        }
    }

    /// Room size and the surer furniture guesses, from what's been learned.
    fn build_from_learned(&mut self, min_sure: f32) -> usize {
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
            if g.sure < min_sure || self.dismissed.iter().any(|x| x.kind == g.item.kind && (x.x - g.item.x).hypot(x.z - g.item.z) < 0.8) {
                continue;
            }
            let clash = self.room.items.iter().any(|i| i.kind == g.item.kind && (i.x - g.item.x).hypot(i.z - g.item.z) < 1.0);
            if !clash {
                learn::confirm(&mut self.room, &g);
                added += 1;
            }
        }
        if added > 0 {
            save_room(&self.room);
        }
        added
    }

    fn learning_text(&self) -> String {
        let hours = self.learner.seconds / 3600.0;
        let sensors: Vec<(f32, f32)> = self.room.nodes.iter().map(|n| (n.pos.x, n.pos.z)).collect();
        let mut s = format!("Learned from {hours:.1} h of sensing, {} stops.\n", self.learner.stops.len());
        match self.learner.room_size(&sensors) {
            Some((w, d)) => s.push_str(&format!("The room looks about {w:.1} \u{d7} {d:.1} m ({:.0} \u{d7} {:.0} ft).\n", w * learn::FEET_PER_M, d * learn::FEET_PER_M)),
            None => s.push_str("Not enough yet to tell the room's size: it needs about 10 minutes of people moving around.\n"),
        }
        let g = self.learner.guesses(self.room.width, self.room.depth);
        if g.is_empty() {
            s.push_str("No furniture guessed yet: it shows up as people sleep, sit and stand in places.");
        }
        for x in g.iter().take(8) {
            s.push_str(&format!("\u{2022} {} {:.1} \u{d7} {:.1} m, {:.0}% sure: {}\n", x.item.kind.name(), x.item.w, x.item.d, x.sure * 100.0, x.why));
        }
        s
    }

    fn sidebar_text(&mut self) -> String {
        let now = self.now();
        let mut s = String::new();
        if let Some(st) = self.hub.search_status(now) {
            if st.remaining > 0.0 {
                s.push_str(&format!("SEARCHING: everyone step back from the sensors and keep still. Listening {:.0} s more...\n", st.remaining));
            } else {
                s.push_str("SEARCH RESULT (not a rescue device: call emergency services):\n");
            }
            for f in &st.findings {
                let b = f.breathing.map_or(String::new(), |r| format!(" breathing ~{:.0}/min", r.per_min));
                s.push_str(&format!("  N{} {}{b}: {}\n", f.node, f.check.label(), f.reason));
            }
            s.push('\n');
        }
        if self.hub.nodes.is_empty() {
            s.push_str("No sensors heard yet.\n");
        }
        for (id, n) in &self.hub.nodes {
            let age = now - n.last_seen;
            let state = if age <= fb_core::sensing::LIVE_SECS { format!("{:.0}/s", n.rate) } else { format!("silent {age:.0} s") };
            s.push_str(&format!("N{id}  {}  {state}  {} dBm  motion {:.0}%\n", n.via, n.rssi, n.motion * 100.0));
        }
        if !self.people.is_empty() {
            s.push_str(&format!("\n{} {} here (estimates, not medical):\n", self.people.len(), if self.people.len() == 1 { "person" } else { "people" }));
            let me = self.me.and_then(|id| self.people.iter().find(|p| p.id == id).copied());
            for p in &self.people {
                let far = match me {
                    Some(m) if m.id == p.id => "  (you)".to_string(),
                    Some(m) => format!("  {}", learn::feet_text(&m.at, &p.at)),
                    None => format!("   \u{b1}{:.0} ft", p.at.radius * learn::FEET_PER_M),
                };
                s.push_str(&format!("  {}{far}\n", p.label()));
            }
            if me.is_none() {
                s.push_str("  Pick which one is you under \"That's me\" to see how far away each person is.\n");
            }
        }
        if !self.room.items.iter().any(|i| i.kind == Kind::Router) {
            s.push_str("\nTip: add your WiFi router to the plan where it really is. Then positions come from the radio paths (router to each sensor) and get much better.\n");
        }
        let alerts: Vec<String> = self.hub.alerts.iter().map(|a| a.1.clone()).collect();
        for a in alerts {
            s.push_str(&format!("\u{26a0} {a}\n"));
        }
        if self.hub.bad_packets > 0 {
            s.push_str(&format!("\n{} damaged or unknown packets ignored\n", self.hub.bad_packets));
        }
        s.push('\n');
        s.push_str(&self.socket_note);
        s
    }

    fn selection_text(&self) -> String {
        match self.sel {
            Sel::None => "Plan view: drag furniture and sensors to where they really are.".into(),
            Sel::Item(i) => self.room.items.get(i).map_or(String::new(), |it| format!("Selected: {} ({:.1} \u{d7} {:.1} m)", it.kind.name(), it.w, it.d)),
            Sel::Node(i) => self.room.nodes.get(i).map_or(String::new(), |n| format!("Selected: sensor N{} facing {:.0}\u{b0}", n.id, n.heading)),
        }
    }
}

/// What the privacy notice says. Shown before the Live view opens and from its "Privacy" button.
pub const PRIVACY_TITLE: &str = "Before you use the Live view";
pub const PRIVACY_TEXT: &str = "\
The Live view senses people through walls using Wi-Fi: where they are, how they move, whether \
they are lying down, and their breathing. That is personal information.

Only use it in your own home or spaces you are responsible for, and only with the knowledge and \
agreement of the people who live or stay there.

Never use it to watch, follow, spy on or check up on anyone: a partner, family member, \
housemate, guest, neighbour, tenant or employee. Doing that is a serious invasion of their \
privacy and, in many places, a crime (surveillance, stalking, harassment and recording laws). \
You are responsible for following the law where you are.

What it shows are estimates, not proof. Positions can be off by a metre or more, two people can \
look like one, and it can't identify who anyone is. Don't act on it as if it were certain.

The search for people is not a rescue device and can't prove a space is empty. In an emergency, \
call emergency services.

What it learns about your space (the room, where people stop and sleep) stays on this computer, \
in a folder only you can open. It is never uploaded. Forget what's learned deletes it.

Sensors must be on your own network. Mix Flasher ignores data from outside your home network and \
warns you if a device pretends to be one of your sensors.";

/// The privacy notice. With `then`, it must be accepted (tick and Continue) before `then` runs;
/// without, it's shown to read again.
pub fn privacy_notice(parent: &gtk::Window, then: Option<Box<dyn Fn()>>) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let text = gtk::Label::builder().label(PRIVACY_TEXT).wrap(true).xalign(0.0).max_width_chars(70).build();
    let scroller = gtk::ScrolledWindow::builder().child(&text).min_content_height(320).max_content_height(420).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    body.append(&scroller);
    let tick = gtk::CheckButton::with_label("I understand, and I will only use it in my own space with everyone's agreement.");
    let dialog = adw::AlertDialog::builder().heading(PRIVACY_TITLE).extra_child(&body).build();
    if then.is_some() {
        body.append(&tick);
        dialog.add_responses(&[("cancel", "Cancel"), ("go", "Continue")]);
        dialog.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        dialog.set_response_enabled("go", false);
        dialog.set_close_response("cancel");
        let d = dialog.clone();
        tick.connect_toggled(move |t| d.set_response_enabled("go", t.is_active()));
    } else {
        dialog.add_response("close", "Close");
        dialog.set_close_response("close");
    }
    dialog.connect_response(None, move |_, resp| {
        if resp == "go" {
            if let Some(f) = &then {
                f();
            }
        }
    });
    dialog.present(Some(parent));
}

/// Opens the Live view, after the privacy notice (every time).
pub fn open(parent: &impl IsA<gtk::Window>) {
    let parent: gtk::Window = parent.clone().upcast();
    let p = parent.clone();
    privacy_notice(&parent, Some(Box::new(move || open_window(&p))));
}

fn open_window(parent: &gtk::Window) {
    let (socket, socket_note) = open_socket();
    let room = load_room();
    let orbit = room::preset(&room, Preset::Corner);
    let st = Rc::new(RefCell::new(State {
        room,
        view: orbit,
        orbit,
        hub: Hub::default(),
        demo: false,
        socket,
        socket_note,
        sel: Sel::None,
        drag_from_view: orbit,
        drag_from_pos: (0.0, 0.0),
        start: Instant::now(),
        size: (800.0, 600.0),
        people: Vec::new(),
        learner: std::fs::read_to_string(learned_file()).map(|t| Learner::from_text(&t)).unwrap_or_default(),
        last_learn: 0.0,
        last_save: 0.0,
        auto_build: true,
        dismissed: Vec::new(),
        me: None,
        me_at: None,
        syncing: false,
    }));

    let area = gtk::DrawingArea::builder().hexpand(true).vexpand(true).focusable(true).can_focus(true).build();
    {
        let st = st.clone();
        area.set_draw_func(move |_, cr, w, h| {
            let cv = {
                let mut s = st.borrow_mut();
                s.poll(); // anything that arrived since the last tick
                #[allow(clippy::cast_precision_loss)]
                {
                    s.size = (w as f32, h as f32);
                }
                s.render(w, h)
            };
            paint(cr, &cv);
        });
    }

    // Sidebar.
    let info = gtk::Label::builder().xalign(0.0).wrap(true).selectable(true).css_classes(["monospace"]).build();
    let sel_label = gtk::Label::builder().xalign(0.0).wrap(true).build();
    let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
    side.set_margin_top(12);
    side.set_margin_bottom(12);
    side.set_margin_start(12);
    side.set_margin_end(12);
    side.set_width_request(310);

    let heading = |t: &str| gtk::Label::builder().label(t).xalign(0.0).css_classes(["heading"]).build();

    // View mode.
    let modes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    modes.add_css_class("linked");
    let b_plan = gtk::ToggleButton::with_label("Flat plan");
    let b_3d = gtk::ToggleButton::with_label("3D");
    let b_walk = gtk::ToggleButton::with_label("Walk");
    b_3d.set_group(Some(&b_plan));
    b_walk.set_group(Some(&b_plan));
    b_3d.set_active(true);
    for b in [&b_plan, &b_3d, &b_walk] {
        modes.append(b);
    }
    let set_view = {
        let (st, area) = (st.clone(), area.clone());
        move |v: View| {
            let mut s = st.borrow_mut();
            if matches!(v, View::Orbit { .. }) {
                s.orbit = v;
            }
            s.view = v;
            drop(s);
            area.queue_draw();
            area.grab_focus();
        }
    };
    {
        let (st, sv) = (st.clone(), set_view.clone());
        b_plan.connect_toggled(move |b| {
            if b.is_active() {
                let _ = &st;
                sv(View::Plan);
            }
        });
    }
    {
        let (st, sv) = (st.clone(), set_view.clone());
        b_3d.connect_toggled(move |b| {
            if b.is_active() {
                let o = st.borrow().orbit;
                sv(o);
            }
        });
    }
    {
        let (st, sv) = (st.clone(), set_view.clone());
        b_walk.connect_toggled(move |b| {
            if b.is_active() {
                let v = room::walk_start(&st.borrow().room);
                sv(v);
            }
        });
    }

    // Directions.
    let dirs = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(4).column_spacing(4).row_spacing(4).build();
    for p in Preset::ALL {
        let b = gtk::Button::with_label(p.label());
        let (st, sv, b3) = (st.clone(), set_view.clone(), b_3d.clone());
        b.connect_clicked(move |_| {
            let v = room::preset(&st.borrow().room, p);
            st.borrow_mut().orbit = v;
            if b3.is_active() {
                sv(v);
            } else {
                b3.set_active(true);
            }
        });
        dirs.append(&b);
    }

    // Layout tools.
    let outdoor = gtk::Switch::new();
    outdoor.set_active(st.borrow().room.outdoor);
    let w_spin = gtk::SpinButton::with_range(1.0, 300.0, 0.1);
    let d_spin = gtk::SpinButton::with_range(1.0, 300.0, 0.1);
    w_spin.set_value(f64::from(st.borrow().room.width));
    d_spin.set_value(f64::from(st.borrow().room.depth));
    let names: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
    let kinds = gtk::DropDown::from_strings(&names);
    let add = gtk::Button::with_label("Add");
    let rotate = gtk::Button::with_label("Turn");
    let delete = gtk::Button::with_label("Remove");
    let add_node = gtk::Button::with_label("Add sensor");

    let after_edit = {
        let (st, area, sel_label) = (st.clone(), area.clone(), sel_label.clone());
        move || {
            let mut s = st.borrow_mut();
            s.room.tidy();
            save_room(&s.room);
            sel_label.set_text(&s.selection_text());
            drop(s);
            area.queue_draw();
        }
    };
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        outdoor.connect_active_notify(move |sw| {
            st.borrow_mut().room.outdoor = sw.is_active();
            ae();
        });
    }
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        w_spin.connect_value_changed(move |sp| {
            #[allow(clippy::cast_possible_truncation)]
            {
                st.borrow_mut().room.width = sp.value() as f32;
            }
            ae();
        });
    }
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        d_spin.connect_value_changed(move |sp| {
            #[allow(clippy::cast_possible_truncation)]
            {
                st.borrow_mut().room.depth = sp.value() as f32;
            }
            ae();
        });
    }
    {
        let (st, ae, kinds) = (st.clone(), after_edit.clone(), kinds.clone());
        add.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            if s.room.items.len() < room::MAX_ITEMS {
                let k = Kind::ALL[usize::try_from(kinds.selected()).unwrap_or(0).min(Kind::ALL.len() - 1)];
                let (x, z) = (s.room.width / 2.0, s.room.depth / 2.0);
                s.room.items.push(Item::new(k, x, z));
                s.sel = Sel::Item(s.room.items.len() - 1);
            }
            drop(s);
            ae();
        });
    }
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        rotate.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            match s.sel {
                Sel::Item(i) => {
                    if let Some(it) = s.room.items.get_mut(i) {
                        *it = it.rotated();
                    }
                }
                Sel::Node(i) => {
                    if let Some(n) = s.room.nodes.get_mut(i) {
                        n.heading += 45.0;
                    }
                }
                Sel::None => {}
            }
            drop(s);
            ae();
        });
    }
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        delete.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            match s.sel {
                Sel::Item(i) if i < s.room.items.len() => {
                    let gone = s.room.items.remove(i);
                    s.dismissed.push(gone);
                }
                Sel::Node(i) if i < s.room.nodes.len() => {
                    s.room.nodes.remove(i);
                }
                _ => {}
            }
            s.sel = Sel::None;
            drop(s);
            ae();
        });
    }
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        add_node.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            let id = (1..=u8::MAX).find(|id| !s.room.nodes.iter().any(|n| n.id == *id)).unwrap_or(1);
            let (x, z) = (s.room.width / 2.0, s.room.depth / 2.0);
            s.room.nodes.push(Node { id, pos: V3::new(x, 1.0, z), heading: 0.0 });
            s.sel = Sel::Node(s.room.nodes.len() - 1);
            drop(s);
            ae();
        });
    }

    let demo = gtk::Switch::new();
    {
        let st = st.clone();
        demo.connect_active_notify(move |sw| {
            let mut s = st.borrow_mut();
            s.demo = sw.is_active();
            if !s.demo {
                s.hub.nodes.retain(|_, n| n.via != "demo");
            }
        });
    }

    let steady = gtk::Switch::new();
    {
        let st = st.clone();
        steady.connect_active_notify(move |sw| {
            st.borrow_mut().hub.detail = if sw.is_active() { Detail::Steady } else { Detail::Full };
        });
    }
    let search = gtk::ToggleButton::with_label("Search for people (rescue)");
    {
        let st = st.clone();
        search.connect_toggled(move |b| {
            let mut s = st.borrow_mut();
            let now = s.now();
            if b.is_active() {
                s.hub.start_search(now);
                b.set_label("Stop search");
            } else {
                s.hub.stop_search();
                b.set_label("Search for people (rescue)");
            }
        });
    }

    let row = |label: &str, w: &gtk::Widget| {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        b.append(&gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build());
        b.append(w);
        b
    };
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    tools.append(&kinds);
    tools.append(&add);
    let tools2 = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    tools2.append(&rotate);
    tools2.append(&delete);
    tools2.append(&add_node);

    let privacy = gtk::Button::with_label("Privacy and the law");
    privacy.add_css_class("flat");
    {
        let side = side.clone();
        privacy.connect_clicked(move |_| {
            if let Some(w) = side.root().and_downcast::<gtk::Window>() {
                privacy_notice(&w, None);
            }
        });
    }
    side.append(&privacy);
    side.append(&heading("View"));
    side.append(&modes);
    side.append(&dirs);
    side.append(&gtk::Label::builder().label("3D: drag to spin, scroll to zoom. Walk: W A S D or arrows to move, drag to look.").xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build());
    side.append(&heading("Room"));
    side.append(&row("Outdoors (woods, yard)", outdoor.upcast_ref()));
    side.append(&row("Width (m)", w_spin.upcast_ref()));
    side.append(&row("Length (m)", d_spin.upcast_ref()));
    side.append(&tools);
    side.append(&tools2);
    side.append(&sel_label);
    // Learning the space.
    let learn_label = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["caption"]).build();
    let auto = gtk::Switch::builder().active(true).build();
    {
        let st = st.clone();
        auto.connect_active_notify(move |sw| st.borrow_mut().auto_build = sw.is_active());
    }
    let build_now = gtk::Button::with_label("Build it now from what's learned");
    {
        let (st, ae, ll, ws, ds) = (st.clone(), after_edit.clone(), learn_label.clone(), w_spin.clone(), d_spin.clone());
        build_now.connect_clicked(move |_| {
            // Pressing the button is you confirming, so less-sure guesses go in too.
            let n = st.borrow_mut().build_from_learned(0.25);
            let (w, d) = (st.borrow().room.width, st.borrow().room.depth);
            ws.set_value(f64::from(w));
            ds.set_value(f64::from(d));
            let t = st.borrow().learning_text();
            ll.set_text(&format!("{}{}", if n == 0 { "Nothing new to add yet.\n".to_string() } else { format!("Added {n}.\n") }, t));
            ae();
        });
    }
    let forget = gtk::Button::with_label("Forget what's learned");
    {
        let st = st.clone();
        forget.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.learner = Learner::default();
            s.dismissed.clear();
            let _ = std::fs::remove_file(learned_file());
        });
    }
    let me_pick = gtk::DropDown::from_strings(&["Not set"]);
    {
        let st = st.clone();
        me_pick.connect_selected_notify(move |d| {
            let id = d.selected_item().and_downcast::<gtk::StringObject>().and_then(|s| s.string().strip_prefix('P').and_then(|n| n.parse::<u32>().ok()));
            let mut s = st.borrow_mut();
            if s.syncing {
                return;
            }
            s.me = id;
            s.me_at = id.and_then(|id| s.people.iter().find(|p| p.id == id).map(|p| p.at));
        });
    }
    side.append(&heading("Learning this space"));
    side.append(&gtk::Label::builder().label("It starts empty and works out the room's size and furniture from where people go, sit, stand and sleep. Delete a wrong guess on the plan and it won't come back.").xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build());
    side.append(&row("Build the room from it by itself", auto.upcast_ref()));
    side.append(&build_now);
    side.append(&forget);
    side.append(&learn_label);
    side.append(&row("That's me:", me_pick.upcast_ref()));
    side.append(&heading("Sensors"));
    side.append(&row("Demo with pretend sensors", demo.upcast_ref()));
    side.append(&row("Less detail, steadier position", steady.upcast_ref()));
    side.append(&search);
    side.append(&info);
    side.append(&gtk::Label::builder()
        .label("Figures are animated from motion and breathing levels; they aren't camera images or tracked poses. Positions are rough (about a metre with 3 sensors, better with more). Two people breathing at the same speed near one sensor look like one. Search never proves nobody is there.")
        .xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build());
    sel_label.set_text(&st.borrow().selection_text());

    let scroller = gtk::ScrolledWindow::builder().child(&side).hscrollbar_policy(gtk::PolicyType::Never).build();
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&scroller));
    paned.set_end_child(Some(&area));
    paned.set_shrink_start_child(false);
    paned.set_position(330);

    // Mouse: drag to spin / look / move things on the plan.
    let drag = gtk::GestureDrag::new();
    {
        let (st, sel_label) = (st.clone(), sel_label.clone());
        drag.connect_drag_begin(move |_, x, y| {
            let mut s = st.borrow_mut();
            s.drag_from_view = s.view;
            if s.view == View::Plan {
                let cam = room::camera(&s.room, View::Plan, s.size.0, s.size.1);
                #[allow(clippy::cast_possible_truncation)]
                if let Some((fx, fz)) = cam.plan_to_floor(x as f32, y as f32) {
                    let near_node = s.room.nodes.iter().position(|n| (n.pos.x - fx).hypot(n.pos.z - fz) < 0.35);
                    s.sel = match (near_node, s.room.item_at(fx, fz)) {
                        (Some(i), _) => Sel::Node(i),
                        (None, Some(i)) => Sel::Item(i),
                        _ => Sel::None,
                    };
                    s.drag_from_pos = match s.sel {
                        Sel::Node(i) => (s.room.nodes[i].pos.x, s.room.nodes[i].pos.z),
                        Sel::Item(i) => (s.room.items[i].x, s.room.items[i].z),
                        Sel::None => (fx, fz),
                    };
                }
                sel_label.set_text(&s.selection_text());
            }
        });
    }
    {
        let (st, area) = (st.clone(), area.clone());
        drag.connect_drag_update(move |_, dx, dy| {
            let mut s = st.borrow_mut();
            #[allow(clippy::cast_possible_truncation)]
            let (dx, dy) = (dx as f32, dy as f32);
            match s.drag_from_view {
                View::Plan => {
                    let scale = room::camera(&s.room, View::Plan, s.size.0, s.size.1).scale;
                    let (nx, nz) = (s.drag_from_pos.0 + dx / scale, s.drag_from_pos.1 - dy / scale);
                    match s.sel {
                        Sel::Item(i) => {
                            if let Some(it) = s.room.items.get_mut(i) {
                                (it.x, it.z) = (nx, nz);
                            }
                        }
                        Sel::Node(i) => {
                            if let Some(n) = s.room.nodes.get_mut(i) {
                                (n.pos.x, n.pos.z) = (nx, nz);
                            }
                        }
                        Sel::None => {}
                    }
                    s.room.tidy();
                }
                View::Orbit { .. } => {
                    s.view = s.drag_from_view.turn(-dx * 0.01, dy * 0.01);
                    s.orbit = s.view;
                }
                View::Walk { .. } => {
                    s.view = s.drag_from_view.turn(dx * 0.006, -dy * 0.006);
                }
            }
            drop(s);
            area.queue_draw();
        });
    }
    {
        let st = st.clone();
        drag.connect_drag_end(move |_, _, _| {
            let s = st.borrow();
            if s.drag_from_view == View::Plan && s.sel != Sel::None {
                save_room(&s.room);
            }
        });
    }
    area.add_controller(drag);

    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    {
        let (st, area) = (st.clone(), area.clone());
        scroll.connect_scroll(move |_, _, dy| {
            let mut s = st.borrow_mut();
            #[allow(clippy::cast_possible_truncation)]
            {
                s.view = s.view.zoom(1.1f32.powf(dy as f32));
            }
            if matches!(s.view, View::Orbit { .. }) {
                s.orbit = s.view;
            }
            drop(s);
            area.queue_draw();
            glib::Propagation::Stop
        });
    }
    area.add_controller(scroll);

    let keys = gtk::EventControllerKey::new();
    {
        let (st, area) = (st.clone(), area.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            let mut s = st.borrow_mut();
            let step = 0.15;
            let k = key.to_lower();
            let v = s.view;
            let room = s.room.clone();
            s.view = match k {
                gdk::Key::w | gdk::Key::Up => v.step(&room, step, 0.0),
                gdk::Key::s | gdk::Key::Down => v.step(&room, -step, 0.0),
                gdk::Key::a => v.step(&room, 0.0, -step),
                gdk::Key::d => v.step(&room, 0.0, step),
                gdk::Key::Left | gdk::Key::q => v.turn(-0.08, 0.0),
                gdk::Key::Right | gdk::Key::e => v.turn(0.08, 0.0),
                _ => return glib::Propagation::Proceed,
            };
            drop(s);
            area.queue_draw();
            glib::Propagation::Stop
        });
    }
    area.add_controller(keys);
    let click = gtk::GestureClick::new();
    {
        let area2 = area.clone();
        click.connect_pressed(move |_, _, _, _| {
            area2.grab_focus();
        });
    }
    area.add_controller(click);

    let header = adw::HeaderBar::new();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&paned));
    let win = adw::Window::builder().title("Live view").default_width(1240).default_height(800).content(&view).transient_for(parent).build();

    // Read sensors and redraw about 30 times a second; refresh the text twice a second.
    // Redraw on every screen refresh (60 a second or whatever the display runs at), reading new
    // packets just before each frame so what's drawn is as fresh as possible.
    {
        let (st, info, me_pick, learn_label) = (st.clone(), info.clone(), me_pick.clone(), learn_label.clone());
        let last_text = std::cell::Cell::new(Instant::now());
        let learn_tick = std::cell::Cell::new(Instant::now() - Duration::from_secs(10));
        area.add_tick_callback(move |area, _clock| {
            st.borrow_mut().poll();
            area.queue_draw();
            if last_text.get().elapsed() >= Duration::from_millis(250) {
                last_text.set(Instant::now());
                info.set_text(&st.borrow_mut().sidebar_text());
                // The "That's me" list follows who is being tracked.
                let ids: Vec<String> = st.borrow().people.iter().map(|p| format!("P{}", p.id)).collect();
                let mut now: Vec<String> = vec!["Not set".into()];
                now.extend(ids);
                let cur: Vec<String> = me_pick.model().map(|m| (0..m.n_items()).filter_map(|i| m.item(i).and_downcast::<gtk::StringObject>().map(|s| s.string().to_string())).collect()).unwrap_or_default();
                let me = st.borrow().me;
                let pos = me.and_then(|id| now.iter().position(|n| *n == format!("P{id}"))).unwrap_or(0);
                if cur != now || me_pick.selected() as usize != pos {
                    st.borrow_mut().syncing = true;
                    if cur != now {
                        let refs: Vec<&str> = now.iter().map(String::as_str).collect();
                        me_pick.set_model(Some(&gtk::StringList::new(&refs)));
                    }
                    me_pick.set_selected(u32::try_from(pos).unwrap_or(0));
                    st.borrow_mut().syncing = false;
                }
                if learn_tick.get().elapsed() >= Duration::from_secs(5) {
                    learn_tick.set(Instant::now());
                    learn_label.set_text(&st.borrow().learning_text());
                }
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let st = st.clone();
        win.connect_close_request(move |_| {
            let mut s = st.borrow_mut();
            save_room(&s.room);
            s.learner.finish();
            save_text(&learned_file(), &s.learner.to_text());
            s.socket = None; // frees the port for the next window or the Pi hub
            glib::Propagation::Proceed
        });
    }
    win.present();
    area.grab_focus();
}

/// Copies the canvas onto the screen.
fn paint(cr: &cairo::Context, cv: &Canvas) {
    let (Ok(w), Ok(h)) = (i32::try_from(cv.w), i32::try_from(cv.h)) else { return };
    let Ok(mut surface) = cairo::ImageSurface::create(cairo::Format::Rgb24, w, h) else { return };
    let stride = usize::try_from(surface.stride()).unwrap_or(0);
    if let Ok(mut data) = surface.data() {
        for y in 0..cv.h {
            let row = &cv.px[y * cv.w..(y + 1) * cv.w];
            let out = &mut data[y * stride..y * stride + cv.w * 4];
            for (o, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(row) {
                o.copy_from_slice(&p.to_ne_bytes());
            }
        }
    }
    let _ = cr.set_source_surface(&surface, 0.0, 0.0);
    let _ = cr.paint();
}
