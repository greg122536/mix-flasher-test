//! The "Flash a BIOS" guide: a step list on the left, one task per screen, and Next only opens
//! when the step is really done (the way Raspberry Pi Imager and balenaEtcher lead people).
//!
//! Steps: what you're working on → 3.3 V check → get it ready → find the chip → clip on and test
//! → back up (three matching reads) → what next (write a file, restore, or stop here).

use adw::prelude::*;
use fb_core::bios::{self, Backup, ChipInfo, Computer, Probe};
use fb_core::devices::{Device, Role};
use fb_core::install::Dirs;
use fb_core::pictures::{bios_svg, BiosPicture};
use fb_core::{deps, runner};
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Computer,
    Check,
    Ready,
    Chip,
    Clip,
    Backup,
    Next,
}

const STEPS: [(Step, &str); 7] = [
    (Step::Computer, "What you're working on"),
    (Step::Check, "Check the programmer (3.3 V)"),
    (Step::Ready, "Get it ready"),
    (Step::Chip, "Find the chip"),
    (Step::Clip, "Clip on and test"),
    (Step::Backup, "Back up"),
    (Step::Next, "What next"),
];

/// From a background job to the page.
enum Msg {
    Line(String),
    Status(String),
    Probed(Result<(String, u64), String>),
    BackedUp(Result<Backup, String>),
    Wrote(Result<String, String>),
    Installed(Result<(), String>),
}

/// A checked file waiting for the typed confirmation: its bytes and where it came from.
type Pending = Rc<RefCell<Option<(Vec<u8>, String)>>>;

#[derive(Default)]
struct St {
    step: Option<Step>,
    reached: Option<Step>,
    computer: Option<&'static Computer>,
    programmer: Option<Device>,
    programmers: usize,
    checked: bool,
    ready: bool,
    /// Which of the computer's chips (0 = the biggest).
    chip_index: usize,
    marking: Option<ChipInfo>,
    probed: Option<(String, u64)>,
    backups: Vec<Backup>,
    busy: bool,
}

pub struct BiosPage {
    pub widget: gtk::Box,
    st: RefCell<St>,
    steps: gtk::ListBox,
    holder: gtk::Box,
    back: gtk::Button,
    next: gtk::Button,
    hint: gtk::Label,
    /// The log and status of whatever job is running on the current screen.
    log: RefCell<Option<gtk::TextView>>,
    status: RefCell<Option<gtk::Label>>,
    bar: RefCell<Option<gtk::ProgressBar>>,
    cancel: Arc<AtomicBool>,
}

fn data_dir() -> PathBuf {
    Dirs::data()
}

fn backup_dir() -> PathBuf {
    Dirs::standard().backups.join("bios")
}

fn flashprog() -> Option<&'static str> {
    ["flashprog", "flashrom"].into_iter().find(|b| deps::on_path(b))
}

fn picture(p: BiosPicture) -> gtk::Picture {
    let pic = gtk::Picture::new();
    if let Ok(t) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bios_svg(p).into_bytes())) {
        pic.set_paintable(Some(&t));
    }
    pic.set_can_shrink(true);
    pic.set_height_request(230);
    pic
}

fn title(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["title-2"]).build()
}

fn para(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).wrap(true).build()
}

fn dim(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["dim-label"]).build()
}

fn boxed() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

fn steps_list(items: &[&str]) -> gtk::ListBox {
    let l = boxed();
    for (i, t) in items.iter().enumerate() {
        let r = adw::ActionRow::builder().title(*t).title_lines(0).use_markup(false).build();
        r.add_prefix(&gtk::Label::builder().label(format!("{}", i + 1)).css_classes(["title-4"]).width_chars(2).build());
        l.append(&r);
    }
    l
}

impl BiosPage {
    pub fn new() -> Rc<BiosPage> {
        let steps = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).width_request(250).build();
        for (_, name) in STEPS {
            let row = gtk::ListBoxRow::new();
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            b.set_margin_top(8);
            b.set_margin_bottom(8);
            b.set_margin_start(8);
            let icon = gtk::Image::from_icon_name("radio-symbolic");
            b.append(&icon);
            b.append(&gtk::Label::builder().label(name).xalign(0.0).wrap(true).build());
            row.set_child(Some(&b));
            steps.append(&row);
        }
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        holder.set_vexpand(true);
        let back = gtk::Button::with_label("Back");
        let next = gtk::Button::with_label("Next");
        next.add_css_class("suggested-action");
        next.add_css_class("pill");
        back.add_css_class("pill");
        let hint = gtk::Label::builder().xalign(1.0).hexpand(true).wrap(true).css_classes(["dim-label"]).build();
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        bar.set_margin_top(10);
        bar.set_margin_bottom(12);
        bar.set_margin_start(16);
        bar.set_margin_end(16);
        bar.append(&back);
        bar.append(&hint);
        bar.append(&next);
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.set_hexpand(true);
        right.append(&holder);
        right.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        right.append(&bar);
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let side = gtk::ScrolledWindow::builder().child(&steps).hscrollbar_policy(gtk::PolicyType::Never).build();
        widget.append(&side);
        widget.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        widget.append(&right);

