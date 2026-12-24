//! The Setup page: a checklist of the tools Mix Flasher uses, one button that installs the
//! ticked ones, and what happened to each. Nothing is installed without that button.

use crate::{boxed_list, column, fill, section, section_widget};
use adw::prelude::*;
use fb_core::runner::{self, Outcome, ToolResult};
use fb_core::{deps, udev};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

/// The checklist key for the permission rule, which isn't a tool.
const RULE: &str = "Permission for your boards and programmer";

enum Msg {
    Line(String),
    /// Every tool's outcome, and the permission rule's if it was ticked.
    Done(Vec<ToolResult>, Option<Result<(), String>>),
}

pub struct SetupPage {
    pub widget: gtk::Widget,
    toasts: adw::ToastOverlay,
    banner: adw::Banner,
    needed: gtk::ListBox,
    extras: gtk::ListBox,
    results: gtk::ListBox,
    results_box: gtk::Widget,
    log: gtk::TextView,
    details: gtk::Expander,
    buttons: gtk::Box,
    /// The checkboxes now on screen (only things not installed have one).
    checks: RefCell<Vec<(&'static str, gtk::CheckButton)>>,
    /// Ticks the person changed; the rest follow the default (needed and missing).
    picked: RefCell<HashMap<&'static str, bool>>,
    installing: Cell<bool>,
}

impl SetupPage {
    pub fn new(toasts: adw::ToastOverlay, banner: adw::Banner) -> Rc<Self> {
        let button = |label: &str| gtk::Button::builder().label(label).css_classes(["pill"]).build();
        let install = button("Install selected");
        install.add_css_class("suggested-action");
        let all = button("Select all");
        let again = button("Check again");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        for b in [&install, &all, &again] {
            buttons.append(b);
        }
        let log = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(8).left_margin(8).build();
        let scroll = gtk::ScrolledWindow::builder().child(&log).height_request(160).build();
        let details = gtk::Expander::builder().label("Progress log").child(&scroll).build();
        let (needed, extras, results) = (boxed_list(), boxed_list(), boxed_list());
        let results_box = section("What happened", "From the last time you pressed Install selected.", &results);
        results_box.set_visible(false);

        let intro = format!("Your system: {}. Tick what you want and press Install selected. Your system asks for your password; nothing is installed before you press it.", deps::family().label());
        let widget = column(&[
            section_widget("Tools", &intro, &[buttons.clone().upcast(), details.clone().upcast()]),
            results_box.clone(),
            section("Needed", "The main features use these. Whatever is missing is already ticked.", &needed),
            section("Extras", "Only for some boards and jobs. Tick the ones you want.", &extras),
        ]);
        let page = Rc::new(SetupPage { widget, toasts, banner, needed, extras, results, results_box, log, details, buttons, checks: RefCell::default(), picked: RefCell::default(), installing: Cell::new(false) });
        {
            let p = page.clone();
            install.connect_clicked(move |b| p.ask(b));
        }
        {
            let p = page.clone();
            all.connect_clicked(move |_| {
                for (_, c) in p.checks.borrow().iter() {
                    c.set_active(true);
                }
            });
        }
        {
            let p = page.clone();
            again.connect_clicked(move |_| p.refresh());
        }
        page
    }

    /// Looks again at what is installed and redraws the checklist and the banner.
    pub fn refresh(self: &Rc<Self>) {
        self.checks.borrow_mut().clear();
        let st = deps::check();
        let rule = udev::installed();
        let fam = deps::family();
        let mut needed = vec![self.row(RULE, if rule { "Installed: you can use them without being an administrator." } else { "Needed once so Mix Flasher can open the CH341A, Flipper and boards." }, rule, true)];
        let mut extras = Vec::new();
        for s in &st {
            let sub = match s.found {
                Some(b) => format!("{} \u{b7} installed ({b})", s.tool.why),
                None if matches!(deps::route(fam, s.tool), deps::Route::Aur(_)) => format!("{} \u{b7} not installed \u{b7} from the AUR, installs in a terminal window", s.tool.why),
                None => format!("{} \u{b7} not installed", s.tool.why),
            };
            let row = self.row(s.tool.name, &sub, s.found.is_some(), s.tool.needed());
            if s.tool.needed() {
                needed.push(row);
            } else {
                extras.push(row);
            }
        }
        fill(&self.needed, needed, "");
        fill(&self.extras, extras, "");
        let missing = st.iter().filter(|s| s.found.is_none() && s.tool.needed()).count() + usize::from(!rule);
        self.banner.set_title(&if missing == 1 { "1 thing Mix Flasher needs isn't installed yet.".to_string() } else { format!("{missing} things Mix Flasher needs aren't installed yet.") });
        self.banner.set_revealed(missing > 0);
    }

    fn row(self: &Rc<Self>, name: &'static str, sub: &str, installed: bool, needed: bool) -> gtk::Widget {
        let row = adw::ActionRow::builder().use_markup(false).title(name).subtitle(sub).subtitle_lines(0).build();
        if installed {
            let ok = gtk::Image::from_icon_name("emblem-ok-symbolic");
            ok.set_tooltip_text(Some("Installed"));
            row.add_prefix(&ok);
        } else {
            let c = gtk::CheckButton::builder().active(self.picked.borrow().get(name).copied().unwrap_or(needed)).valign(gtk::Align::Center).build();
            let p = self.clone();
            c.connect_toggled(move |c| {
                p.picked.borrow_mut().insert(name, c.is_active());
            });
            row.add_prefix(&c);
            row.set_activatable_widget(Some(&c));
            self.checks.borrow_mut().push((name, c));
        }
        row.upcast()
    }

