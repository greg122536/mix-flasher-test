//! The Live view's spaces: several rooms or outdoor areas, the whole-home view, walking from one
//! into the next, and the sidebar section that manages them. A child of `live`, kept apart from it.

use super::{Sel, State};
use adw::prelude::*;
use fb_core::learn::{Learner, Place};
use fb_core::render::{draw_spaces, Canvas, Live, PersonView, Scene};
use fb_core::room::{self, Door, Item, Kind, Preset, Room, View};
use fb_core::sensing::Hub;
use fb_core::spaces::{self, NextTo, Rect, Side, Store};
use std::cell::RefCell;
use std::rc::Rc;

/// One space while the window is open: its plan, its own sensors' data and what's been learned.
pub(super) struct Open {
    pub name: String,
    pub room: Room,
    pub learner: Learner,
    pub hub: Hub,
    pub next_to: NextTo,
    /// Guessed items taken off by hand: not added again.
    pub dismissed: Vec<Item>,
    /// Which tracked person is you, and where you were last seen.
    pub me: Option<u32>,
    pub me_at: Option<room::Estimate>,
    /// Who was drawn last frame, for the sidebar.
    pub people: Vec<PersonView>,
    /// Outdoors: where people stop and walk (worked out every few seconds).
    pub places: Vec<Place>,
    pub worn: Vec<(f32, f32, f32)>,
}

impl Open {
    fn new(s: spaces::Space) -> Open {
        let mut o = Open { name: s.name, room: s.room, learner: s.learner, hub: Hub::default(), next_to: s.next_to, dismissed: Vec::new(), me: None, me_at: None, people: Vec::new(), places: Vec::new(), worn: Vec::new() };
        o.summarise();
        o
    }

    pub fn summarise(&mut self) {
        (self.places, self.worn) = if self.room.outdoor { (self.learner.places(), self.learner.worn()) } else { (Vec::new(), Vec::new()) };
    }
}

/// Opens the saved spaces. The note says what went wrong, if anything did; then nothing that
/// couldn't be read is ever written over.
pub(super) fn load() -> (Option<Store>, Vec<Open>, usize, String) {
    let mut note = String::new();
    let store = Store::open(&fb_core::install::Dirs::data()).map_err(|e| note = format!("\nCouldn't open the saved spaces: {e}. Changes won't be saved.")).ok();
    let mut open = Vec::new();
    if let Some(s) = &store {
        for name in s.names() {
            match s.load(&name) {
                Ok(space) => open.push(Open::new(space)),
                Err(e) => note.push_str(&format!("\nCouldn't open \"{name}\": {e}")),
            }
        }
    }
    let cur = store.as_ref().map(Store::current).and_then(|c| open.iter().position(|o| o.name == c)).unwrap_or(0);
    if open.is_empty() {
        open.push(Open::new(spaces::Space { name: spaces::FIRST.into(), room: spaces::first_room(), ..spaces::Space::default() }));
        return (None, open, 0, note);
    }
    (store, open, cur, note)
}

impl State {
    pub(super) fn save_room(&self) {
        if let Some(st) = &self.store {
            let _ = st.save_room(&self.name, &self.room);
        }
    }

    /// Saves every space's learned data.
    pub(super) fn save_learned(&self) {
        if let Some(st) = &self.store {
            for o in &self.spaces {
                let _ = st.save_learned(&o.name, &o.learner);
            }
        }
    }

    fn rooms(&self) -> Vec<&Room> {
        self.spaces.iter().map(|o| &o.room).collect()
    }

    /// Where every space sits, and the doorways between them.
    fn home_plan(&self) -> (Vec<Rect>, Vec<Vec<Door>>) {
        let list: Vec<(&str, f32, f32, &NextTo)> = self.spaces.iter().map(|o| (o.name.as_str(), o.room.width, o.room.depth, &o.next_to)).collect();
        let rects = spaces::layout(&list);
        let outdoor: Vec<bool> = self.spaces.iter().map(|o| o.room.outdoor).collect();
        let doors = spaces::doors(&rects, &outdoor);
        (rects, doors)
    }

