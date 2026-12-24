//! "My GitHub": the person's own repositories, sorted by the systems each can go on.
//!
//! Boards: the repository joins the Projects list for that board, written with the same Write
//! button as everything else. This computer, a Raspberry Pi or a server: one Install button
//! opens a terminal that fetches it (with the person's sign-in), copies it over SSH if it's for
//! another computer, and runs the install command found in the repository, so every step and
//! password prompt is in plain view. Scripts and guides can be opened and read first.

use adw::prelude::*;
use fb_core::connect::Board;
use fb_core::install::{Dirs, Item};
use fb_core::myrepos::{self, Fit, How, MyRepo, Target};
use fb_core::online::{Found, Repo, Site};
use gtk::{gio, glib};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

/// The groups on the page: boards of one family share a group, and the row picks the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shelf {
    Esp32,
    Pico,
    Uno,
    Flipper,
    Pi,
    ThisComputer,
    Server,
}

impl Shelf {
    fn of(t: Target) -> Shelf {
        match t {
            Target::Board(b) if b.esptool_chip().is_some() => Shelf::Esp32,
            Target::Board(Board::Pico | Board::Pico2) => Shelf::Pico,
            Target::Board(Board::FlipperZero) => Shelf::Flipper,
            Target::Board(_) => Shelf::Uno,
            Target::RaspberryPi => Shelf::Pi,
            Target::ThisComputer => Shelf::ThisComputer,
            Target::Server => Shelf::Server,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Shelf::Esp32 => "ESP32 boards",
            Shelf::Pico => "Raspberry Pi Pico",
            Shelf::Uno => "Arduino Uno and Nano",
            Shelf::Flipper => "Flipper Zero",
            Shelf::Pi => "A Raspberry Pi",
            Shelf::ThisComputer => "This computer",
            Shelf::Server => "A server",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Shelf::Esp32 | Shelf::Pico | Shelf::Uno | Shelf::Flipper => "Adds it to that board's list on the Projects page. Nothing is written until you press Write there.",
            Shelf::Pi => "Copied to the Pi over SSH and installed there.",
            Shelf::ThisComputer => "Installed on this computer.",
            Shelf::Server => "Copied to the server over SSH and installed there.",
        }
    }
}

/// Hands a board item to the Projects list.
pub type AddToBoard = Rc<dyn Fn(Board, Item)>;

pub struct GithubPage {
    pub widget: gtk::Widget,
    status: adw::StatusPage,
    list: gtk::Box,
    note: gtk::Label,
    who: gtk::Label,
    filter: gtk::DropDown,
    search: gtk::SearchEntry,
    repos: RefCell<Vec<MyRepo>>,
    shown: RefCell<Vec<Option<Shelf>>>,
    sign_in: gtk::Button,
    loading: RefCell<bool>,
    drawing: RefCell<bool>,
    folds: Rc<crate::fold::Folds>,
    add: AddToBoard,
}