    /// Asks once, then installs everything ticked.
    fn ask(self: &Rc<Self>, anchor: &gtk::Button) {
        if self.installing.get() {
            return;
        }
        let ticked: Vec<&'static str> = self.checks.borrow().iter().filter(|(_, c)| c.is_active()).map(|(n, _)| *n).collect();
        if ticked.is_empty() {
            self.toasts.add_toast(adw::Toast::new("Nothing is ticked."));
            return;
        }
        let dialog = adw::AlertDialog::new(Some("Install now?"), Some(&format!("Mix Flasher will install: {}.\n\nYour system will ask for your password.", ticked.join(", "))));
        dialog.add_responses(&[("cancel", "Cancel"), ("go", "Install")]);
        dialog.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        let p = self.clone();
        dialog.choose(anchor, None::<&gtk::gio::Cancellable>, move |resp| {
            if resp == "go" {
                p.install(&ticked);
            }
        });
    }

    fn install(self: &Rc<Self>, ticked: &[&str]) {
        let tools: Vec<&'static deps::Tool> = deps::TOOLS.iter().filter(|t| ticked.contains(&t.name)).collect();
        let rule = ticked.contains(&RULE);
        self.installing.set(true);
        self.buttons.set_sensitive(false);
        self.results_box.set_visible(false);
        self.details.set_expanded(true);
        self.log.buffer().set_text("");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let say = |l: &str| {
                let _ = tx.send(Msg::Line(l.to_string()));
            };
            let results = if tools.is_empty() { Vec::new() } else { runner::install_each(&tools, say) };
            let rule = rule.then(|| {
                let argv = udev::install_argv();
                match runner::exec_streaming(&argv[0], &argv[1..], None, say) {
                    Ok((0, _)) => Ok(()),
                    Ok(_) => Err("Not installed: the password window was closed, or the password wasn't accepted.".to_string()),
                    Err(e) => Err(format!("Couldn't ask for the password: {e}")),
                }
            });
            let _ = tx.send(Msg::Done(results, rule));
        });
        let p = self.clone();
        gtk::glib::timeout_add_local(Duration::from_millis(150), move || loop {
            match rx.try_recv() {
                Ok(Msg::Line(l)) => p.say(&l),
                Ok(Msg::Done(results, rule)) => {
                    p.done(&results, rule);
                    return gtk::glib::ControlFlow::Break;
                }
                Err(mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    p.done(&[], None);
                    return gtk::glib::ControlFlow::Break;
                }
            }
        });
    }

    fn say(&self, line: &str) {
        let buf = self.log.buffer();
        buf.insert(&mut buf.end_iter(), &format!("{line}\n"));
        self.log.scroll_to_iter(&mut buf.end_iter(), 0.0, false, 0.0, 0.0);
    }

    /// Opens the terminal for AUR tools, then shows each result.
    fn done(self: &Rc<Self>, results: &[ToolResult], rule: Option<Result<(), String>>) {
        self.installing.set(false);
        self.buttons.set_sensitive(true);
        // Every AUR tool carries the same command: one terminal for all of them.
        let terminal = results.iter().find_map(|r| match &r.outcome {
            Outcome::NeedsTerminal(cmd) => {
                let script = format!("{cmd}; echo; read -r -p 'Finished. Press Enter, then press Check again in Mix Flasher.' _");
                Some((cmd.clone(), crate::github_page::open_terminal(&script)))
            }
            _ => None,
        });
        let mut rows: Vec<(&str, bool, String)> = Vec::new();
        if let Some(r) = rule {
            match r {
                Ok(()) => rows.push((RULE, true, "Installed. If a board or the programmer was plugged in, unplug it and plug it back in.".into())),
                Err(e) => rows.push((RULE, false, e)),
            }
        }
        for r in results {
            let (ok, text) = match &r.outcome {
                Outcome::Installed if r.tool.bins.iter().any(|b| deps::on_path(b)) => (true, "Installed.".into()),
                Outcome::Installed => (true, "Installed, but not found yet. Run \u{201c}pipx ensurepath\u{201d} in a terminal, log out and back in, then press Check again.".into()),
                Outcome::NeedsTerminal(cmd) => match &terminal {
                    Some((_, Err(e))) => (false, format!("Needs a terminal. {e} Then run: {cmd}")),
                    _ => (false, "Needs a terminal: one opened. Answer its questions there, then press Check again.".into()),
                },
                Outcome::Skipped(why) => (false, format!("Skipped. {why}")),
                Outcome::Failed(why) => (false, why.clone()),
            };
            rows.push((r.tool.name, ok, text));
        }
        let rows: Vec<gtk::Widget> = rows
            .into_iter()
            .map(|(name, ok, text)| {
                let row = adw::ActionRow::builder().use_markup(false).title(name).subtitle(&text).subtitle_lines(0).build();
                row.add_prefix(&gtk::Image::from_icon_name(if ok { "emblem-ok-symbolic" } else { "dialog-information-symbolic" }));
                row.upcast()
            })
            .collect();
        fill(&self.results, rows, "The install stopped unexpectedly. See the progress log.");
        self.results_box.set_visible(true);
        self.picked.borrow_mut().clear();
        self.refresh();
    }
}