    /// What the camera looks at: this space, or a box round the whole home.
    pub(super) fn view_room(&self) -> Room {
        if !self.home {
            return self.room.clone();
        }
        let (rects, _) = self.home_plan();
        let mut r = Room { width: 1.0, depth: 1.0, ..Room::default() };
        for (at, o) in rects.iter().zip(&self.spaces) {
            r.width = r.width.max(at.x + at.w);
            r.depth = r.depth.max(at.z + at.d);
            r.height = r.height.max(o.room.height.min(6.0));
            // So the camera stands back far enough for any trees.
            if o.room.outdoor {
                r.items.extend(o.room.items.iter().filter(|i| i.kind == Kind::Tree).copied());
            }
        }
        r.outdoor = self.spaces.iter().any(|o| o.room.outdoor);
        r
    }

    pub(super) fn walk_from_here(&self) -> View {
        let v = room::walk_start(&self.room);
        match v {
            View::Walk { x, z, yaw, pitch } if self.home => {
                let at = self.home_plan().0[self.cur];
                View::Walk { x: x + at.x, z: z + at.z, yaw, pitch }
            }
            v => v,
        }
    }

    /// Walks, going through doorways into the next space.
    pub(super) fn walk(&mut self, v: View, forward: f32, right: f32) -> View {
        if !matches!(v, View::Walk { .. }) {
            return v;
        }
        let (rects, doors) = self.home_plan();
        let off = if self.home { (0.0, 0.0) } else { (rects[self.cur].x, rects[self.cur].z) };
        let rooms = self.rooms();
        let next = v.step_with(|x, z| spaces::walkable(&rooms, &rects, &doors, x + off.0, z + off.1, room::BODY), forward, right);
        let View::Walk { x, z, yaw, pitch } = next else { return next };
        let (gx, gz) = (x + off.0, z + off.1);
        match spaces::space_at(&rects, gx, gz) {
            Some(i) if i != self.cur => {
                self.switch_to(i);
                self.orbit = room::preset(&self.view_room(), Preset::Corner);
                if self.home { next } else { View::Walk { x: gx - rects[i].x, z: gz - rects[i].z, yaw, pitch } }
            }
            _ => next,
        }
    }

    /// Makes space `i` the one being looked at and edited.
    pub(super) fn switch_to(&mut self, i: usize) {
        if i >= self.spaces.len() {
            return;
        }
        self.cur = i;
        self.sel = Sel::None;
        self.planting = false;
        if let Some(st) = &self.store {
            let _ = st.set_current(&self.name);
        }
    }

    /// Points the camera at the current space (or the whole home) afresh.
    pub(super) fn frame_view(&mut self) {
        let room = self.view_room();
        self.orbit = room::preset(&room, Preset::Corner);
        self.view = match self.view {
            View::Plan => View::Plan,
            View::Walk { .. } => self.walk_from_here(),
            View::Orbit { .. } => self.orbit,
        };
    }

    /// Which space a sensor's data belongs to: the one whose plan has it; otherwise the one that
    /// was on screen when it was first heard (so looking elsewhere doesn't move its people).
    fn space_for(&mut self, id: u8) -> usize {
        if let Some(i) = self.spaces.iter().position(|o| o.room.nodes.iter().any(|n| n.id == id)) {
            return i;
        }
        let here = self.name.clone();
        let first = self.heard_in.entry(id).or_insert(here);
        self.spaces.iter().position(|o| o.name == *first).unwrap_or(self.cur)
    }

    /// Hands a packet that passed the checks to its space's hub.
    pub(super) fn route(&mut self, id: u8, bytes: &[u8], now: f64) {
        let i = self.space_for(id);
        for (j, o) in self.spaces.iter_mut().enumerate() {
            if j != i {
                o.hub.nodes.remove(&id);
            }
        }
        self.spaces[i].hub.ingest(bytes, now, "wifi");
    }

