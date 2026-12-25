//! "Check my Flipper": asks the Flipper about itself and shows what's fine and what isn't.
//! Opening the window does nothing; every check and every fix is a button.

use crate::projects_page::ProjectsPage;
use adw::prelude::*;
use fb_core::connect::Board;
use fb_core::flipper;
use fb_core::flipper_check::{self, DateTime, Finding, Fix, Status};
use fb_core::install::Item;
use gtk::{gio, glib};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

enum Msg {
    Say(String),
    Done(Result<Vec<Finding>, String>),
}

fn now() -> Option<DateTime> {
    let d = glib::DateTime::now_local().ok()?;
    let n = |v: i32| u32::try_from(v).ok();
    Some(DateTime { year: d.year(), month: n(d.month())?, day: n(d.day_of_month())?, hour: n(d.hour())?, minute: n(d.minute())?, second: n(d.second())? })
}

const NOT_THERE: &str = "No Flipper found. Turn it on, plug it in and close qFlipper, then try again.";

struct View {
    page: Rc<ProjectsPage>,
    dialog: adw::Dialog,
    status: gtk::Label,
    results: gtk::ListBox,
    check: gtk::Button,
}

impl View {
    /// Runs `work` on its own thread while the page counts as busy, then hands over its result.
    fn busy<T: Send + 'static>(self: &Rc<Self>, work: impl FnOnce(String, mpsc::Sender<Msg>) -> T + Send + 'static, done: impl Fn(&Rc<Self>, T) + 'static) {
        let Some(port) = self.page.flipper_port() else {
            self.status.set_text(NOT_THERE);
            return;
        };
        if !self.page.set_busy(true) {
            self.status.set_text("Wait for what's running to finish first.");
            return;
        }
        self.check.set_sensitive(false);
        self.results.set_sensitive(false);
        let (tx, rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = result_tx.send(work(port, tx));
        });
        let v = self.clone();
        glib::timeout_add_local(Duration::from_millis(100), move || {
            while let Ok(Msg::Say(line)) = rx.try_recv() {
                v.status.set_text(&format!("{line}\u{2026}"));
            }
            let finished = |v: &Rc<View>| {
                v.page.set_busy(false);
                v.check.set_sensitive(true);
                v.results.set_sensitive(true);
            };
            match result_rx.try_recv() {
                Ok(result) => {
                    finished(&v);
                    done(&v, result);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    finished(&v);
                    v.status.set_text("The check stopped unexpectedly.");
                    glib::ControlFlow::Break
                }
            }
        });
    }

    fn run_check(self: &Rc<Self>) {
        let Some(now) = now() else { return };
        self.busy(
            move |port, tx| {
                let res = flipper::check(&port, &mut |l| {
                    let _ = tx.send(Msg::Say(l.to_string()));
                });
                Msg::Done(res.map(|r| flipper_check::assess(&r, now)))
            },
            |v, msg| match msg {
                Msg::Done(Ok(findings)) => v.show(&findings),
                Msg::Done(Err(e)) => v.status.set_text(&e),
                Msg::Say(_) => {}
            },
        );
    }

    fn set_clock(self: &Rc<Self>) {
        self.status.set_text("Setting the clock\u{2026}");
        self.busy(
            |port, _| now().ok_or_else(|| "This computer's time couldn't be read.".to_string()).and_then(|n| flipper::set_clock(&port, n)),
            |v, res| match res {
                Ok(()) => v.status.set_text("The Flipper's clock now matches this computer. Press Check now to see."),
                Err(e) => v.status.set_text(&e),
            },
        );
    }

    /// Puts a firmware on the list and goes back to the page, where Write installs it.
    fn use_firmware(&self, item: Item) {
        if self.page.add(item) {
            self.page.set_note("Press Write to install it.");
        }
        self.dialog.close();
    }

    fn show(self: &Rc<Self>, findings: &[Finding]) {
        while let Some(c) = self.results.first_child() {
            self.results.remove(&c);
        }
        let bad = findings.iter().filter(|f| f.status != Status::Ok).count();
        self.status.set_text(&if bad == 0 { "Everything checked looks fine.".to_string() } else { format!("{bad} thing(s) to look at.") });
        for f in findings {
            let row = adw::ActionRow::builder().title(f.title).subtitle(&f.text).subtitle_lines(0).use_markup(false).build();
            let badge = gtk::Label::builder().label(f.status.name()).width_chars(8).build();
            badge.add_css_class(match f.status {
                Status::Ok => "success",
                Status::Warning => "warning",
                Status::Problem => "error",
            });
            row.add_prefix(&badge);
            if let Some(fix) = &f.fix {
                let label = match fix {
                    Fix::Firmware { label, .. } => label.as_str(),
                    Fix::SetClock => "Set the clock from this computer",
                };
                let b = gtk::Button::with_label(label);
                b.set_valign(gtk::Align::Center);
                let (v, fix) = (self.clone(), fix.clone());
                b.connect_clicked(move |_| match fix {
                    Fix::Firmware { id, .. } => v.use_firmware(Item::Catalog { id, variant: None }),
                    Fix::SetClock => v.set_clock(),
                });
                row.add_suffix(&b);
            }
            self.results.append(&row);
        }
    }

    fn pick_update(self: &Rc<Self>, anchor: &gtk::Button) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Flipper update files (.tgz)"));
        filter.add_pattern("*.tgz");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Choose the official update file").filters(&filters).build();
        let win = anchor.root().and_downcast::<gtk::Window>();
        let v = self.clone();
        dialog.open(win.as_ref(), gio::Cancellable::NONE, move |res| {
            if let Some(path) = res.ok().and_then(|f| f.path()) {
                v.use_firmware(Item::File(path));
            }
        });
    }
}

fn text(s: &str) -> gtk::Label {
    gtk::Label::builder().label(s).xalign(0.0).wrap(true).build()
}

pub fn open(page: Rc<ProjectsPage>, parent: &impl IsA<gtk::Widget>) {
    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(16).margin_bottom(16).margin_start(16).margin_end(16).build();
    col.append(&text("Plug the Flipper in, turn it on and close qFlipper. The check reads what the Flipper says about itself. The only thing it writes is a small test file on the SD card, which it removes straight away."));
    let check = gtk::Button::with_label("Check now");
    check.add_css_class("suggested-action");
    check.add_css_class("pill");
    col.append(&check);
    let status = text("");
    col.append(&status);
    let results = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    results.add_css_class("boxed-list");
    col.append(&results);
    let heading = text("Reinstall the official firmware");
    heading.add_css_class("title-4");
    col.append(&heading);
    col.append(&text("Mix Flasher can't repair bugs inside the firmware itself: reinstalling or updating it is the fix. Download the official update file (.tgz), choose it below, then press Write. If the Flipper won't start, use qFlipper's Repair."));
    let link = gtk::LinkButton::builder().uri("https://flipperzero.one/update").label("Official download page").halign(gtk::Align::Start).build();
    col.append(&link);
    let file = gtk::Button::with_label("Reinstall official firmware from a file\u{2026}");
    file.set_halign(gtk::Align::Start);
    col.append(&file);
    let scroll = gtk::ScrolledWindow::builder().child(&col).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder().title(format!("Check my {}", Board::FlipperZero.name())).content_width(720).content_height(720).child(&view).build();

    let v = Rc::new(View { page, dialog: dialog.clone(), status, results, check: check.clone() });
    {
        let v = v.clone();
        check.connect_clicked(move |_| v.run_check());
    }
    file.connect_clicked(move |b| v.pick_update(b));
    dialog.present(Some(parent));
}
