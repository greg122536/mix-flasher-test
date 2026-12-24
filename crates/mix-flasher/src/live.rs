//! The Live view window: what the sensors see, in the room you've laid out.
//!
//! Sensors send to this computer over the home network (UDP 5005, home addresses only). The picture
//! comes from fb-core's renderer, the same one the Raspberry Pi hub uses.

use adw::prelude::*;
use fb_core::render::Canvas;
use fb_core::tomography::Detail;
use fb_core::room::{self, Item, Kind, Node, Preset, View, V3};
use fb_core::ruview::{sender_allowed, UDP_PORT};
use fb_core::learn::{self, Learner};
use fb_core::spaces::{self, Store};
use std::collections::BTreeMap;
use fb_core::lan::{self, LanDevice};
use fb_core::locate::DeviceKind;
use fb_core::sensing::{demo_packets, Hub};
use gtk::{cairo, gdk, glib};
use std::cell::RefCell;
use std::net::UdpSocket;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[path = "live_spaces.rs"]
mod live_spaces;

#[derive(Clone, Copy, PartialEq)]
enum Sel {
    None,
    Item(usize),
    Node(usize),
}

/// The window's state. It dereferences to the space being looked at, so `room`, `hub`,
/// `learner` and the rest mean that space's.
struct State {
    spaces: Vec<live_spaces::Open>,
    cur: usize,
    /// None if the saved spaces couldn't be opened: nothing is written then.
    store: Option<Store>,
    /// Checks every packet (address pinning) before it goes to a space's hub.
    gate: Hub,
    /// Sensors on no plan: the space they were first heard in.
    heard_in: BTreeMap<u8, String>,
    /// Showing every space side by side.
    home: bool,
    /// A click on the plan adds a tree.
    planting: bool,
    view: View,
    /// The last orbit view, to return to from plan or walk.
    orbit: View,
    demo: bool,
    socket: Option<UdpSocket>,
    socket_note: String,
    sel: Sel,
    drag_from_view: View,
    drag_from_pos: (f32, f32),
    start: Instant,
    size: (f32, f32),
    last_learn: f64,
    last_save: f64,
    /// Build the room from what's learned (size and furniture) without asking.
    auto_build: bool,
    /// True while widgets are being refilled, so that doesn't count as a pick.
    syncing: bool,
}

impl std::ops::Deref for State {
    type Target = live_spaces::Open;
    fn deref(&self) -> &Self::Target {
        &self.spaces[self.cur]
    }
}