    /// Draws this space, or all of them side by side, from each one's own sensors.
    pub(super) fn draw_picture(&self, cv: &mut Canvas, mut lives: Vec<Live>, now: f64) {
        let spoofs: Vec<String> = self.gate.alerts.iter().filter(|a| now - a.0 < 30.0).map(|a| a.1.clone()).collect();
        let (rects, doors) = self.home_plan();
        // Warnings from other rooms show too: a fall matters wherever you're looking.
        for (i, live) in lives.iter_mut().enumerate() {
            if i != self.cur {
                for a in &mut live.alerts {
                    *a = format!("{}: {a}", self.spaces[i].name);
                }
            }
            if self.demo {
                live.banner = Some("DEMO (pretend sensors)".into());
            }
        }
        if let Some(live) = lives.get_mut(self.cur) {
            live.alerts.extend(spoofs);
        }
        let frame = self.view_room();
        #[allow(clippy::cast_possible_truncation)]
        let t = now as f32;
        // Walking draws every space too, so you can look through a doorway into the next one.
        if self.home || matches!(self.view, View::Walk { .. }) {
            // Positions are relative to the whole home, or to the space you're in.
            let off = if self.home { (0.0, 0.0) } else { (rects[self.cur].x, rects[self.cur].z) };
            // "No sensors" only if there are none where you're looking.
            let heard = if self.home { lives.iter().any(|l| l.banner.is_none()) } else { lives.get(self.cur).is_some_and(|l| l.banner.is_none()) };
            let first = if self.home { 0 } else { self.cur };
            for (i, l) in lives.iter_mut().enumerate() {
                if !self.demo && (heard || i != first) {
                    l.banner = None;
                }
            }
            let many = self.home && self.spaces.len() > 1;
            let scenes: Vec<Scene> = self.spaces.iter().zip(&lives).enumerate().map(|(i, (o, live))| Scene { room: &o.room, live, at: (rects[i].x - off.0, rects[i].z - off.1), doors: &doors[i], name: many.then_some(o.name.as_str()) }).collect();
            draw_spaces(cv, &frame, self.view, &scenes, t);
        } else {
            let others: Vec<String> = lives.iter().enumerate().filter(|(i, _)| *i != self.cur).flat_map(|(_, l)| l.alerts.clone()).collect();
            let mut live = lives.swap_remove(self.cur);
            live.alerts.extend(others);
            draw_spaces(cv, &frame, self.view, &[Scene { room: &self.room, live: &live, at: (0.0, 0.0), doors: &doors[self.cur], name: None }], t);
        }
    }
}

/// A dialog with one text box; `done` gets what was typed and may return why it can't be used.
fn ask_name(near: &gtk::Box, title: &str, start: &str, ok: &str, done: impl Fn(&str) -> Result<(), String> + 'static, report: &gtk::Label) {
    let entry = gtk::Entry::builder().text(start).max_length(32).activates_default(true).build();
    let dialog = adw::AlertDialog::builder().heading(title).extra_child(&entry).build();
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", ok)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_focus(Some(&entry));
    dialog.set_close_response("cancel");
    let report = report.clone();
    dialog.connect_response(None, move |_, resp| {
        if resp == "ok" {
            report.set_text(&done(&entry.text()).err().unwrap_or_default());
        }
    });
    dialog.present(near.root().as_ref());
}

impl State {
    fn add_space(&mut self, name: &str) -> Result<(), String> {
        let store = self.store.clone().ok_or("Spaces can't be saved, so none can be added.")?;
        let name = store.add(name).map_err(|e| e.to_string())?;
        let mut o = Open::new(store.load(&name).map_err(|e| e.to_string())?);
        o.hub.detail = self.hub.detail;
        o.hub.search_started = self.hub.search_started;
        self.spaces.push(o);
        self.switch_to(self.spaces.len() - 1);
        self.frame_view();
        Ok(())
    }

