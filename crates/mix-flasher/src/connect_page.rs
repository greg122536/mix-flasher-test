//! The "Program a device" tab's first part: choose a board, see where to plug it in, and let
//! Mix Flasher spot it. Steps are skipped when the board is already there; wrong boards, wrong
//! modes and permission problems are explained with a picture of what to do.

use adw::prelude::*;
use fb_core::connect::{self, Board, Highlight, Status, Step};
use fb_core::devices::Device;
use fb_core::pictures::board_svg;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

struct PageState {
    board: Board,
    firmware: bool,
    /// When we started waiting for this board (reset on every change of choice).
    since: Instant,
    /// What's drawn now, so the page only rebuilds when something changes.
    shown: Option<(Status, Highlight)>,
    /// A step the user clicked, to show its picture.
    picked: Option<Highlight>,
    devices: Vec<Device>,
}

pub struct ConnectPage {
    pub widget: gtk::ScrolledWindow,
    state: Rc<RefCell<PageState>>,
    picture: gtk::Picture,
    headline: gtk::Label,
    detail: gtk::Label,
    steps: gtk::ListBox,
    flash_steps: gtk::ListBox,
    cable: gtk::Label,
}

fn texture(board: Board, h: Highlight) -> Option<gdk::Texture> {
    gdk::Texture::from_bytes(&glib::Bytes::from_owned(board_svg(board, h).into_bytes())).ok()
}

fn step_row(n: usize, step: &Step, done: bool) -> adw::ActionRow {
    let row = adw::ActionRow::builder().use_markup(false).title(step.text).title_lines(0).activatable(true).build();
    let badge = gtk::Label::builder().label(if done { "\u{2713}".to_string() } else { n.to_string() }).width_chars(2).build();
    badge.add_css_class(if done { "success" } else { "accent" });
    badge.add_css_class("title-4");
    row.add_prefix(&badge);
    if done {
        row.add_css_class("dim-label");
    }
    row
}

impl ConnectPage {
    pub fn new() -> Rc<ConnectPage> {
        let state = Rc::new(RefCell::new(PageState { board: Board::Esp32S3, firmware: true, since: Instant::now(), shown: None, picked: None, devices: Vec::new() }));

        let names: Vec<&str> = Board::ALL.iter().map(|b| b.name()).collect();
        let choose = gtk::DropDown::from_strings(&names);
        let firmware = gtk::Switch::builder().active(true).valign(gtk::Align::Center).build();
        let picture = gtk::Picture::builder().can_shrink(true).content_fit(gtk::ContentFit::Contain).height_request(300).build();
        let headline = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["title-2"]).build();
        let detail = gtk::Label::builder().xalign(0.0).wrap(true).selectable(true).build();
        let cable = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        let steps = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let flash_steps = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        top.append(&gtk::Label::new(Some("Board")));
        top.append(&choose);
        let fw_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        fw_box.set_hexpand(true);
        fw_box.set_halign(gtk::Align::End);
        fw_box.append(&gtk::Label::new(Some("Installing firmware (off: just sending code)")));
        fw_box.append(&firmware);
        top.append(&fw_box);

        let col = gtk::Box::new(gtk::Orientation::Vertical, 14);
        col.set_margin_top(18);
        col.set_margin_bottom(18);
        col.set_margin_start(18);
        col.set_margin_end(18);
        let clamp = adw::Clamp::builder().maximum_size(820).child(&col).build();
        col.append(&top);
        col.append(&picture);
        col.append(&headline);
        col.append(&detail);
        col.append(&cable);
        col.append(&steps);
        col.append(&gtk::Label::builder().label("While flashing").xalign(0.0).css_classes(["heading"]).margin_top(8).build());
        col.append(&flash_steps);
        let widget = gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();