impl std::ops::DerefMut for State {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.spaces[self.cur]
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
        if let Some(s) = self.socket.take() {
            let mut buf = [0u8; 4096];
            for _ in 0..2000 {
                match s.recv_from(&mut buf) {
                    Ok((n, from)) if sender_allowed(from.ip()) => {
                        if let Some(id) = self.gate.accept(&buf[..n], now, from.ip()) {
                            self.route(id, &buf[..n], now);
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            self.socket = Some(s);
        }
        if self.demo {
            for o in &mut self.spaces {
                for p in demo_packets(&o.room, now) {
                    o.hub.ingest(&p, now, "demo");
                }
            }
        }
    }

    fn render(&mut self, w: i32, h: i32) -> Canvas {
        let (wu, hu) = (usize::try_from(w.max(1)).unwrap_or(1), usize::try_from(h.max(1)).unwrap_or(1));
        let now = self.now();
        let mut lives = Vec::with_capacity(self.spaces.len());
        for o in &mut self.spaces {
            let mut live = o.hub.live(&o.room, now);
            o.people.clone_from(&live.people);
            // If your label disappears (the tracker lost you for a moment), stay with whoever is
            // now closest to where you were.
            if let Some(id) = o.me {
                if let Some(p) = live.people.iter().find(|p| p.id == id) {
                    o.me_at = Some(p.at);
                } else if let Some(last) = o.me_at {
                    if let Some(p) = live.people.iter().filter(|p| (p.at.x - last.x).hypot(p.at.z - last.z) < 2.5).min_by(|a, b| (a.at.x - last.x).hypot(a.at.z - last.z).total_cmp(&(b.at.x - last.x).hypot(b.at.z - last.z))) {
                        o.me = Some(p.id);
                        o.me_at = Some(p.at);
                    }
                }
            }
            live.me = o.me;
            live.places.clone_from(&o.places);
            live.worn.clone_from(&o.worn);
            lives.push(live);
        }
        if !self.demo {
            self.learn(now);
        }
        let mut cv = Canvas::new(wu, hu);
        self.draw_picture(&mut cv, lives, now);
        cv
    }

    /// Feeds what's sensed to each space's learner; now and then builds the rooms from it.
    fn learn(&mut self, now: f64) {
        #[allow(clippy::cast_possible_truncation)]
        let dt = (now - self.last_learn) as f32;
        if dt < 1.0 {
            return;
        }
        self.last_learn = now;
        for o in &mut self.spaces {
            let seen: Vec<(u32, room::Estimate, f32)> = o.people.iter().map(|p| (p.id, p.at, p.breathing_bpm)).collect();
            o.learner.observe(&seen, now, dt);
            if !seen.is_empty() {
                o.summarise();
            }
        }
        if now - self.last_save >= 60.0 {
            self.last_save = now;
            self.save_learned();
            if self.auto_build {
                let cur = self.cur;
                for i in 0..self.spaces.len() {
                    self.cur = i;
                    self.build_from_learned(0.6);
                }
                self.cur = cur;
            }
        }
    }

    /// Room size and the surer furniture guesses, from what's been learned.
    fn build_from_learned(&mut self, min_sure: f32) -> usize {
        // Outdoors there are no walls or furniture to work out.
        if self.room.outdoor {
            return 0;
        }
        let sensors: Vec<(f32, f32)> = self.room.nodes.iter().map(|n| (n.pos.x, n.pos.z)).collect();
        if let Some((w, d)) = self.learner.room_size(&sensors) {
            if (w - self.room.width).abs() > 0.2 || (d - self.room.depth).abs() > 0.2 {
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
            self.save_room();
        }
        added
    }

    fn learning_text(&self) -> String {
        let hours = self.learner.seconds / 3600.0;
        if self.room.outdoor {
            let n = self.places.len();
            return format!("Learned from {hours:.1} h of sensing, {} stops.\n{n} {} where people keep stopping.\n{OUTDOOR_TEXT}", self.learner.stops.len(), if n == 1 { "place" } else { "places" });
        }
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
        let many = self.spaces.len() > 1;
        let searches: Vec<_> = self.spaces.iter_mut().filter_map(|o| o.hub.search_status(now).map(|st| (o.name.clone(), st))).collect();
        if let Some((_, st)) = searches.first() {
            if st.remaining > 0.0 {
                s.push_str(&format!("SEARCHING: everyone step back from the sensors and keep still. Listening {:.0} s more...\n", st.remaining));
            } else {
                s.push_str("SEARCH RESULT (not a rescue device: call emergency services):\n");
            }
            for (name, st) in &searches {
                if many && !st.findings.is_empty() {
                    s.push_str(&format!(" {name}:\n"));
                }
                for f in &st.findings {
                    let b = f.breathing.map_or(String::new(), |r| format!(" breathing ~{:.0}/min", r.per_min));
                    s.push_str(&format!("  N{} {}{b}: {}\n", f.node, f.check.label(), f.reason));
                }
            }
            s.push('\n');
        }
        if self.spaces.iter().all(|o| o.hub.nodes.is_empty()) {
            s.push_str("No sensors heard yet.\n");
        }
        for o in &self.spaces {
            for (id, n) in &o.hub.nodes {
                let age = now - n.last_seen;
                let state = if age <= fb_core::sensing::LIVE_SECS { format!("{:.0}/s", n.rate) } else { format!("silent {age:.0} s") };
                let place = if many { format!("  [{}]", o.name) } else { String::new() };
                s.push_str(&format!("N{id}  {}  {state}  {} dBm  motion {:.0}%{place}\n", n.via, n.rssi, n.motion * 100.0));
            }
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
        for o in self.spaces.iter().enumerate().filter(|(i, o)| *i != self.cur && !o.people.is_empty()).map(|(_, o)| o) {
            s.push_str(&format!("\nIn {}: {} {}\n", o.name, o.people.len(), if o.people.len() == 1 { "person" } else { "people" }));
            for p in &o.people {
                s.push_str(&format!("  {}\n", p.label()));
            }
        }
        if !self.room.items.iter().any(|i| i.kind == Kind::Router) {
            s.push_str("\nTip: add your WiFi router to the plan where it really is. Then positions come from the radio paths (router to each sensor) and get much better.\n");
        }
        let mut alerts: Vec<String> = self.gate.alerts.iter().filter(|a| now - a.0 < 30.0).map(|a| a.1.clone()).collect();
        for o in &self.spaces {
            alerts.extend(o.hub.alerts.iter().map(|a| if many { format!("{}: {}", o.name, a.1) } else { a.1.clone() }));
        }
        for a in alerts {
            s.push_str(&format!("\u{26a0} {a}\n"));
        }
        if self.gate.bad_packets > 0 {
            s.push_str(&format!("\n{} damaged or unknown packets ignored\n", self.gate.bad_packets));
        }
        s.push('\n');
        s.push_str(&self.socket_note);
        s
    }

    fn selection_text(&self) -> String {
        if self.home {
            return "Whole home view: switch it off to move or add things.".into();
        }
        if self.planting {
            return "Click on the flat plan where a tree really is.".into();
        }
        match self.sel {
            Sel::None => "Plan view: drag furniture and sensors to where they really are.".into(),
            Sel::Item(i) => self.room.items.get(i).map_or(String::new(), |it| format!("Selected: {} ({:.1} \u{d7} {:.1} m)", it.kind.name(), it.w, it.d)),
            Sel::Node(i) => self.room.nodes.get(i).map_or(String::new(), |n| format!("Selected: sensor N{} facing {:.0}\u{b0}", n.id, n.heading)),
        }
    }
}

const OUTDOOR_TEXT: &str = "Trees you add are drawn; sensing only finds people and where they move.";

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

const PI_SCREEN_TEXT: &str = "\
There are two ways.

A. Run it on the Pi

For a Raspberry Pi 3 with a 3.5 inch 480\u{d7}320 SPI touch screen. It works without this computer. \
The files are in the Mix Flasher source folder:
    packaging/pi-hub/README.md (every step in full)
    packaging/pi-hub/mix-flasher-hub.service
    packaging/pi-hub/mix-flasher-hub.conf

1. Turn on the screen. Add to /boot/firmware/config.txt on the Pi, then restart it:
    dtparam=spi=on
    dtoverlay=piscreen,drm,speed=24000000,rotate=90
2. On the Pi, in a copy of the source folder, build it (needs Rust from rustup.rs):
    cargo build --release --locked -p mix-flasher-hub
3. Install the program, its user and its service, as the README shows.
4. Set your sensors to send to the Pi's address, port 5005. They then show there, not here.

B. Keep using this computer

Nothing to set up: leave the sensors sending here and keep this window open.

The same rules apply on either: only your own space, with everyone's agreement. Never use it to \
watch or check up on anyone.";

/// How to have the Live view on a Raspberry Pi's small screen. Only explains: nothing is sent or
/// installed from here.
fn pi_screen_dialog(parent: &gtk::Window) {
    let text = gtk::Label::builder().label(PI_SCREEN_TEXT).wrap(true).xalign(0.0).max_width_chars(70).selectable(true).build();
    let scroller = gtk::ScrolledWindow::builder().child(&text).min_content_height(320).max_content_height(460).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let dialog = adw::AlertDialog::builder().heading("Show this on a Raspberry Pi screen").extra_child(&scroller).build();
    dialog.add_response("close", "Close");
    dialog.set_close_response("close");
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
    let (store, open_spaces, cur, space_note) = live_spaces::load();
    let orbit = room::preset(&open_spaces[cur].room, Preset::Corner);
    let st = Rc::new(RefCell::new(State {
        spaces: open_spaces,
        cur,
        store,
        gate: Hub::default(),
        heard_in: BTreeMap::new(),
        home: false,
        planting: false,
        view: orbit,
        orbit,
        demo: false,
        socket,
        socket_note: socket_note + &space_note,
        sel: Sel::None,
        drag_from_view: orbit,
        drag_from_pos: (0.0, 0.0),
        start: Instant::now(),
        size: (800.0, 600.0),
        last_learn: 0.0,
        last_save: 0.0,
        auto_build: true,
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
                let v = st.borrow().walk_from_here();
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
            let v = room::preset(&st.borrow().view_room(), p);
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
            s.save_room();
            sel_label.set_text(&s.selection_text());
            drop(s);
            area.queue_draw();
        }
    };
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        outdoor.connect_active_notify(move |sw| {
            let mut s = st.borrow_mut();
            if s.syncing || s.room.outdoor == sw.is_active() {
                return;
            }
            s.room.outdoor = sw.is_active();
            // Trees need headroom; a room goes back to an ordinary ceiling.
            s.room.height = if s.room.outdoor { 12.0 } else { 2.5 };
            s.planting = false;
            s.summarise();
            drop(s);
            ae();
        });
    }
    {
        let (st, ae) = (st.clone(), after_edit.clone());
        w_spin.connect_value_changed(move |sp| {
            if st.borrow().syncing {
                return;
            }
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
            if st.borrow().syncing {
                return;
            }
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
            let id = spaces::free_sensor_id(&s.spaces.iter().map(|o| &o.room).collect::<Vec<_>>());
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
                for o in &mut s.spaces {
                    o.hub.nodes.retain(|_, n| n.via != "demo");
                }
            }
        });
    }

    let steady = gtk::Switch::new();
    {
        let st = st.clone();
        steady.connect_active_notify(move |sw| {
            let detail = if sw.is_active() { Detail::Steady } else { Detail::Full };
            st.borrow_mut().spaces.iter_mut().for_each(|o| o.hub.detail = detail);
        });
    }
    let search = gtk::ToggleButton::with_label("Search for people (rescue)");
    {
        let st = st.clone();
        search.connect_toggled(move |b| {
            let mut s = st.borrow_mut();
            let now = s.now();
            if b.is_active() {
                s.spaces.iter_mut().for_each(|o| o.hub.start_search(now));
                b.set_label("Stop search");
            } else {
                s.spaces.iter_mut().for_each(|o| o.hub.stop_search());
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

    let add_sensor = gtk::Button::with_label("Set up a sensor board\u{2026}");
    add_sensor.set_tooltip_text(Some("Put RuView on an ESP32-S3, C6 or C5 and point it at this computer"));
    {
        let side = side.clone();
        add_sensor.connect_clicked(move |_| {
            if let Some(w) = side.root().and_downcast::<gtk::Window>() {
                crate::sensor_setup::open(&w);
            }
        });
    }
    side.append(&add_sensor);
    let wall = gtk::Button::with_label("Wall wire scan\u{2026}");
    wall.set_tooltip_text(Some("Find live mains cables in a wall with the Wall wire finder board (a hint only)"));
    {
        let side = side.clone();
        wall.connect_clicked(move |_| {
            if let Some(w) = side.root().and_downcast::<gtk::Window>() {
                crate::wallscan_page::open(&w);
            }
        });
    }
    side.append(&wall);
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
    let pi = gtk::Button::with_label("Show this on a Raspberry Pi screen");
    {
        let side = side.clone();
        pi.connect_clicked(move |_| {
            if let Some(w) = side.root().and_downcast::<gtk::Window>() {
                pi_screen_dialog(&w);
            }
        });
    }
    side.append(&pi);
    let redraw: Rc<dyn Fn()> = {
        let area = area.clone();
        Rc::new(move || area.queue_draw())
    };
    let (spaces_box, spaces_refresh) = live_spaces::section(&st, redraw);
    side.append(&heading("Spaces"));
    side.append(&spaces_box);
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
    // Outdoors.
    let tree = gtk::ToggleButton::with_label("Add a tree here");
    let outdoor_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    outdoor_box.append(&tree);
    outdoor_box.append(&gtk::Label::builder().label(OUTDOOR_TEXT).xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build());
    side.append(&outdoor_box);
    {
        let (st, plan, sel_label) = (st.clone(), b_plan.clone(), sel_label.clone());
        tree.connect_toggled(move |b| {
            if st.borrow().syncing {
                return;
            }
            st.borrow_mut().planting = b.is_active();
            if b.is_active() {
                plan.set_active(true);
            }
            sel_label.set_text(&st.borrow().selection_text());
        });
    }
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
    let forget = gtk::Button::with_label("Forget what's learned in this space");
    {
        let st = st.clone();
        forget.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.learner = Learner::default();
            s.dismissed.clear();
            s.summarise();
            if let Some(store) = &s.store {
                let _ = store.forget_learned(&s.name);
            }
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
    side.append(&heading("Devices on your network"));
    side.append(&network_section());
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
            if s.view == View::Plan && !s.home {
                let cam = room::camera(&s.room, View::Plan, s.size.0, s.size.1);
                #[allow(clippy::cast_possible_truncation)]
                if let Some((fx, fz)) = cam.plan_to_floor(x as f32, y as f32) {
                    if live_spaces::plant(&mut s, fx, fz) {
                        s.drag_from_pos = (fx, fz);
                        return;
                    }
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
                    let (nx, nz) = (s.drag_from_pos.0 + dx / scale, s.drag_from_pos.1 + dy / scale);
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
                s.save_room();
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
            s.view = match k {
                gdk::Key::w | gdk::Key::Up => s.walk(v, step, 0.0),
                gdk::Key::s | gdk::Key::Down => s.walk(v, -step, 0.0),
                gdk::Key::a => s.walk(v, 0.0, -step),
                gdk::Key::d => s.walk(v, 0.0, step),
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
        let sync = space_widgets(&st, &build_now, &outdoor, &w_spin, &d_spin, &outdoor_box, &tree, &sel_label, &learn_label);
        sync();
        area.add_tick_callback(move |area, _clock| {
            spaces_refresh();
            sync();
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
            s.save_room();
            s.spaces.iter_mut().for_each(|o| o.learner.finish());
            s.save_learned();
            s.socket = None; // frees the port for the next window or the Pi hub
            glib::Propagation::Proceed
        });
    }
    win.present();
    area.grab_focus();
}

/// Keeps the room tools showing the current space (it changes from the dropdown, or by walking
/// through a doorway). Returns the function to call.
#[allow(clippy::too_many_arguments)]
fn space_widgets(st: &Rc<RefCell<State>>, build: &gtk::Button, outdoor: &gtk::Switch, w: &gtk::SpinButton, d: &gtk::SpinButton, outdoor_box: &gtk::Box, tree: &gtk::ToggleButton, sel: &gtk::Label, learned: &gtk::Label) -> impl Fn() + 'static {
    let (st, build, outdoor, w, d) = (st.clone(), build.clone(), outdoor.clone(), w.clone(), d.clone());
    let (outdoor_box, tree, sel, learned) = (outdoor_box.clone(), tree.clone(), sel.clone(), learned.clone());
    let shown = RefCell::new(None);
    move || {
        let now = {
            let s = st.borrow();
            (s.name.clone(), s.room.outdoor, s.home, s.planting, s.room.width, s.room.depth)
        };
        if shown.borrow().as_ref() == Some(&now) {
            return;
        }
        st.borrow_mut().syncing = true;
        let (_, is_outdoor, home, planting, width, depth) = now.clone();
        outdoor.set_active(is_outdoor);
        w.set_value(f64::from(width));
        d.set_value(f64::from(depth));
        outdoor_box.set_visible(is_outdoor && !home);
        // Outdoors there are no walls or furniture to build.
        build.set_visible(!is_outdoor);
        tree.set_active(planting);
        st.borrow_mut().syncing = false;
        sel.set_text(&st.borrow().selection_text());
        learned.set_text(&st.borrow().learning_text());
        *shown.borrow_mut() = Some(now);
    }
}

const NETWORK_TEXT: &str = "Found from this computer's own network table; nothing is scanned or sent \
outside your home network (names may be asked of your router). Only use this on your own network. \
A device appears once this computer has exchanged something with it, so the list can be incomplete. \
Nothing here is saved.";

const CAMERA_TEXT: &str = "Kinds are guesses from the name and maker. \"Possible camera\" is never \
certain, and a camera can be missed or listed as something else. Cameras (wired ones too) are only \
found if they're on the same network as this computer. The sensors don't measure signal strength for \
these devices, so they aren't placed in the room.";

fn kind_icon(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Phone | DeviceKind::Tablet | DeviceKind::Watch => "phone-symbolic",
        DeviceKind::Computer => "computer-symbolic",
        DeviceKind::Tv => "video-display-symbolic",
        DeviceKind::Speaker => "audio-speakers-symbolic",
        DeviceKind::Printer => "printer-symbolic",
        DeviceKind::Camera => "camera-video-symbolic",
        DeviceKind::GameConsole => "input-gaming-symbolic",
        DeviceKind::Router => "network-wireless-symbolic",
        DeviceKind::SmartHome | DeviceKind::Sensor => "network-wired-symbolic",
        DeviceKind::Unknown => "dialog-question-symbolic",
    }
}

fn device_row(d: &LanDevice) -> adw::ActionRow {
    // Names come from the network, so they're never read as markup.
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(d.title())
        .subtitle(format!("{}\n{} \u{b7} not placed", d.guess.kind.label(), d.ip))
        .title_lines(2)
        .subtitle_lines(0)
        .build();
    row.add_prefix(&gtk::Image::from_icon_name(kind_icon(d.guess.kind)));
    row.set_tooltip_text(Some(&format!("Guessed because: {}", d.guess.reason)));
    row
}

/// The "Devices on your network" sidebar section. Looks only when Refresh is pressed.
fn network_section() -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let note = |t: &str| gtk::Label::builder().label(t).xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build();
    let refresh = gtk::Button::with_label("Refresh");
    let status = gtk::Label::builder().label("Press Refresh to look.").xalign(0.0).wrap(true).css_classes(["caption"]).build();
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).visible(false).build();
    section.append(&note(NETWORK_TEXT));
    section.append(&refresh);
    section.append(&status);
    section.append(&list);
    section.append(&note(CAMERA_TEXT));
    refresh.connect_clicked(move |b| {
        b.set_sensitive(false);
        status.set_text("Looking...");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(lan::scan().map(|found| (found, fb_core::locate::system_oui().is_some())));
        });
        let (b, status, list) = (b.clone(), status.clone(), list.clone());
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => Err("Couldn't look: something went wrong.".to_string()),
            };
            list.remove_all();
            match result {
                Ok((found, has_makers)) => {
                    for d in &found {
                        list.append(&device_row(d));
                    }
                    list.set_visible(!found.is_empty());
                    let count = match found.len() {
                        0 => "No devices in the network table yet. Is this computer connected to your home network?".to_string(),
                        1 => "1 device.".to_string(),
                        n => format!("{n} devices."),
                    };
                    let note = if has_makers { "" } else { " No list of device makers is installed (the hwdata package), so kinds and possible cameras are much harder to tell." };
                    status.set_text(&format!("{count}{note}"));
                }
                Err(e) => {
                    list.set_visible(false);
                    status.set_text(&e);
                }
            }
            b.set_sensitive(true);
            glib::ControlFlow::Break
        });
    });
    section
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