    fn rename_space(&mut self, new: &str) -> Result<(), String> {
        let store = self.store.clone().ok_or("Spaces can't be saved, so they can't be renamed.")?;
        let old = self.name.clone();
        let new = store.rename(&old, new).map_err(|e| e.to_string())?;
        for o in &mut self.spaces {
            if let Some((a, _)) = &mut o.next_to {
                if *a == old {
                    a.clone_from(&new);
                }
            }
        }
        self.heard_in.values_mut().filter(|v| **v == old).for_each(|v| v.clone_from(&new));
        self.name.clone_from(&new);
        let _ = store.set_current(&new);
        Ok(())
    }

    fn remove_space(&mut self) -> Result<(), String> {
        let store = self.store.clone().ok_or("Spaces can't be saved, so none can be removed.")?;
        if self.spaces.len() <= 1 {
            return Err("There has to be at least one space.".into());
        }
        let name = self.name.clone();
        store.remove(&name).map_err(|e| e.to_string())?;
        self.spaces.remove(self.cur);
        for o in &mut self.spaces {
            if o.next_to.as_ref().is_some_and(|n| n.0 == name) {
                o.next_to = None;
            }
        }
        self.heard_in.retain(|_, v| *v != name);
        self.switch_to(0);
        self.frame_view();
        Ok(())
    }

    fn place(&mut self, next_to: NextTo) {
        if let Some((other, _)) = &next_to {
            let links: Vec<(&str, &NextTo)> = self.spaces.iter().map(|o| (o.name.as_str(), &o.next_to)).collect();
            // Swapping who is next to whom: the other one lets go first.
            if spaces::makes_loop(&links, &self.name, other) {
                let other = other.clone();
                if let Some(o) = self.spaces.iter_mut().find(|o| o.name == other) {
                    o.next_to = None;
                    if let Some(st) = &self.store {
                        let _ = st.save_next_to(&other, &None);
                    }
                }
            }
        }
        if let Some(st) = &self.store {
            let _ = st.save_next_to(&self.name, &next_to);
        }
        self.next_to = next_to;
    }

    fn bring_sensor(&mut self, id: u8) {
        let cur = self.cur;
        let before: Vec<usize> = self.spaces.iter().map(|o| o.room.nodes.len()).collect();
        let mut rooms: Vec<&mut Room> = self.spaces.iter_mut().map(|o| &mut o.room).collect();
        spaces::move_sensor(&mut rooms, cur, id);
        self.heard_in.remove(&id);
        if let Some(st) = &self.store {
            for (i, o) in self.spaces.iter().enumerate() {
                if i == cur || o.room.nodes.len() != before[i] {
                    let _ = st.save_room(&o.name, &o.room);
                }
            }
        }
        for (i, o) in self.spaces.iter_mut().enumerate() {
            if i != cur {
                o.hub.nodes.remove(&id);
            }
        }
        self.sel = Sel::None;
    }
}

/// Where this space sits, in words.
fn placed_text(s: &State) -> String {
    let next = match &s.next_to {
        Some((o, side @ (Side::Left | Side::Right))) => format!("On the {} of {o}.", side.word()),
        Some((o, side)) => format!("{} {o} on the plan.", if *side == Side::Above { "Above" } else { "Below" }),
        None => "Not placed next to another space.".to_string(),
    };
    let ids: Vec<String> = s.room.nodes.iter().map(|n| format!("N{}", n.id)).collect();
    let sensors = if ids.is_empty() { "none yet".to_string() } else { ids.join(", ") };
    format!("{next}\nSensors here: {sensors}.")
}