        let page = Rc::new(BiosPage {
            widget,
            st: RefCell::new(St::default()),
            steps,
            holder,
            back,
            next,
            hint,
            log: RefCell::new(None),
            status: RefCell::new(None),
            bar: RefCell::new(None),
            cancel: Arc::new(AtomicBool::new(false)),
        });
        {
            let p = page.clone();
            page.back.connect_clicked(move |_| p.go(-1));
        }
        {
            let p = page.clone();
            page.next.connect_clicked(move |_| p.go(1));
        }
        {
            let p = page.clone();
            page.steps.connect_row_activated(move |_, row| {
                let i = usize::try_from(row.index()).unwrap_or(0);
                let target = STEPS[i].0;
                let (reached, busy) = {
                    let st = p.st.borrow();
                    (st.reached.unwrap_or(Step::Computer), st.busy)
                };
                if !busy && target <= reached {
                    p.show(target);
                } else {
                    p.mark_steps();
                }
            });
        }
        page.show(Step::Computer);
        page
    }

    /// Called every second with what's plugged in.
    pub fn set_devices(self: &Rc<Self>, devs: &[Device]) {
        let progs: Vec<&Device> = devs.iter().filter(|d| d.known.role == Role::BiosProgrammer).collect();
        let now = progs.first().map(|d| (*d).clone());
        let changed = {
            let st = self.st.borrow();
            st.programmer.as_ref().map(Device::key) != now.as_ref().map(Device::key) || st.programmers != progs.len() || st.programmer.as_ref().map(|d| d.accessible) != now.as_ref().map(|d| d.accessible)
        };
        if !changed {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            st.programmers = progs.len();
            if now.is_none() && st.busy {
                // The job itself notices; flashprog fails cleanly when the programmer is gone.
                self.cancel.store(true, Ordering::Relaxed);
            }
            if let Some(d) = &now {
                st.checked = bios::was_checked(&data_dir(), &d.key());
            }
            st.programmer = now;
        }
        let (step, busy) = {
            let st = self.st.borrow();
            (st.step, st.busy)
        };
        // Redraw screens that depend on the programmer, unless a job is running on them.
        if let Some(s) = step {
            if !busy && matches!(s, Step::Check | Step::Clip | Step::Backup | Step::Next | Step::Computer) {
                self.show(s);
            }
        }
    }

    fn go(self: &Rc<Self>, dir: i32) {
        let cur = self.st.borrow().step.unwrap_or(Step::Computer);
        let i = STEPS.iter().position(|(s, _)| *s == cur).unwrap_or(0);
        let j = if dir < 0 { i.saturating_sub(1) } else { (i + 1).min(STEPS.len() - 1) };
        self.show(STEPS[j].0);
    }

    fn mark_steps(&self) {
        let st = self.st.borrow();
        let cur = st.step.unwrap_or(Step::Computer);
        let reached = st.reached.unwrap_or(Step::Computer);
        for (i, (s, _)) in STEPS.iter().enumerate() {
            let Some(row) = self.steps.row_at_index(i32::try_from(i).unwrap_or(0)) else { continue };
            if let Some(icon) = row.child().and_then(|b| b.first_child()).and_downcast::<gtk::Image>() {
                icon.set_icon_name(Some(if *s < cur { "emblem-ok-symbolic" } else if *s == cur { "go-next-symbolic" } else { "radio-symbolic" }));
            }
            row.set_sensitive(*s <= reached);
            if *s == cur {
                self.steps.select_row(Some(&row));
            }
        }
    }

    /// Whether Next may be pressed on `step`, and if not, why.
    fn blocker(&self, step: Step) -> Option<String> {
        let st = self.st.borrow();
        if st.busy {
            return Some("Wait for this step to finish.".into());
        }
        match step {
            Step::Computer if st.computer.is_none() => Some("Choose one to go on.".into()),
            Step::Check if !st.checked => Some("Pass the 3.3 V check to go on.".into()),
            Step::Ready if !st.ready => Some("Tick every item to go on.".into()),
            Step::Chip if st.marking.is_none() => Some("Type the chip's marking to go on.".into()),
            Step::Clip if st.probed.is_none() => Some("Pass the connection test to go on.".into()),
            Step::Backup if !self.has_backup_for_current() => Some("Make the backup to go on.".into()),
            _ => None,
        }
    }

    fn has_backup_for_current(&self) -> bool {
        let st = self.st.borrow();
        st.probed.as_ref().is_some_and(|(_, bytes)| st.backups.iter().any(|b| b.bytes == *bytes))
    }

    fn refresh_buttons(&self) {
        let step = self.st.borrow().step.unwrap_or(Step::Computer);
        let block = self.blocker(step);
        self.next.set_visible(step != Step::Next);
        self.next.set_sensitive(block.is_none());
        self.back.set_sensitive(step != Step::Computer && !self.st.borrow().busy);
        self.hint.set_text(block.as_deref().unwrap_or(""));
    }

    fn show(self: &Rc<Self>, step: Step) {
        {
            let mut st = self.st.borrow_mut();
            st.step = Some(step);
            if st.reached.is_none_or(|r| step > r) {
                st.reached = Some(step);
            }
        }
        *self.log.borrow_mut() = None;
        *self.status.borrow_mut() = None;
        *self.bar.borrow_mut() = None;
        while let Some(c) = self.holder.first_child() {
            self.holder.remove(&c);
        }
        let body = gtk::Box::new(gtk::Orientation::Vertical, 16);
        body.set_margin_top(24);
        body.set_margin_bottom(24);
        body.set_margin_start(24);
        body.set_margin_end(24);
        match step {
            Step::Computer => self.page_computer(&body),
            Step::Check => self.page_check(&body),
            Step::Ready => self.page_ready(&body),
            Step::Chip => self.page_chip(&body),
            Step::Clip => self.page_clip(&body),
            Step::Backup => self.page_backup(&body),
            Step::Next => self.page_next(&body),
        }
        let clamp = adw::Clamp::builder().maximum_size(760).child(&body).build();
        let scroll = gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        self.holder.append(&scroll);
        self.mark_steps();
        self.refresh_buttons();
    }

    fn programmer_banner(&self, body: &gtk::Box) {
        let st = self.st.borrow();
        let (icon, text) = match &st.programmer {
            None => ("dialog-information-symbolic", "CH341A: not plugged in.".to_string()),
            Some(d) if !d.accessible => ("dialog-warning-symbolic", "CH341A found, but Mix Flasher isn't allowed to open it yet. Open Setup, tick \u{201c}Permission for your boards and programmer\u{201d} and press Install selected, then unplug it and plug it back in.".to_string()),
            Some(d) => ("emblem-ok-symbolic", format!("CH341A plugged in (port {}).{}", d.port, if st.programmers > 1 { " More than one is plugged in: unplug the ones you aren't using." } else { "" })),
        };
        let row = adw::ActionRow::builder().title(text).title_lines(0).use_markup(false).build();
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        let l = boxed();
        l.append(&row);
        body.append(&l);
    }

    // ----- 1. What you're working on -----
    fn page_computer(self: &Rc<Self>, body: &gtk::Box) {
        body.append(&title("What are you working on?"));
        body.append(&para("Mix Flasher walks you through every step: checking the programmer, getting the computer ready, clipping on, a connection test and a backup. Nothing is written to any chip unless you ask for it at the very end."));
        self.programmer_banner(body);
        let list = boxed();
        let current = self.st.borrow().computer.map(|c| c.id);
        let mut group: Option<gtk::CheckButton> = None;
        for c in bios::COMPUTERS {
            let radio = gtk::CheckButton::new();
            if let Some(g) = &group {
                radio.set_group(Some(g));
            } else {
                group = Some(radio.clone());
            }
            radio.set_active(current == Some(c.id));
            let sub = if c.chips.is_empty() { c.note.to_string() } else { format!("{} \u{b7} {}", c.chips.iter().map(|b| bios::size_text(*b)).collect::<Vec<_>>().join(" + "), c.note) };
            let row = adw::ActionRow::builder().title(c.name).subtitle(sub).subtitle_lines(0).use_markup(false).activatable_widget(&radio).build();
            row.add_prefix(&radio);
            if c.id == "practice" {
                let tag = gtk::Label::builder().label("Recommended first").css_classes(["accent"]).build();
                row.add_suffix(&tag);
            }
            let p = self.clone();
            radio.connect_toggled(move |r| {
                if r.is_active() {
                    let mut st = p.st.borrow_mut();
                    if st.computer.map(|x| x.id) != Some(c.id) {
                        st.computer = Some(c);
                        st.chip_index = 0;
                        st.marking = None;
                        st.probed = None;
                        st.ready = false;
                        st.reached = Some(Step::Computer);
                    }
                    drop(st);
                    p.mark_steps();
                    p.refresh_buttons();
                }
            });
            list.append(&row);
        }
        body.append(&list);
    }

    // ----- 2. 3.3 V check -----
    fn page_check(self: &Rc<Self>, body: &gtk::Box) {
        body.append(&title("Check the programmer gives 3.3 V"));
        let (prog, checked) = {
            let st = self.st.borrow();
            (st.programmer.clone(), st.checked)
        };
        let Some(d) = prog.filter(|d| d.accessible) else {
            body.append(&para("Plug the CH341A into a USB port, with nothing in its socket and no clip. This screen moves on by itself when it's found."));
            self.programmer_banner(body);
            return;
        };
        if checked {
            let l = boxed();
            let r = adw::ActionRow::builder().title("This programmer passed the 3.3 V check.").subtitle(format!("Remembered for the CH341A on port {}. Press Next.", d.port)).build();
            r.add_prefix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
            l.append(&r);
            body.append(&l);
            return;
        }
        body.append(&para("Many CH341A programmers send 5 V on the data wires even when set to 3.3 V. That can damage the chip and the computer, so this check comes first. It takes two minutes and is only done once per programmer."));
        body.append(&steps_list(&[
            "Leave the CH341A plugged into USB, with nothing in the socket and no clip.",
            "Make sure the yellow jumper is on the pins marked 3.3 V (usually 1-2).",
            "Set your multimeter to DC volts (the 20 V range if it asks).",
            "Black probe in hole 4 of the socket's \u{201c}25\u{201d} area (GND). Keep it there.",
            "Red probe in each hole below in turn, and type what the meter shows.",
        ]));
        let pic_holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pic_holder.append(&picture(BiosPicture::Meter { hole: 8 }));
        body.append(&pic_holder);
        let grid = boxed();
        let mut spins = Vec::new();
        for (hole, name) in bios::VOLT_HOLES {
            let spin = gtk::SpinButton::with_range(0.0, 20.0, 0.01);
            spin.set_digits(2);
            spin.set_value(0.0);
            spin.set_valign(gtk::Align::Center);
            let row = adw::ActionRow::builder().title(format!("Hole {hole}")).subtitle(*name).build();
            row.add_suffix(&spin);
            row.add_suffix(&gtk::Label::new(Some("V")));
            let ph = pic_holder.clone();
            let h = *hole;
            let show = move || {
                while let Some(c) = ph.first_child() {
                    ph.remove(&c);
                }
                ph.append(&picture(BiosPicture::Meter { hole: h }));
            };
            let focus = gtk::EventControllerFocus::new();
            let s2 = show.clone();
            focus.connect_enter(move |_| s2());
            spin.add_controller(focus);
            grid.append(&row);
            spins.push(spin);
        }
        body.append(&grid);
        let result = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let check = gtk::Button::with_label("Check my readings");
        check.add_css_class("pill");
        check.add_css_class("suggested-action");
        check.set_halign(gtk::Align::Start);
        let p = self.clone();
        let r2 = result.clone();
        check.connect_clicked(move |_| {
            let readings: Vec<f32> = spins.iter().map(|s| s.value() as f32).collect();
            match bios::judge_volts(&readings) {
                Ok(()) => {
                    let _ = bios::remember_checked(&data_dir(), &d.key(), &readings);
                    p.st.borrow_mut().checked = true;
                    p.show(Step::Check);
                }
                Err(e) => {
                    r2.set_text(&e);
                    r2.add_css_class("error");
                }
            }
        });
        body.append(&check);
        body.append(&result);
        body.append(&dim("A hole showing about 0 V is fine (that wire is resting low). Anything above 3.6 V stops here."));
    }

    // ----- 3. Get it ready -----
    fn page_ready(self: &Rc<Self>, body: &gtk::Box) {
        let Some(c) = self.st.borrow().computer else { return };
        let practice = c.id == "practice";
        body.append(&title(if practice { "Put the practice chip in" } else { "Get the computer ready" }));
        let items: Vec<&str> = if practice {
            vec!["The CH341A is unplugged from USB while the chip goes in.", "The chip sits in the \u{201c}25\u{201d} area, the dot towards pin 1 as printed on the board, and the lever is closed."]
        } else {
            vec![
                "The computer is shut down (not asleep).",
                "The charger is unplugged.",
                "The main battery is out.",
                "The small coin battery (CMOS) is unplugged, if the computer has one you can reach.",
                "You've held the power button for 10 seconds to drain what's left.",
                "You've touched something metal to get rid of static.",
                "The CH341A is unplugged from USB (it's plugged in only after the clip is on).",
            ]
        };
        let list = boxed();
        let mut boxes = Vec::new();
        let was_ready = self.st.borrow().ready;
        for it in items {
            let cb = gtk::CheckButton::new();
            cb.set_active(was_ready);
            let row = adw::ActionRow::builder().title(it).title_lines(0).use_markup(false).activatable_widget(&cb).build();
            row.add_prefix(&cb);
            list.append(&row);
            boxes.push(cb);
        }
        body.append(&list);
        body.append(&para(c.open_up));
        if !c.note.is_empty() {
            body.append(&dim(c.note));
        }
        let boxes = Rc::new(boxes);
        for cb in boxes.iter() {
            let (p, all) = (self.clone(), boxes.clone());
            cb.connect_toggled(move |_| {
                p.st.borrow_mut().ready = all.iter().all(gtk::CheckButton::is_active);
                p.refresh_buttons();
            });
        }
    }

    // ----- 4. Find the chip -----
    fn page_chip(self: &Rc<Self>, body: &gtk::Box) {
        let (c, idx, marking) = {
            let st = self.st.borrow();
            (st.computer, st.chip_index, st.marking.clone())
        };
        let Some(c) = c else { return };
        let want = c.chips.get(idx).copied();
        body.append(&title(&match want {
            Some(b) if c.chips.len() > 1 => format!("Find the {} chip (chip {} of {})", bios::size_text(b), idx + 1, c.chips.len()),
            _ => "Find the chip".into(),
        }));
        body.append(&para("Read what's printed on top of the chip and type it here, for example W25Q64FV or MX25L3206E. A torch and a phone camera zoomed in help."));
        if idx > 0 {
            body.append(&dim("Moving to the next chip: unplug the CH341A from USB first, then take the clip off the first chip."));
        }
        let entry = gtk::Entry::builder().placeholder_text("Chip marking, e.g. W25Q64FV").build();
        body.append(&entry);
        let result = gtk::Label::builder().xalign(0.0).wrap(true).build();
        body.append(&result);
        let p = self.clone();
        let r2 = result.clone();
        let judge = move |text: &str| {
            let info = bios::chip_from_marking(text);
            let verdict: Result<ChipInfo, String> = match info {
                None if text.trim().is_empty() => Err(String::new()),
                None => Err("Mix Flasher doesn't recognise that marking. Check the letters (0 and O look alike), or pick \u{201c}Another computer\u{201d} if this isn't a 25-series chip.".into()),
                Some(i) if i.low_voltage => Err(format!("{}: this is a 1.8 V chip. The CH341A alone would damage it. You need a 1.8 V adapter between the programmer and the clip.", i.family)),
                Some(i) if want.is_some_and(|w| w != i.bytes) => Err(format!(
                    "{} is {}, but this step is for the {} chip. {}",
                    i.family,
                    bios::size_text(i.bytes),
                    bios::size_text(want.unwrap_or(0)),
                    if c.chips.contains(&i.bytes) { "That's the other chip: find the one that matches first." } else { "Check you're looking at the right chip." }
                )),
                Some(i) => Ok(i),
            };
            match verdict {
                Ok(i) => {
                    r2.set_text(&format!("\u{2714} {}, {} (3.3 V). Press Next.", i.family, bios::size_text(i.bytes)));
                    r2.remove_css_class("error");
                    let mut st = p.st.borrow_mut();
                    if st.marking.as_ref() != Some(&i) {
                        st.probed = None;
                    }
                    st.marking = Some(i);
                }
                Err(e) => {
                    r2.set_text(&e);
                    r2.add_css_class("error");
                    let mut st = p.st.borrow_mut();
                    st.marking = None;
                    st.probed = None;
                }
            }
            p.refresh_buttons();
        };
        if let Some(m) = marking {
            result.set_text(&format!("\u{2714} {}, {} (3.3 V). Press Next.", m.family, bios::size_text(m.bytes)));
        }
        entry.connect_changed(move |e| judge(&e.text()));
    }

    // ----- 5. Clip on and test -----
    fn page_clip(self: &Rc<Self>, body: &gtk::Box) {
        let (c, prog, probed, marking) = {
            let st = self.st.borrow();
            (st.computer, st.programmer.clone(), st.probed.clone(), st.marking.clone())
        };
        let practice = c.is_some_and(|c| c.id == "practice");
        body.append(&title(if practice { "Plug in and test" } else { "Clip on, then plug in" }));
        if !practice {
            body.append(&steps_list(&[
                "With the CH341A still unplugged from USB, put the clip's adapter into the socket: red wire = pin 1, as printed on the board. Close the lever.",
                "Find the dot on the chip. Squeeze the clip, put it square on the chip with the red wire on the dot's corner, and let go. Every tooth on a leg.",
                "Only now plug the CH341A into USB.",
            ]));
            let pics = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            pics.set_homogeneous(true);
            pics.append(&picture(BiosPicture::Socket));
            pics.append(&picture(BiosPicture::ChipAndClip));
            body.append(&pics);
        } else {
            body.append(&para("Plug the CH341A into USB with the practice chip in the socket."));
        }
        self.programmer_banner(body);
        let Some(m) = marking else { return };
        if let Some((name, bytes)) = &probed {
            let l = boxed();
            let r = adw::ActionRow::builder().title(format!("Connection test passed: {name}, {}", bios::size_text(*bytes))).subtitle("Found the same way every time. Press Next.").use_markup(false).build();
            r.add_prefix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
            l.append(&r);
            body.append(&l);
        }
        let Some(tool) = flashprog() else {
            self.install_card(body);
            return;
        };
        let ready = prog.is_some_and(|d| d.accessible);
        let test = gtk::Button::with_label(if probed.is_some() { "Test again" } else { "Test the connection" });
        test.add_css_class("pill");
        if probed.is_none() {
            test.add_css_class("suggested-action");
        }
        test.set_halign(gtk::Align::Start);
        test.set_sensitive(ready);
        body.append(&test);
        self.job_area(body);
        let p = self.clone();
        test.connect_clicked(move |_| p.run_probe(tool, m.bytes));
    }

    fn install_card(self: &Rc<Self>, body: &gtk::Box) {
        body.append(&para("Mix Flasher uses flashprog (or flashrom) to talk to the chip, and it isn't installed yet."));
        let b = gtk::Button::with_label("Install flashprog");
        b.add_css_class("pill");
        b.add_css_class("suggested-action");
        b.set_halign(gtk::Align::Start);
        body.append(&b);
        self.job_area(body);
        let p = self.clone();
        b.connect_clicked(move |_| {
            let Some(tool) = deps::TOOLS.iter().find(|t| t.name == "flashprog") else { return };
            let (tx, rx) = mpsc::channel();
            p.st.borrow_mut().busy = true;
            p.refresh_buttons();
            let t2 = tx.clone();
            std::thread::spawn(move || {
                let res = runner::install_tools(&[tool], |l| {
                    let _ = t2.send(Msg::Line(l.to_string()));
                });
                let _ = tx.send(Msg::Installed(res));
            });
            p.listen(rx);
        });
    }

    /// The status line, progress bar and log under a job's button.
    fn job_area(&self, body: &gtk::Box) {
        let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let bar = gtk::ProgressBar::new();
        bar.set_visible(false);
        let log = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(6).left_margin(6).build();
        let scroll = gtk::ScrolledWindow::builder().child(&log).height_request(140).build();
        let exp = gtk::Expander::builder().label("Details").child(&scroll).build();
        body.append(&status);
        body.append(&bar);
        body.append(&exp);
        *self.status.borrow_mut() = Some(status);
        *self.bar.borrow_mut() = Some(bar);
        *self.log.borrow_mut() = Some(log);
    }

    fn line(&self, l: &str) {
        if let Some(log) = self.log.borrow().as_ref() {
            let buf = log.buffer();
            let mut end = buf.end_iter();
            buf.insert(&mut end, &format!("{l}\n"));
            log.scroll_to_iter(&mut buf.end_iter(), 0.0, false, 0.0, 0.0);
        }
    }

    fn set_status(&self, t: &str) {
        if let Some(s) = self.status.borrow().as_ref() {
            s.set_text(t);
        }
    }

    fn start(self: &Rc<Self>) {
        // Bring the status and progress into view.
        if let Some(sw) = self.holder.first_child().and_downcast::<gtk::ScrolledWindow>() {
            let adj = sw.vadjustment();
            glib::idle_add_local_once(move || adj.set_value(adj.upper()));
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.st.borrow_mut().busy = true;
        if let Some(b) = self.bar.borrow().as_ref() {
            b.set_visible(true);
        }
        self.refresh_buttons();
        self.mark_steps();
    }

    /// Runs the connection test: five probes that must all find the same chip of the marked size.
    fn run_probe(self: &Rc<Self>, tool: &'static str, want: u64) {
        self.start();
        let (tx, rx) = mpsc::channel();
        let cancel = self.cancel.clone();
        std::thread::spawn(move || {
            const TRIES: usize = 5;
            let mut seen: Option<(String, u64)> = None;
            let res = (|| {
                for i in 1..=TRIES {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Stopped: the programmer was unplugged.".to_string());
                    }
                    let _ = tx.send(Msg::Status(format!("Testing the connection ({i} of {TRIES})\u{2026}")));
                    let args = bios::probe_args()?;
                    let t2 = tx.clone();
                    let (_, out) = runner::exec_streaming(tool, &args, None, |l| {
                        let _ = t2.send(Msg::Line(l.to_string()));
                    })
                    .map_err(|e| format!("Couldn't start {tool}: {e}"))?;
                    let probe = bios::parse_probe(&out);
                    let chip = match &probe {
                        Probe::NoProgrammer(why) => return Err(why.clone()),
                        Probe::NotFound => {
                            return Err(format!("The chip didn't answer{}. Check these, then test again:\n\u{2022} {}", if i > 1 { format!(" on try {i}") } else { String::new() }, bios::NOT_FOUND_ADVICE.join("\n\u{2022} ")))
                        }
                        Probe::Several { bytes: None, names } => return Err(format!("flashprog can't tell which chip this is ({}). Check the marking and the clip.", names.join(", "))),
                        p => p.chip().ok_or("no chip")?,
                    };
                    if chip.1 != want {
                        return Err(format!("The chip answered as {} ({}), but its marking says {}. The clip may be on the other chip, or loose. Check and test again.", chip.0, bios::size_text(chip.1), bios::size_text(want)));
                    }
                    match &seen {
                        Some(s) if *s != chip => return Err("The chip answered differently between tries, so the clip isn't steady. Press it on again and test again.".into()),
                        _ => seen = Some(chip),
                    }
                }
                seen.ok_or_else(|| "no answer".to_string())
            })();
            let _ = tx.send(Msg::Probed(res));
        });
        self.listen(rx);
    }

    // ----- 6. Back up -----
    fn page_backup(self: &Rc<Self>, body: &gtk::Box) {
        let (c, idx, probed, backups) = {
            let st = self.st.borrow();
            (st.computer, st.chip_index, st.probed.clone(), st.backups.clone())
        };
        body.append(&title("Back up the chip"));
        body.append(&para("Mix Flasher reads the whole chip three times. The three reads must be exactly the same; then it's saved on this computer with a checksum. Nothing on the chip changes."));
        let Some((chip, bytes)) = probed else {
            body.append(&dim("Pass the connection test first."));
            return;
        };
        if let Some(b) = backups.iter().find(|b| b.bytes == bytes && b.chip == chip) {
            let l = boxed();
            let r = adw::ActionRow::builder().title(format!("Backed up: {}", b.file.display())).subtitle(format!("SHA-256 {}\nKeep a second copy somewhere else too (a USB stick or cloud drive).", b.sha256)).subtitle_lines(0).use_markup(false).build();
            r.add_prefix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
            let open = gtk::Button::builder().label("Open folder").valign(gtk::Align::Center).build();
            open.connect_clicked(|_| open_folder(&backup_dir()));
            r.add_suffix(&open);
            l.append(&r);
            body.append(&l);
            if let Some(c) = c {
                if idx + 1 < c.chips.len() {
                    let other = gtk::Button::with_label(&format!("Now the {} chip", bios::size_text(c.chips[idx + 1])));
                    other.add_css_class("pill");
                    other.add_css_class("suggested-action");
                    other.set_halign(gtk::Align::Start);
                    body.append(&dim("Unplug the CH341A from USB, then move the clip to the other chip."));
                    body.append(&other);
                    let p = self.clone();
                    other.connect_clicked(move |_| {
                        {
                            let mut st = p.st.borrow_mut();
                            st.chip_index += 1;
                            st.marking = None;
                            st.probed = None;
                        }
                        p.show(Step::Chip);
                    });
                }
            }
            return;
        }
        let Some(tool) = flashprog() else {
            self.install_card(body);
            return;
        };
        let go = gtk::Button::with_label("Back up this chip");
        go.add_css_class("pill");
        go.add_css_class("suggested-action");
        go.set_halign(gtk::Align::Start);
        body.append(&go);
        body.append(&dim(&format!("Takes a few minutes for {} (the CH341A is slow). Don't touch the clip while it reads.", bios::size_text(bytes))));
        self.job_area(body);
        let comp = c.map_or("chip", |c| c.id);
        let p = self.clone();
        go.connect_clicked(move |_| p.run_backup(tool, comp, chip.clone(), bytes));
    }

    fn run_backup(self: &Rc<Self>, tool: &'static str, computer: &'static str, chip: String, bytes: u64) {
        self.start();
        let (tx, rx) = mpsc::channel();
        let cancel = self.cancel.clone();
        let stamp = glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d-%H%M%S").ok()).map_or_else(|| "now".into(), |s| s.to_string());
        std::thread::spawn(move || {
            let res = (|| {
                let tmp = Dirs::standard().work.join("bios-reads");
                std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
                let mut hashes = Vec::new();
                let mut first: Option<Vec<u8>> = None;
                for i in 1..=3 {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Stopped: the programmer was unplugged. Nothing was changed on the chip.".to_string());
                    }
                    let _ = tx.send(Msg::Status(format!("Reading {i} of 3\u{2026}")));
                    let file = tmp.join(format!("read-{i}.bin"));
                    let _ = std::fs::remove_file(&file);
                    let args = bios::read_args(&chip, &file)?;
                    let t2 = tx.clone();
                    let (code, out) = runner::exec_streaming(tool, &args, None, |l| {
                        let _ = t2.send(Msg::Line(l.to_string()));
                    })
                    .map_err(|e| format!("Couldn't start {tool}: {e}"))?;
                    if code != 0 {
                        return Err(match bios::parse_probe(&out) {
                            Probe::NoProgrammer(w) => w,
                            _ => "The read stopped partway. Check the clip and try again. Nothing was changed on the chip.".into(),
                        });
                    }
                    let data = std::fs::read(&file).map_err(|e| format!("Couldn't open the read: {e}"))?;
                    bios::check_read(&data, bytes)?;
                    hashes.push(bios::sha256_hex(&data));
                    let _ = std::fs::remove_file(&file);
                    if first.is_none() {
                        first = Some(data);
                    }
                }
                bios::reads_agree(&hashes)?;
                bios::save_backup(&backup_dir(), computer, &chip, &stamp, &first.unwrap_or_default())
            })();
            let _ = tx.send(Msg::BackedUp(res));
        });
        self.listen(rx);
    }

    // ----- 7. What next -----
    fn page_next(self: &Rc<Self>, body: &gtk::Box) {
        let (probed, backups, c) = {
            let st = self.st.borrow();
            (st.probed.clone(), st.backups.clone(), st.computer)
        };
        body.append(&title("Your chip is backed up. What next?"));
        let l = boxed();
        for b in &backups {
            let r = adw::ActionRow::builder().title(b.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).subtitle(format!("{} \u{b7} {}", b.chip, bios::size_text(b.bytes))).use_markup(false).build();
            r.add_prefix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
            l.append(&r);
        }
        body.append(&l);
        let open = gtk::Button::with_label("Open the backups folder");
        open.add_css_class("pill");
        open.set_halign(gtk::Align::Start);
        open.connect_clicked(|_| open_folder(&backup_dir()));
        body.append(&open);
        body.append(&dim("Copy the backups somewhere else too. If anything ever goes wrong, \u{201c}Put a backup back\u{201d} below restores the chip exactly."));

        // Done for now.
        let done = adw::PreferencesGroup::builder().title("Stop here").description("Unplug the CH341A from USB first, then take the clip off. Put the batteries back and close the computer.").build();
        body.append(&done);

        let Some((chip, bytes)) = probed else { return };
        let Some(tool) = flashprog() else { return };
        let idx = self.st.borrow().chip_index;
        let chips: Vec<u64> = c.map(|c| c.chips.to_vec()).unwrap_or_default();

        // Write a firmware file.
        let write = adw::PreferencesGroup::builder()
            .title("Write a firmware file")
            .description(format!(
                "For the chip on the clip now: {chip}, {}. Get the image for your exact model (for Libreboot: libreboot.org, and run its \u{201c}inject\u{201d} step for your model first). {}Mix Flasher checks the file before anything is written.",
                bios::size_text(bytes),
                if chips.len() > 1 { "A full image for this computer is split for you: each chip gets its own part. " } else { "" }
            ))
            .build();
        body.append(&write);
        let build_btn = gtk::Button::with_label("Build my own coreboot\u{2026}");
        let cb_board = c.and_then(|c| fb_core::corebuild::board(c.id));
        if cb_board.is_some() {
            let g = adw::PreferencesGroup::builder()
                .title("Or build your own coreboot")
                .description("Made from your backup, with your choice of how it starts and an optional boot picture. Built in a container, checked, then written here.")
                .build();
            build_btn.add_css_class("pill");
            build_btn.set_halign(gtk::Align::Start);
            g.add(&build_btn);
            body.append(&g);
        } else if let Some(why) = c.and_then(|c| fb_core::corebuild::not_here(c.id)) {
            body.append(&dim(&format!("Building your own coreboot: {why}")));
        }
        let pick = gtk::Button::with_label("Choose the file\u{2026}");
        pick.add_css_class("pill");
        pick.set_halign(gtk::Align::Start);
        write.add(&pick);
        let chosen = gtk::Label::builder().xalign(0.0).wrap(true).build();

        // Put a backup back.
        let restore = adw::PreferencesGroup::builder().title("Put a backup back").description("Writes a saved backup of this same chip, exactly as it was read.").build();
        body.append(&restore);
        let saved = bios::backups_for(&backup_dir(), bytes);
        let names: Vec<String> = saved.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        let model = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let drop = gtk::DropDown::builder().model(&model).build();
        let use_backup = gtk::Button::with_label("Use this backup");
        use_backup.add_css_class("pill");
        let rb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        rb.append(&drop);
        rb.append(&use_backup);
        restore.add(&rb);
        use_backup.set_sensitive(!saved.is_empty());

        // Confirm and go.
        let confirm = gtk::Entry::builder().placeholder_text("Type FLASH to confirm").build();
        let go = gtk::Button::with_label("Write to the chip");
        go.add_css_class("pill");
        go.add_css_class("destructive-action");
        go.set_halign(gtk::Align::Start);
        go.set_sensitive(false);
        body.append(&chosen);
        let confirm_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        confirm_box.append(&dim("Ready to write. This replaces what's on the chip. Your backup stays safe on this computer."));
        confirm_box.append(&confirm);
        confirm_box.append(&go);
        confirm_box.set_visible(false);
        body.append(&confirm_box);
        self.job_area(body);

        let pending: Pending = Rc::new(RefCell::new(None));
        let take = {
            let (pending, chosen, confirm_box, confirm) = (pending.clone(), chosen.clone(), confirm_box.clone(), confirm.clone());
            let chips = chips.clone();
            move |path: &Path, is_backup: bool| {
                let data = match std::fs::read(path) {
                    Ok(d) => d,
                    Err(e) => {
                        chosen.set_text(&format!("Couldn't open it: {e}"));
                        return;
                    }
                };
                let part = if !is_backup && chips.len() > 1 && data.len() as u64 == chips.iter().sum::<u64>() {
                    match bios::split_image(&data, &chips) {
                        Ok(mut parts) if idx < parts.len() => parts.swap_remove(idx),
                        _ => data,
                    }
                } else {
                    data
                };
                let check = if is_backup { if part.len() as u64 == bytes { Ok(()) } else { Err("That backup is for a chip of another size.".to_string()) } } else { bios::check_image(&part, bytes) };
                match check {
                    Ok(()) => {
                        chosen.set_text(&format!("\u{2714} {} checked: right size ({}), SHA-256 {}\u{2026}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bios::size_text(bytes), &bios::sha256_hex(&part)[..16]));
                        chosen.remove_css_class("error");
                        *pending.borrow_mut() = Some((part, path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                        confirm.set_text("");
                        confirm_box.set_visible(true);
                    }
                    Err(e) => {
                        chosen.set_text(&e);
                        chosen.add_css_class("error");
                        *pending.borrow_mut() = None;
                        confirm_box.set_visible(false);
                    }
                }
            }
        };
        let take = Rc::new(take);
        {
            let take = take.clone();
            pick.connect_clicked(move |b| {
                let dialog = gtk::FileDialog::builder().title("Choose the firmware file").build();
                let win = b.root().and_downcast::<gtk::Window>();
                let take = take.clone();
                dialog.open(win.as_ref(), gio::Cancellable::NONE, move |res| {
                    if let Some(p) = res.ok().and_then(|f| f.path()) {
                        take(&p, false);
                    }
                });
            });
        }
        {
            let take = take.clone();
            use_backup.connect_clicked(move |_| {
                if let Some(p) = saved.get(drop.selected() as usize) {
                    take(p, true);
                }
            });
        }
        {
            let go2 = go.clone();
            confirm.connect_changed(move |e| go2.set_sensitive(e.text() == "FLASH"));
        }
        if let Some(cb) = cb_board {
            let take = take.clone();
            let chips = chips.clone();
            build_btn.connect_clicked(move |btn| {
                let take = take.clone();
                crate::corebuild_page::open(btn, cb, chips.clone(), backup_dir(), Rc::new(move |p: PathBuf| take(&p, false)));
            });
        }
        let p = self.clone();
        go.connect_clicked(move |b| {
            b.set_sensitive(false);
            if let Some((data, from)) = pending.borrow_mut().take() {
                p.run_write(tool, chip.clone(), data, from);
            }
        });
    }

    fn run_write(self: &Rc<Self>, tool: &'static str, chip: String, data: Vec<u8>, from: String) {
        if !self.has_backup_for_current() {
            self.set_status("Make a backup of this chip first.");
            return;
        }
        self.start();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = (|| {
                let tmp = Dirs::standard().work.join("bios-reads");
                std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
                // Last checks, with the clip on, right before writing.
                let say = |t: &str| {
                    let _ = tx.send(Msg::Status(t.into()));
                };
                let line = |l: &str| {
                    let _ = tx.send(Msg::Line(l.to_string()));
                };
                say("Checking it's still the same chip\u{2026}");
                let (_, out) = runner::exec_streaming(tool, &bios::probe_args()?, None, line).map_err(|e| format!("Couldn't start {tool}: {e}"))?;
                match bios::parse_probe(&out).chip() {
                    Some((name, bytes)) if bytes == data.len() as u64 && (name == chip || chip.split('/').any(|c| c == name) || name.split('/').any(|n| n == chip)) => {}
                    Some((name, bytes)) => return Err(format!("Nothing was written: the chip now answers as {name} ({}), not the {chip} that was backed up. Check the clip is on the right chip.", bios::size_text(bytes))),
                    None => return Err("Nothing was written: the chip didn't answer. Press the clip on firmly and try again.".into()),
                }
                say("Reading the chip once more to compare it with your backup (about a minute)\u{2026}");
                let now_file = tmp.join("before-write.bin");
                let _ = std::fs::remove_file(&now_file);
                let (code, _) = runner::exec_streaming(tool, &bios::read_args(&chip, &now_file)?, None, line).map_err(|e| format!("Couldn't start {tool}: {e}"))?;
                let now = std::fs::read(&now_file).unwrap_or_default();
                let _ = std::fs::remove_file(&now_file);
                if code != 0 {
                    return Err("Nothing was written: the chip couldn't be read. Press the clip on firmly and try again.".into());
                }
                bios::check_read(&now, data.len() as u64).map_err(|e| format!("Nothing was written. {e}"))?;
                if bios::backup_with(&data_dir(), now.len() as u64, &bios::sha256_hex(&now)).is_none() {
                    return Err("Nothing was written: what's on the chip now doesn't match any saved backup, so it couldn't be put back if something went wrong. Go back to \u{201c}Back up\u{201d} and make a backup of this chip first.".into());
                }
                bios::same_layout(&now, &data).map_err(|e| format!("Nothing was written. {e}"))?;
                if now == data {
                    return Err("Nothing was written: the chip already holds exactly this file.".into());
                }
                let file = tmp.join("to-write.bin");
                std::fs::write(&file, &data).map_err(|e| e.to_string())?;
                let _ = tx.send(Msg::Status("Writing and checking (several minutes; don't touch the clip)\u{2026}".into()));
                let t2 = tx.clone();
                let (code, out) = runner::exec_streaming(tool, &bios::write_args(&chip, &file)?, None, |l| {
                    let _ = t2.send(Msg::Line(l.to_string()));
                })
                .map_err(|e| format!("Couldn't start {tool}: {e}"))?;
                let _ = std::fs::remove_file(&file);
                if code != 0 || !bios::write_verified(&out) {
                    return Err("The write didn't check out. Don't turn the computer on. Leave the clip on, press the clip firmly, and use \u{201c}Put a backup back\u{201d} to restore.".into());
                }
                Ok(format!("Written and checked ({from}). Unplug the CH341A from USB, then take the clip off. If your computer has two chips, do the other one the same way."))
            })();
            let _ = tx.send(Msg::Wrote(res));
        });
        self.listen(rx);
    }

    /// Takes messages from a background job until it ends.
    fn listen(self: &Rc<Self>, rx: mpsc::Receiver<Msg>) {
        let p = self.clone();
        let started = Instant::now();
        let label = Rc::new(RefCell::new(String::new()));
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if let Some(b) = p.bar.borrow().as_ref() {
                b.pulse();
            }
            loop {
                match rx.try_recv() {
                    Ok(Msg::Line(l)) => p.line(&l),
                    Ok(Msg::Status(s)) => *label.borrow_mut() = s,
                    Ok(done) => {
                        p.st.borrow_mut().busy = false;
                        if let Some(b) = p.bar.borrow().as_ref() {
                            b.set_visible(false);
                        }
                        p.finish(done);
                        return glib::ControlFlow::Break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        p.st.borrow_mut().busy = false;
                        p.refresh_buttons();
                        return glib::ControlFlow::Break;
                    }
                }
            }
            let l = label.borrow().clone();
            if !l.is_empty() {
                p.set_status(&format!("{l}  {} s", started.elapsed().as_secs()));
            }
            glib::ControlFlow::Continue
        });
    }

    fn finish(self: &Rc<Self>, m: Msg) {
        match m {
            Msg::Probed(Ok(chip)) => {
                self.st.borrow_mut().probed = Some(chip);
                self.show(Step::Clip);
            }
            Msg::BackedUp(Ok(b)) => {
                self.st.borrow_mut().backups.push(b);
                self.show(Step::Backup);
            }
            Msg::Installed(Ok(())) => {
                let s = self.st.borrow().step.unwrap_or(Step::Clip);
                self.show(s);
            }
            Msg::Wrote(Ok(t)) => {
                self.set_status(&format!("\u{2714} {t}"));
                self.refresh_buttons();
            }
            Msg::Probed(Err(e)) | Msg::BackedUp(Err(e)) | Msg::Wrote(Err(e)) | Msg::Installed(Err(e)) => {
                if let Some(s) = self.status.borrow().as_ref() {
                    s.set_text(&e);
                    s.add_css_class("error");
                }
                self.refresh_buttons();
                self.mark_steps();
            }
            Msg::Line(_) | Msg::Status(_) => {}
        }
    }
}

fn open_folder(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let uri = gio::File::for_path(dir).uri();
    let _ = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE);
}