        let page = Rc::new(ConnectPage { widget, state, picture, headline, detail, steps, flash_steps, cable });
        {
            let p = page.clone();
            choose.connect_selected_notify(move |dd| {
                let i = usize::try_from(dd.selected()).unwrap_or(0).min(Board::ALL.len() - 1);
                {
                    let mut s = p.state.borrow_mut();
                    s.board = Board::ALL[i];
                    s.since = Instant::now();
                    s.shown = None;
                    s.picked = None;
                }
                p.refresh();
            });
        }
        {
            let p = page.clone();
            firmware.connect_active_notify(move |sw| {
                {
                    let mut s = p.state.borrow_mut();
                    s.firmware = sw.is_active();
                    s.shown = None;
                }
                p.refresh();
            });
        }
        page.refresh();
        page
    }

    /// New device list from the app's regular scan.
    pub fn set_devices(&self, devs: &[Device]) {
        self.state.borrow_mut().devices = devs.to_vec();
        self.refresh();
    }

    /// Rebuilds the page if what it should show has changed. Cheap to call every second.
    pub fn refresh(self: &ConnectPage) {
        let (board, status, picked) = {
            let s = self.state.borrow();
            let status = connect::assess(s.board, &s.devices, s.since.elapsed().as_secs_f64(), s.firmware);
            (s.board, status, s.picked)
        };
        let (headline, detail, steps, main_hl): (String, String, Vec<(Step, bool)>, Highlight) = match &status {
            Status::WaitingForPlug => ("Plug in your board".into(), "Mix Flasher spots it by itself as soon as it's plugged in.".into(), board.plug_steps().iter().map(|s| (*s, false)).collect(), Highlight::Port),
            Status::NothingYet { tips } => (
                "Still nothing plugged in".into(),
                tips.iter().map(|t| format!("\u{2022} {t}")).collect::<Vec<_>>().join("\n"),
                board.plug_steps().iter().map(|s| (*s, false)).collect(),
                Highlight::Port,
            ),
            Status::Ready { name, port } => (
                format!("\u{2713} {} is plugged in and ready", board.name()),
                format!("Found: {name}{}. The plug-in steps are done, so they're ticked off.", port.as_ref().map_or(String::new(), |p| format!(" ({p})"))),
                board.plug_steps().iter().map(|s| (*s, true)).collect(),
                Highlight::None,
            ),
            Status::ReadyToCheck { name, port, note } => (
                "\u{2713} A board is plugged in".into(),
                format!("Found: {name}{}. {note}", port.as_ref().map_or(String::new(), |p| format!(" ({p})"))),
                board.plug_steps().iter().map(|s| (*s, true)).collect(),
                Highlight::None,
            ),
            Status::WrongMode { name, fix } => (
                "Plugged in, but in the wrong mode".into(),
                format!("Found: {name}. Do this to fix it:"),
                fix.iter().map(|s| (*s, false)).collect(),
                fix.iter().find(|s| s.highlight != Highlight::None).map_or(Highlight::Port, |s| s.highlight),
            ),
            Status::WrongDevice { found, note } => (
                "That's not the board you chose".into(),
                format!("Plugged in: {}.\n{note}", found.join(", ")),
                board.plug_steps().iter().map(|s| (*s, false)).collect(),
                Highlight::Port,
            ),
            Status::NoPermission { name } => (
                "Found it, but Mix Flasher can't open it yet".into(),
                format!("Found: {name}.\n{}", connect::PERMISSION_FIX.iter().map(|t| format!("\u{2022} {t}")).collect::<Vec<_>>().join("\n")),
                Vec::new(),
                Highlight::Port,
            ),
            Status::Several { names } => (
                "More than one board is plugged in".into(),
                format!("Unplug the ones you aren't using, so nothing gets written to the wrong board:\n{}", names.iter().map(|n| format!("\u{2022} {n}")).collect::<Vec<_>>().join("\n")),
                Vec::new(),
                Highlight::Port,
            ),
        };
        let hl = picked.unwrap_or(main_hl);
        {
            let mut s = self.state.borrow_mut();
            if s.shown.as_ref() == Some(&(status.clone(), hl)) {
                return;
            }
            s.shown = Some((status, hl));
        }
        if let Some(t) = texture(board, hl) {
            self.picture.set_paintable(Some(&t));
        }
        self.headline.set_text(&headline);
        self.detail.set_text(&detail);
        self.cable.set_text(&format!("Cable: {}", board.cable()));
        while let Some(c) = self.steps.first_child() {
            self.steps.remove(&c);
        }
        for (i, (step, done)) in steps.iter().enumerate() {
            let row = step_row(i + 1, step, *done);
            let (state, highlight) = (self.state.clone(), step.highlight);
            let picture = self.picture.clone();
            row.connect_activated(move |_| {
                let b = {
                    let mut s = state.borrow_mut();
                    s.picked = Some(highlight);
                    s.board
                };
                if let Some(t) = texture(b, highlight) {
                    picture.set_paintable(Some(&t));
                }
            });
            self.steps.append(&row);
        }
        self.steps.set_visible(!steps.is_empty());
        while let Some(c) = self.flash_steps.first_child() {
            self.flash_steps.remove(&c);
        }
        for (i, step) in board.flash_steps().iter().enumerate() {
            let row = step_row(i + 1, step, false);
            let (state, highlight, picture) = (self.state.clone(), step.highlight, self.picture.clone());
            row.connect_activated(move |_| {
                let b = {
                    let mut s = state.borrow_mut();
                    s.picked = Some(highlight);
                    s.board
                };
                if let Some(t) = texture(b, highlight) {
                    picture.set_paintable(Some(&t));
                }
            });
            self.flash_steps.append(&row);
        }
    }
}