fn place_dialog(near: &gtk::Box, st: &Rc<RefCell<State>>, changed: Rc<dyn Fn()>) {
    let (name, now_next, others) = {
        let s = st.borrow();
        (s.name.clone(), s.next_to.clone(), s.spaces.iter().map(|o| o.name.clone()).filter(|n| *n != s.name).collect::<Vec<_>>())
    };
    if others.is_empty() {
        return;
    }
    let sides = gtk::DropDown::from_strings(&["Not next to anything", "On the left of", "On the right of", "Above", "Below"]);
    let refs: Vec<&str> = others.iter().map(String::as_str).collect();
    let which = gtk::DropDown::from_strings(&refs);
    if let Some((o, side)) = now_next {
        sides.set_selected(1 + u32::try_from(Side::ALL.iter().position(|x| *x == side).unwrap_or(0)).unwrap_or(0));
        which.set_selected(u32::try_from(others.iter().position(|x| *x == o).unwrap_or(0)).unwrap_or(0));
    }
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.append(&sides);
    body.append(&which);
    let dialog = adw::AlertDialog::builder().heading(format!("Where is {name}?")).body("Spaces that share a wall get a doorway in it, so you can walk through.").extra_child(&body).build();
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", "Place it")]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("cancel");
    let st = st.clone();
    dialog.connect_response(None, move |_, resp| {
        if resp == "ok" {
            let side = (sides.selected() as usize).checked_sub(1).and_then(|i| Side::ALL.get(i).copied());
            let next = side.and_then(|s| others.get(which.selected() as usize).map(|o| (o.clone(), s)));
            let mut s = st.borrow_mut();
            s.place(next);
            s.frame_view();
            drop(s);
            changed();
        }
    });
    dialog.present(near.root().as_ref());
}