impl GithubPage {
    pub fn new(add: AddToBoard) -> Rc<GithubPage> {
        let top = gtk::Box::new(gtk::Orientation::Vertical, 12);
        top.set_margin_top(24);
        top.set_margin_bottom(24);
        top.set_margin_start(24);
        top.set_margin_end(24);
        top.append(&gtk::Label::builder().label("My GitHub").xalign(0.0).css_classes(["title-1"]).build());
        let who = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        top.append(&who);

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let filter = gtk::DropDown::from_strings(&["Every system"]);
        filter.set_tooltip_text(Some("Show only what can go on one system"));
        let search = gtk::SearchEntry::builder().placeholder_text("Search your projects").hexpand(true).build();
        let refresh = gtk::Button::builder().icon_name("view-refresh-symbolic").tooltip_text("Look again").build();
        let sign_in = gtk::Button::with_label("Sign in to GitHub");
        bar.append(&gtk::Label::new(Some("Put on:")));
        bar.append(&filter);
        bar.append(&search);
        bar.append(&refresh);
        bar.append(&sign_in);
        top.append(&bar);
        let note = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        top.append(&note);

        let status = adw::StatusPage::builder().icon_name("folder-download-symbolic").title("Your projects").description("Press the refresh button to list your GitHub projects.").vexpand(true).build();
        let list = gtk::Box::new(gtk::Orientation::Vertical, 18);
        top.append(&status);
        top.append(&list);

        let clamp = adw::Clamp::builder().maximum_size(980).child(&top).build();
        let widget = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build().upcast();
        let page = Rc::new(GithubPage {
            widget,
            status,
            list,
            note,
            who,
            filter,
            search,
            repos: RefCell::new(Vec::new()),
            shown: RefCell::new(vec![None]),
            sign_in: sign_in.clone(),
            loading: RefCell::new(false),
            drawing: RefCell::new(false),
            folds: Rc::default(),
            add,
        });
        {
            let p = page.clone();
            refresh.connect_clicked(move |_| p.load());
        }
        {
            let p = page.clone();
            sign_in.connect_clicked(move |b| {
                if let Err(e) = open_terminal("gh auth login --hostname github.com --git-protocol https --web; echo; read -r -p 'Done. Press Enter, then press the refresh button in Mix Flasher.' _") {
                    p.note.set_text(&e);
                }
                b.set_sensitive(true);
            });
        }
        {
            let p = page.clone();
            page.filter.connect_selected_notify(move |_| p.draw());
        }
        {
            let p = page.clone();
            page.search.connect_search_changed(move |_| p.draw());
        }
        page
    }

    /// Lists the repositories the first time the page is opened.
    pub fn opened(self: &Rc<Self>) {
        if self.repos.borrow().is_empty() && !*self.loading.borrow() {
            self.load();
        }
    }