/// The "Spaces" sidebar section, and a function to call often to keep it up to date.
/// `redraw` redraws the picture.
pub(super) fn section(st: &Rc<RefCell<State>>, redraw: Rc<dyn Fn()>) -> (gtk::Box, Rc<dyn Fn()>) {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let caption = |t: &str| gtk::Label::builder().label(t).xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build();
    let pick = gtk::DropDown::from_strings(&[]);
    pick.set_hexpand(true);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let add = gtk::Button::with_label("Add");
    let rename = gtk::Button::with_label("Rename");
    let remove = gtk::Button::with_label("Remove");
    for b in [&add, &rename, &remove] {
        buttons.append(b);
    }
    let next_to = gtk::Button::with_label("Put it next to...");
    let home = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let home_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    home_row.append(&gtk::Label::builder().label("Whole home view").xalign(0.0).hexpand(true).build());
    home_row.append(&home);
    let info = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["caption"]).build();
    let report = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["caption", "warning"]).build();
    let bring_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let bring_id = gtk::SpinButton::with_range(1.0, 255.0, 1.0);
    let bring = gtk::Button::with_label("Bring here");
    bring_row.append(&gtk::Label::builder().label("Sensor N").xalign(0.0).hexpand(true).build());
    bring_row.append(&bring_id);
    bring_row.append(&bring);
    section.append(&pick);
    section.append(&buttons);
    section.append(&next_to);
    section.append(&home_row);
    section.append(&info);
    section.append(&bring_row);
    section.append(&report);
    section.append(&caption("Each space has its own plan, sensors and learned data. A sensor belongs to the space whose plan it's on; one that's on no plan stays with the space you were on when it was first heard. People appear only in the space whose sensors pick them up."));

    // Fills the widgets from the state, when the state has changed.
    let shown = Rc::new(RefCell::new((Vec::<String>::new(), usize::MAX)));
    let refresh: Rc<dyn Fn()> = {
        let (st, pick, info, remove, next_to) = (st.clone(), pick.clone(), info.clone(), remove.clone(), next_to.clone());
        Rc::new(move || {
            let (names, cur, text) = {
                let s = st.borrow();
                (s.spaces.iter().map(|o| o.name.clone()).collect::<Vec<_>>(), s.cur, placed_text(&s))
            };
            if info.text() != text {
                info.set_text(&text);
            }
            if *shown.borrow() != (names.clone(), cur) {
                let was = std::mem::replace(&mut st.borrow_mut().syncing, true);
                if shown.borrow().0 != names {
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                    pick.set_model(Some(&gtk::StringList::new(&refs)));
                }
                pick.set_selected(u32::try_from(cur).unwrap_or(0));
                remove.set_sensitive(names.len() > 1);
                next_to.set_sensitive(names.len() > 1);
                st.borrow_mut().syncing = was;
                *shown.borrow_mut() = (names, cur);
            }
        })
    };
    let changed: Rc<dyn Fn()> = {
        let (refresh, redraw) = (refresh.clone(), redraw.clone());
        Rc::new(move || {
            refresh();
            redraw();
        })
    };
    {
        let (st, changed) = (st.clone(), changed.clone());
        pick.connect_selected_notify(move |d| {
            let i = d.selected() as usize;
            let mut s = st.borrow_mut();
            if s.syncing || i == s.cur || i >= s.spaces.len() {
                return;
            }
            s.switch_to(i);
            s.frame_view();
            drop(s);
            changed();
        });
    }
    {
        let (st, changed, report, near) = (st.clone(), changed.clone(), report.clone(), section.clone());
        add.connect_clicked(move |_| {
            let (st, changed) = (st.clone(), changed.clone());
            ask_name(&near, "Add a space", "", "Add", move |name| {
                let r = st.borrow_mut().add_space(name);
                changed();
                r
            }, &report);
        });
    }
    {
        let (st, changed, report, near) = (st.clone(), changed.clone(), report.clone(), section.clone());
        rename.connect_clicked(move |_| {
            let start = st.borrow().name.clone();
            let (st, changed) = (st.clone(), changed.clone());
            ask_name(&near, "Rename this space", &start, "Rename", move |name| {
                let r = st.borrow_mut().rename_space(name);
                changed();
                r
            }, &report);
        });
    }
    {
        let (st, changed, report, near) = (st.clone(), changed.clone(), report.clone(), section.clone());
        remove.connect_clicked(move |_| {
            let name = st.borrow().name.clone();
            let dialog = adw::AlertDialog::builder().heading(format!("Remove {name}?")).body("Its plan and everything learned there are deleted from this computer. This can't be undone.").build();
            dialog.add_responses(&[("cancel", "Cancel"), ("remove", "Remove")]);
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
            dialog.set_close_response("cancel");
            let (st, changed, report) = (st.clone(), changed.clone(), report.clone());
            dialog.connect_response(None, move |_, resp| {
                if resp == "remove" {
                    let r = st.borrow_mut().remove_space();
                    report.set_text(&r.err().unwrap_or_default());
                    changed();
                }
            });
            dialog.present(near.root().as_ref());
        });
    }
    {
        let (st, changed, near) = (st.clone(), changed.clone(), section.clone());
        next_to.connect_clicked(move |_| place_dialog(&near, &st, changed.clone()));
    }
    {
        let (st, changed) = (st.clone(), changed.clone());
        home.connect_active_notify(move |sw| {
            let mut s = st.borrow_mut();
            s.home = sw.is_active();
            s.sel = Sel::None;
            s.planting = false;
            s.frame_view();
            drop(s);
            changed();
        });
    }
    {
        let (st, changed) = (st.clone(), changed.clone());
        bring.connect_clicked(move |_| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let id = bring_id.value_as_int().clamp(1, 255) as u8;
            st.borrow_mut().bring_sensor(id);
            changed();
        });
    }
    refresh();
    (section, refresh)
}

/// "Add a tree here": while on, a click on the flat plan of an outdoor space plants one.
pub(super) fn plant(s: &mut State, x: f32, z: f32) -> bool {
    if !s.planting || !s.room.outdoor || s.room.items.len() >= room::MAX_ITEMS {
        return false;
    }
    s.room.items.push(Item { w: 2.0, d: 2.0, h: 5.0, ..Item::new(Kind::Tree, x, z) });
    s.room.tidy();
    s.sel = Sel::Item(s.room.items.len() - 1);
    s.save_room();
    true
}