    fn load(self: &Rc<Self>) {
        if *self.loading.borrow() {
            return;
        }
        *self.loading.borrow_mut() = true;
        self.status.set_visible(true);
        self.status.set_title("Looking at your projects\u{2026}");
        self.status.set_description(Some("Reading each project's files to see what it can go on. This takes a few seconds per project."));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let who = myrepos::signed_in_as();
            let res = if who.is_some() || which("gh") { myrepos::load(fb_core::deps::family() == fb_core::deps::Family::Arch) } else { Err("The GitHub tool isn't installed. Open Setup, tick \u{201c}GitHub CLI\u{201d} and press Install selected.".into()) };
            let _ = tx.send((who, res));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(200), move || match rx.try_recv() {
            Ok((who, res)) => {
                *p.loading.borrow_mut() = false;
                p.sign_in.set_visible(who.is_none());
                p.who.set_text(&who.map_or_else(|| "Not signed in to GitHub.".to_string(), |w| format!("Signed in as {w}. Only you can see your private projects here.")));
                match res {
                    Ok(r) => {
                        *p.repos.borrow_mut() = r;
                        p.status.set_visible(false);
                        p.draw();
                    }
                    Err(e) => {
                        p.status.set_title("Couldn't list your projects");
                        p.status.set_description(Some(&e));
                    }
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }

    fn draw(self: &Rc<Self>) {
        if *self.drawing.borrow() {
            return;
        }
        *self.drawing.borrow_mut() = true;
        self.draw_now();
        *self.drawing.borrow_mut() = false;
    }

    fn draw_now(self: &Rc<Self>) {
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let repos = self.repos.borrow();
        // Systems present, for the filter.
        let mut shelves: Vec<Shelf> = repos.iter().filter(|r| !r.archived).flat_map(|r| r.fits.iter().map(|f| Shelf::of(f.target))).collect();
        shelves.sort();
        shelves.dedup();
        let mut wanted: Vec<Option<Shelf>> = vec![None];
        wanted.extend(shelves.iter().map(|t| Some(*t)));
        if *self.shown.borrow() != wanted {
            let names: Vec<&str> = wanted.iter().map(|t| t.map_or("Every system", Shelf::name)).collect();
            *self.shown.borrow_mut() = wanted.clone();
            self.filter.set_model(Some(&gtk::StringList::new(&names)));
            self.filter.set_selected(0);
        }
        let only = wanted.get(self.filter.selected() as usize).copied().flatten();
        let q = self.search.text().to_lowercase();
        let matches = |r: &MyRepo| q.is_empty() || r.name.to_lowercase().contains(&q) || r.description.to_lowercase().contains(&q);

        let hidden = repos.iter().filter(|r| r.archived || r.empty).count();
        let nothing: Vec<&MyRepo> = repos.iter().filter(|r| !r.archived && !r.empty && r.fits.is_empty()).collect();
        self.note.set_text(&format!(
            "Each project is listed under every system it can be put on. {}",
            if hidden > 0 { format!("{hidden} empty or archived project{} hidden.", if hidden == 1 { " is" } else { "s are" }) } else { String::new() }
        ));

        // One fold per system; projects inside sorted by name automatically.
        let folds = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let searching = !q.is_empty() || only.is_some();
        for shelf in shelves.iter().filter(|t| only.is_none_or(|o| o == **t)) {
            let mut mine: Vec<&MyRepo> = repos.iter().filter(|r| !r.archived && matches(r) && r.fits.iter().any(|f| Shelf::of(f.target) == *shelf)).collect();
            mine.sort_by(|a, b| fb_core::sorting::natural_cmp(short(&a.name), short(&b.name)));
            if mine.is_empty() {
                continue;
            }
            let fold = self.folds.make(shelf.name(), mine.len(), false, searching);
            fold.set_subtitle(&format!("{} \u{b7} {}", if mine.len() == 1 { "1 project".to_string() } else { format!("{} projects", mine.len()) }, shelf.help()));
            for r in mine {
                let fits: Vec<&Fit> = r.fits.iter().filter(|f| Shelf::of(f.target) == *shelf).collect();
                if matches!(shelf, Shelf::Esp32 | Shelf::Pico | Shelf::Uno | Shelf::Flipper) {
                    fold.add_row(&self.board_row(r, &fits));
                } else {
                    for f in fits {
                        fold.add_row(&self.row(r, f));
                    }
                }
            }
            folds.append(&fold);
        }
        if folds.first_child().is_some() {
            self.list.append(&folds);
        }
        if only.is_none() && !nothing.is_empty() {
            let group = adw::PreferencesGroup::builder().title("Nothing to install").description("No sketch, installer or install guide was found in these, so they aren't listed under any system.").build();
            for r in nothing.iter().filter(|r| matches(r)) {
                let row = adw::ActionRow::builder().title(short(&r.name)).subtitle(glib::markup_escape_text(&r.description).as_str()).build();
                row.add_suffix(&link_button(&r.url));
                group.add(&row);
            }
            self.list.append(&group);
        }
        if self.list.first_child().is_none() && !repos.is_empty() {
            self.list.append(&gtk::Label::builder().label("Nothing matches.").css_classes(["dim-label"]).build());
        }
    }

    /// One row per project for a family of boards, with the model picked on the row.
    fn board_row(self: &Rc<Self>, r: &MyRepo, fits: &[&Fit]) -> gtk::Widget {
        let mut sub = String::new();
        if !r.description.is_empty() {
            sub.push_str(&r.description);
            sub.push('\n');
        }
        sub.push_str(&format!("Found: {}", fits[0].why));
        let row = adw::ActionRow::builder().title(short(&r.name)).subtitle(glib::markup_escape_text(&sub).as_str()).subtitle_lines(3).build();
        if r.private {
            row.add_prefix(&gtk::Image::builder().icon_name("changes-prevent-symbolic").tooltip_text("Private").build());
        }
        // Every board in the family it fits, and for each the things it can take.
        let mut boards: Vec<(Board, Vec<Fit>)> = Vec::new();
        for f in fits {
            if let Target::Board(b) = f.target {
                match boards.iter_mut().find(|(x, _)| *x == b) {
                    Some((_, v)) => v.push((*f).clone()),
                    None => boards.push((b, vec![(*f).clone()])),
                }
            }
        }
        let boards = Rc::new(boards);
        let pick = gtk::DropDown::from_strings(&boards.iter().map(|(b, _)| b.name()).collect::<Vec<_>>());
        pick.set_valign(gtk::Align::Center);
        pick.set_tooltip_text(Some("Which board you have"));
        let which = gtk::DropDown::from_strings(&[]);
        which.set_valign(gtk::Align::Center);
        which.set_tooltip_text(Some("Which of its projects"));
        let fill_which = {
            let (boards, which) = (boards.clone(), which.clone());
            move |i: u32| {
                let names: Vec<String> = boards.get(i as usize).map(|(_, v)| v.iter().map(fit_label).collect()).unwrap_or_default();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                which.set_model(Some(&gtk::StringList::new(&refs)));
                which.set_visible(names.len() > 1);
            }
        };
        fill_which(0);
        pick.connect_selected_notify(move |d| fill_which(d.selected()));
        if boards.len() > 1 {
            row.add_suffix(&pick);
        }
        row.add_suffix(&which);
        if boards.iter().any(|(_, v)| v.len() > 1) {
            let n = boards.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
            row.set_subtitle(&glib::markup_escape_text(&format!("{}{n} projects inside: pick one.", if r.description.is_empty() { String::new() } else { format!("{}\n", r.description) })));
        }
        let b = gtk::Button::builder().label("Add to the board's list").valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
        let (p, r) = (self.clone(), r.clone());
        b.connect_clicked(move |b| {
            if let Some(f) = boards.get(pick.selected() as usize).and_then(|(_, v)| v.get(which.selected() as usize)) {
                p.act(b, &r, f);
            }
        });
        row.add_suffix(&b);
        row.upcast()
    }

    fn row(self: &Rc<Self>, r: &MyRepo, f: &Fit) -> gtk::Widget {
        let mut sub = String::new();
        if !r.description.is_empty() {
            sub.push_str(&r.description);
            sub.push('\n');
        }
        sub.push_str(&format!("Found: {}", f.why));
        let row = adw::ActionRow::builder().title(short(&r.name)).subtitle(glib::markup_escape_text(&sub).as_str()).subtitle_lines(3).build();
        if r.private {
            row.add_prefix(&gtk::Image::builder().icon_name("changes-prevent-symbolic").tooltip_text("Private").build());
        }
        let label = match (f.target, &f.how) {
            (Target::Board(_), _) => "Add to the board's list",
            (_, How::Guide { .. }) => "Open the guide\u{2026}",
            _ => "Install\u{2026}",
        };
        let b = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
        if matches!(f.target, Target::Board(_)) {
            b.add_css_class("suggested-action");
        }
        let (p, r, f) = (self.clone(), r.clone(), f.clone());
        b.connect_clicked(move |b| p.act(b, &r, &f));
        row.add_suffix(&b);
        row.upcast()
    }

    fn act(self: &Rc<Self>, anchor: &gtk::Button, r: &MyRepo, f: &Fit) {
        match (f.target, &f.how) {
            (Target::Board(board), How::Sketch { dir }) => (self.add)(board, Item::Online(Box::new(Found::Sketch { repo: as_online(r), dir: dir.clone() }))),
            (Target::Board(board), How::PlatformIo { env }) => (self.add)(board, Item::Online(Box::new(Found::PlatformIo { repo: as_online(r), env: env.clone() }))),
            (Target::Board(board), How::FlipperFiles(files)) => {
                let (p, r, files) = (self.clone(), r.clone(), files.clone());
                self.fetch_then(r.clone(), move |dir| {
                    for f in &files {
                        (p.add)(board, Item::File(dir.join(f)));
                    }
                });
            }
            (Target::Board(_), How::Commands(_)) => self.note.set_text(&format!("{} is a Pico SDK project: build it with its own instructions, then add the .uf2 file on the Projects page.", short(&r.name))),
            _ => self.install_dialog(anchor, r, f),
        }
    }

    /// Fetches (or updates) the repository in the background, then runs `then` with its folder.
    fn fetch_then(self: &Rc<Self>, r: MyRepo, then: impl Fn(PathBuf) + 'static) {
        self.note.set_text(&format!("Fetching {}\u{2026}", r.name));
        let dir = checkout_dir(&r);
        let (tx, rx) = mpsc::channel();
        let d = dir.clone();
        std::thread::spawn(move || {
            let _ = tx.send(myrepos::checkout(&r, &d));
        });
        let p = self.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || match rx.try_recv() {
            Ok(Ok(())) => {
                p.note.set_text("");
                then(dir.clone());
                glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                p.note.set_text(&e);
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }

    fn install_dialog(self: &Rc<Self>, anchor: &gtk::Button, r: &MyRepo, f: &Fit) {
        let remote = f.target.remote();
        let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let address = gtk::Entry::builder().placeholder_text(if f.target == Target::RaspberryPi { "pi@raspberrypi.local" } else { "me@192.168.1.20" }).build();
        if remote {
            body.append(&gtk::Label::builder().label(format!("{} address (user@address). It needs SSH turned on; you'll type its password in the terminal.", if f.target == Target::RaspberryPi { "The Pi's" } else { "The server's" })).xalign(0.0).wrap(true).build());
            body.append(&address);
        }
        let mut choices: Vec<myrepos::Command> = Vec::new();
        let mut doc: Option<String> = None;
        match &f.how {
            How::Commands(c) => choices.clone_from(c),
            How::Guide { doc: d } => doc = Some(d.clone()),
            _ => {}
        }
        let doc = doc.or_else(|| r.guide.clone());
        let mut first: Option<gtk::CheckButton> = None;
        let radios: Rc<RefCell<Vec<(gtk::CheckButton, String)>>> = Rc::new(RefCell::new(Vec::new()));
        if !choices.is_empty() {
            body.append(&gtk::Label::builder().label("What to run (found in the project):").xalign(0.0).build());
        }
        for c in &choices {
            let rb = gtk::CheckButton::builder().label(format!("{}   \u{2014} from {}", c.run, c.from)).build();
            if let Some(f0) = &first {
                rb.set_group(Some(f0));
            } else {
                rb.set_active(true);
                first = Some(rb.clone());
            }
            body.append(&rb);
            radios.borrow_mut().push((rb, c.run.clone()));
        }
        let read_first: Vec<String> = choices.iter().filter_map(|c| c.script.clone()).chain(doc.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        if !read_first.is_empty() {
            let rb = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            for file in read_first {
                let b = gtk::Button::builder().label(format!("Read {}", file.rsplit('/').next().unwrap_or(&file))).css_classes(["flat"]).build();
                let (p, r) = (self.clone(), r.clone());
                b.connect_clicked(move |_| {
                    let file = file.clone();
                    p.fetch_then(r.clone(), move |dir| open_path(&dir.join(&file)));
                });
                rb.append(&b);
            }
            body.append(&rb);
        }
        if let How::Guide { .. } = &f.how {
            body.append(&gtk::Label::builder().label("This project is set up by following its guide (it has steps with your own addresses and names). Mix Flasher copies it over and opens a terminal there, in its folder, with the guide beside it.").xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
        }
        let err = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["error"]).build();
        body.append(&err);

        let heading = format!("{} on {}", short(&r.name), f.target.name().to_lowercase());
        let dialog = adw::AlertDialog::new(Some(&heading), Some(if remote { "Mix Flasher fetches it, copies its files to that computer over SSH and runs it there in a terminal window you can watch." } else { "Mix Flasher fetches it and runs it in a terminal window you can watch. Your system asks for your password if it needs it." }));
        dialog.set_extra_child(Some(&body));
        dialog.add_responses(&[("cancel", "Cancel"), ("go", if matches!(f.how, How::Guide { .. }) { "Copy and open" } else { "Install" })]);
        dialog.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("go", !remote);
        if remote {
            let (d, err) = (dialog.clone(), err.clone());
            address.connect_changed(move |e| {
                let ok = myrepos::check_ssh_target(e.text().trim());
                d.set_response_enabled("go", ok.is_ok());
                err.set_text(if e.text().is_empty() { "" } else { ok.as_ref().err().map_or("", String::as_str) });
            });
        }
        let (p, r, f) = (self.clone(), r.clone(), f.clone());
        dialog.connect_response(None, move |_, resp| {
            if resp != "go" {
                return;
            }
            let cmd = radios.borrow().iter().find(|(b, _)| b.is_active()).map(|(_, c)| c.clone()).unwrap_or_else(|| "exec \"$SHELL\" -l".into());
            let target = address.text().trim().to_string();
            let (p2, r2, doc) = (p.clone(), r.clone(), doc.clone());
            let remote = f.target.remote();
            p.fetch_then(r.clone(), move |dir| {
                if let Some(d) = &doc {
                    open_path(&dir.join(d));
                }
                let script = if remote { myrepos::remote_script(&dir, &target, &r2.name, &cmd) } else { myrepos::local_script(&dir, &cmd) };
                match open_terminal(&script) {
                    Ok(()) => p2.note.set_text(&format!("Opened a terminal for {}. Follow it there.", short(&r2.name))),
                    Err(e) => p2.note.set_text(&e),
                }
            });
        });
        dialog.present(Some(anchor));
    }
}

/// A short name for one thing inside a repository ("dice" for fun/uno/dice).
fn fit_label(f: &Fit) -> String {
    match &f.how {
        How::Sketch { dir } => dir.rsplit('/').next().unwrap_or(dir).replace('-', " "),
        How::PlatformIo { env } => format!("build \u{201c}{env}\u{201d}"),
        How::FlipperFiles(v) => format!("{} files", v.len()),
        _ => f.why.clone(),
    }
}

fn short(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn as_online(r: &MyRepo) -> Repo {
    Repo {
        site: Site::GitHub,
        name: r.name.clone(),
        url: r.url.clone(),
        description: r.description.clone(),
        stars: 0,
        topics: vec![],
        licence: None,
        updated: String::new(),
        branch: r.branch.clone(),
        id: None,
        boards: vec![],
        mine: true,
    }
}

fn checkout_dir(r: &MyRepo) -> PathBuf {
    Dirs::standard().work.join("my-github").join(fb_core::install::safe_name(&r.name.replace('/', "__")))
}

fn link_button(url: &str) -> gtk::Button {
    let b = gtk::Button::builder().icon_name("web-browser-symbolic").tooltip_text("Open on GitHub").valign(gtk::Align::Center).css_classes(["flat"]).build();
    let url = url.to_string();
    b.connect_clicked(move |_| {
        let _ = gio::AppInfo::launch_default_for_uri(&url, gio::AppLaunchContext::NONE);
    });
    b
}

fn open_path(p: &std::path::Path) {
    let _ = gio::AppInfo::launch_default_for_uri(&gio::File::for_path(p).uri(), gio::AppLaunchContext::NONE);
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(bin).is_file()))
}

/// Opens the person's terminal running `script` with bash.
pub fn open_terminal(script: &str) -> Result<(), String> {
    let env = std::env::var("TERMINAL").ok();
    let (prog, mut args) = myrepos::terminal(&which, env.as_deref()).ok_or("No terminal program was found. Install one (for example Konsole, GNOME Console or kitty).")?;
    args.extend(["bash".to_string(), "-c".to_string(), script.to_string()]);
    std::process::Command::new(&prog).args(&args).stdin(std::process::Stdio::null()).spawn().map(|_| ()).map_err(|e| format!("Couldn't open {prog}: {e}"))
}
