//! Mix Flasher: the app window.
//!
//! Finds the CH341A, boards and removable drives by itself (checked every second) and leads each
//! job step by step. Nothing is written to a chip, board or drive until the person asks for it.

#[cfg(not(target_os = "linux"))]
compile_error!("Mix Flasher runs on Linux only.");

mod bios_page;
mod fold;
mod github_page;
mod os_page;
mod connect_page;
mod live;
mod projects_page;

use adw::prelude::*;
use fb_core::{deps, devices, disks, runner, udev};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "io.github.greg122536.MixFlasher";

fn main() -> gtk::glib::ExitCode {
    // Read-only report for checking real hardware without opening the window.
    if std::env::args().nth(1).as_deref() == Some("--probe") {
        print!("{}", fb_core::probe::report());
        return gtk::glib::ExitCode::SUCCESS;
    }
    if let Err(e) = fb_core::install::Dirs::make_private() {
        eprintln!("Couldn't make the app's folders private: {e}");
    }
    let app = adw::Application::builder().application_id(APP_ID).build();
    // Dark theme everywhere, whatever the desktop is set to.
    app.connect_startup(|_| adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark));
    app.connect_activate(build);
    app.run()
}

/// The parts of the window that change when devices come and go.
struct Ui {
    toasts: adw::ToastOverlay,
    programmers: gtk::ListBox,
    boards: gtk::ListBox,
    drives: gtk::ListBox,
    tools: gtk::ListBox,
    /// What's plugged in, on the start page.
    plugged: gtk::Label,
    /// Shown on the start page when something still needs setting up.
    setup_banner: adw::Banner,
    install_log: gtk::TextView,
    installing: RefCell<bool>,
}

#[derive(Default)]
struct State {
    devices: Vec<devices::Device>,
    disks: Vec<disks::Disk>,
    first: bool,
}

/// The sidebar and the page it shows.
struct Nav {
    list: gtk::ListBox,
    stack: gtk::Stack,
    names: RefCell<Vec<&'static str>>,
}

impl Nav {
    fn add(&self, name: &'static str, title: &str, icon: &str, page: &impl IsA<gtk::Widget>) {
        let row = gtk::ListBoxRow::new();
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        b.set_margin_top(10);
        b.set_margin_bottom(10);
        b.set_margin_start(6);
        b.append(&gtk::Image::from_icon_name(icon));
        b.append(&gtk::Label::builder().label(title).xalign(0.0).build());
        row.set_child(Some(&b));
        self.list.append(&row);
        self.stack.add_named(page, Some(name));
        self.names.borrow_mut().push(name);
    }

    fn go(&self, name: &str) {
        if let Some(i) = self.names.borrow().iter().position(|n| *n == name) {
            if let Some(row) = self.list.row_at_index(i32::try_from(i).unwrap_or(0)) {
                self.list.select_row(Some(&row));
            }
            self.stack.set_visible_child_name(name);
        }
    }
}

fn build(app: &adw::Application) {
    let ui = Rc::new(Ui {
        toasts: adw::ToastOverlay::new(),
        programmers: boxed_list(),
        boards: boxed_list(),
        drives: boxed_list(),
        tools: boxed_list(),
        plugged: gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build(),
        setup_banner: adw::Banner::builder().title("Some tools Mix Flasher uses aren't installed yet.").button_label("Set up").revealed(false).build(),
        install_log: gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(8).left_margin(8).build(),
        installing: RefCell::new(false),
    });
    let nav = Rc::new(Nav {
        list: gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build(),
        stack: gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).hexpand(true).build(),
        names: RefCell::new(Vec::new()),
    });

    let bios = bios_page::BiosPage::new();
    let connect = connect_page::ConnectPage::new();
    let projects = projects_page::ProjectsPage::new();

    nav.add("start", "Start", "go-home-symbolic", &start_page(&nav, &ui));
    nav.add("bios", "Flash a BIOS", "media-flash-symbolic", &bios.widget);
    nav.add("projects", "Projects", "starred-symbolic", &projects.widget);
    let github = {
        let (projects, nav2) = (projects.clone(), Rc::downgrade(&nav));
        github_page::GithubPage::new(Rc::new(move |board, item| {
            projects.add_to(board, item);
            if let Some(n) = nav2.upgrade() {
                n.go("projects");
            }
        }))
    };
    nav.add("github", "My GitHub", "folder-download-symbolic", &github.widget);
    let os = os_page::OsPage::new();
    nav.add("os", "Install a system", "computer-symbolic", &os.widget);
    nav.add("boards", "Plug in a board", "applications-engineering-symbolic", &connect.widget);
    nav.add("reverse", "Reverse engineer", "system-search-symbolic", &reverse_engineer_page());
    nav.add(
        "devices",
        "Devices",
        "drive-removable-media-symbolic",
        &column(&[
            section("BIOS programmer", "The CH341A that reads and writes BIOS chips.", &ui.programmers),
            section("Boards and tools", "ESP32, Pico, Arduino and off-brand clones, USB-serial adapters, debug probes and logic analysers.", &ui.boards),
            section("Drives", "USB drives and SD cards only. Drives built into this computer are never touched.", &ui.drives),
        ]),
    );
    nav.add("setup", "Setup", "emblem-system-symbolic", &setup_page(&ui));
    {
        let n = nav.clone();
        nav.list.connect_row_selected(move |_, row| {
            if let Some(r) = row {
                let name = n.names.borrow().get(usize::try_from(r.index()).unwrap_or(0)).copied();
                if let Some(name) = name {
                    n.stack.set_visible_child_name(name);
                    if name == "github" {
                        github.opened();
                    }
                }
            }
        });
    }
    {
        let n = nav.clone();
        ui.setup_banner.connect_button_clicked(move |_| n.go("setup"));
    }

    let side = gtk::ScrolledWindow::builder().child(&nav.list).hscrollbar_policy(gtk::PolicyType::Never).width_request(210).build();
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&side);
    body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    let main = gtk::Box::new(gtk::Orientation::Vertical, 0);
    main.append(&ui.setup_banner);
    main.append(&nav.stack);
    nav.stack.set_vexpand(true);
    body.append(&main);

    let header = adw::HeaderBar::builder().title_widget(&adw::WindowTitle::new("Mix Flasher", "")).build();
    ui.toasts.set_child(Some(&body));
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&ui.toasts));

    let win = adw::ApplicationWindow::builder().application(app).title("Mix Flasher").default_width(1180).default_height(780).content(&view).build();

    let live_btn = gtk::Button::builder().label("Live view").tooltip_text("See what your sensors see, in your room or woods").build();
    live_btn.add_css_class("suggested-action");
    {
        let win = win.clone();
        live_btn.connect_clicked(move |_| live::open(&win));
    }
    header.pack_start(&live_btn);

    refresh_tools(&ui);
    nav.go("start");
    let state = Rc::new(RefCell::new(State { first: true, ..Default::default() }));
    tick(&ui, &state, &connect, &projects, &bios, &os);
    {
        let (ui, state, connect, projects, bios, os) = (ui.clone(), state.clone(), connect.clone(), projects.clone(), bios.clone(), os.clone());
        gtk::glib::timeout_add_local(Duration::from_secs(1), move || {
            tick(&ui, &state, &connect, &projects, &bios, &os);
            gtk::glib::ControlFlow::Continue
        });
    }
    win.present();
}

/// "What do you want to do?": one big card per job, the way Raspberry Pi Imager and qFlipper
/// start with the task rather than the tools.
fn start_page(nav: &Rc<Nav>, ui: &Rc<Ui>) -> gtk::Widget {
    let cards: [(&str, &str, &str, &'static str); 8] = [
        ("media-flash-symbolic", "Flash a BIOS", "Back up and replace a laptop's BIOS with the CH341A, step by step.", "bios"),
        ("starred-symbolic", "Put a project on a board", "Games, lights, music and tools for your ESP32, Pico, Uno or Flipper.", "projects"),
        ("folder-download-symbolic", "Install one of my GitHub projects", "Your own projects, sorted by what each can go on: a board, this computer, a Pi or a server.", "github"),
        ("computer-symbolic", "Install a system on another computer", "Ubuntu Server, Debian, Fedora, Mint and more, on a USB stick or through a Pi helper.", "os"),
        ("applications-engineering-symbolic", "Plug in a board", "See where the cable goes and which buttons to press. Spotted by itself.", "boards"),
        ("system-search-symbolic", "Look inside a device", "Smart plugs, bulbs and other gadgets you own: identify and back up.", "reverse"),
        ("drive-removable-media-symbolic", "What's plugged in", "Programmers, boards and drives this computer can see.", "devices"),
        ("emblem-system-symbolic", "Setup", "Install the tools Mix Flasher uses, with one button.", "setup"),
    ];
    let grid = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).min_children_per_line(2).max_children_per_line(3).column_spacing(14).row_spacing(14).homogeneous(true).build();
    for (icon, title, sub, target) in cards {
        let b = gtk::Button::new();
        b.add_css_class("card");
        let inner = gtk::Box::new(gtk::Orientation::Vertical, 8);
        inner.set_margin_top(18);
        inner.set_margin_bottom(18);
        inner.set_margin_start(18);
        inner.set_margin_end(18);
        let img = gtk::Image::from_icon_name(icon);
        img.set_pixel_size(40);
        img.set_halign(gtk::Align::Start);
        inner.append(&img);
        inner.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["title-3"]).build());
        inner.append(&gtk::Label::builder().label(sub).xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
        b.set_child(Some(&inner));
        let n = nav.clone();
        b.connect_clicked(move |_| n.go(target));
        grid.append(&b);
    }
    let b = gtk::Box::new(gtk::Orientation::Vertical, 18);
    b.set_margin_top(30);
    b.set_margin_bottom(30);
    b.set_margin_start(24);
    b.set_margin_end(24);
    b.append(&gtk::Label::builder().label("What do you want to do?").xalign(0.0).css_classes(["title-1"]).build());
    b.append(&ui.plugged);
    b.append(&grid);
    b.append(&gtk::Label::builder().label("Nothing is ever written to a chip, board or drive until you press the button that says so.").xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
    let clamp = adw::Clamp::builder().maximum_size(920).child(&b).build();
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build().upcast()
}

fn setup_page(ui: &Rc<Ui>) -> gtk::Widget {
    let all = gtk::Button::with_label("Install everything missing");
    all.add_css_class("pill");
    all.add_css_class("suggested-action");
    all.set_halign(gtk::Align::Start);
    {
        let ui = ui.clone();
        all.connect_clicked(move |b| {
            let missing: Vec<&'static deps::Tool> = deps::check().into_iter().filter(|s| s.found.is_none()).map(|s| s.tool).collect();
            install(&ui, b, missing, !udev::installed());
        });
    }
    let scroll = gtk::ScrolledWindow::builder().child(&ui.install_log).height_request(160).build();
    let exp = gtk::Expander::builder().label("Details").child(&scroll).build();
    column(&[
        section(
            "Tools",
            &format!("Your system: {}. Each Install button asks once, then your system asks for your password.", deps::family().label()),
            &ui.tools,
        ),
        section_widget("", "", &[all.upcast(), exp.upcast()]),
    ])
}

/// Asks, then installs `tools` (and the permission rule if `rule`) with the system's own
/// password window, showing the output under Details.
fn install(ui: &Rc<Ui>, anchor: &gtk::Button, tools: Vec<&'static deps::Tool>, rule: bool) {
    if *ui.installing.borrow() {
        return;
    }
    if tools.is_empty() && !rule {
        ui.toasts.add_toast(adw::Toast::new("Everything is already installed."));
        return;
    }
    let mut what: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
    if rule {
        what.push("the permission for your boards and programmer".into());
    }
    let dialog = adw::AlertDialog::new(Some("Install now?"), Some(&format!("Mix Flasher will install: {}.\n\nYour system will ask for your password.", what.join(", "))));
    dialog.add_responses(&[("cancel", "Cancel"), ("go", "Install")]);
    dialog.set_response_appearance("go", adw::ResponseAppearance::Suggested);
    let ui = ui.clone();
    dialog.choose(anchor, None::<&gtk::gio::Cancellable>, move |resp| {
        if resp != "go" {
            return;
        }
        *ui.installing.borrow_mut() = true;
        ui.install_log.buffer().set_text("");
        let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
        std::thread::spawn(move || {
            let t2 = tx.clone();
            let mut res = Ok(());
            if !tools.is_empty() {
                res = runner::install_tools(&tools, |l| {
                    let _ = t2.send(Ok(l.to_string()));
                });
            }
            if res.is_ok() && rule {
                res = {
                    let argv = udev::install_argv();
                    let t3 = t2.clone();
                    let r = runner::exec_streaming(&argv[0], &argv[1..], None, |l| {
                        let _ = t3.send(Ok(l.to_string()));
                    });
                    match r {
                        Ok((0, _)) => Ok(()),
                        Ok(_) => Err("The permission wasn't installed (cancelled, or the password was wrong).".into()),
                        Err(e) => Err(format!("Couldn't ask for the password: {e}")),
                    }
                };
            }
            let _ = tx.send(Err(match res {
                Ok(()) => String::new(),
                Err(e) => e,
            }));
        });
        let ui2 = ui.clone();
        gtk::glib::timeout_add_local(Duration::from_millis(150), move || loop {
            match rx.try_recv() {
                Ok(Ok(line)) => {
                    let buf = ui2.install_log.buffer();
                    buf.insert(&mut buf.end_iter(), &format!("{line}\n"));
                }
                Ok(Err(e)) => {
                    *ui2.installing.borrow_mut() = false;
                    ui2.toasts.add_toast(adw::Toast::new(if e.is_empty() { "Installed. If a board or the programmer was plugged in, unplug it and plug it back in." } else { &e }));
                    refresh_tools(&ui2);
                    return gtk::glib::ControlFlow::Break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
                Err(_) => {
                    *ui2.installing.borrow_mut() = false;
                    return gtk::glib::ControlFlow::Break;
                }
            }
        });
    });
}

/// Rescans devices and drives; redraws and announces changes only when something changed.
fn tick(ui: &Rc<Ui>, state: &Rc<RefCell<State>>, connect: &connect_page::ConnectPage, projects: &projects_page::ProjectsPage, bios: &Rc<bios_page::BiosPage>, os: &Rc<os_page::OsPage>) {
    let devs = devices::scan();
    let drives = disks::scan();
    // Every second, even with no change: the plug-in guide counts how long it has waited.
    connect.set_devices(&devs);
    projects.set_devices(&devs);
    bios.set_devices(&devs);
    os.set_disks(&drives);
    let mut st = state.borrow_mut();
    if !st.first && devs == st.devices && drives == st.disks {
        return;
    }
    if !st.first {
        announce(ui, &st.devices, &devs);
    }
    draw_devices(ui, &devs, &drives);
    st.devices = devs;
    st.disks = drives;
    st.first = false;
}

fn announce(ui: &Ui, old: &[devices::Device], new: &[devices::Device]) {
    let keys = |v: &[devices::Device]| v.iter().map(|d| d.key()).collect::<HashSet<_>>();
    let (ok, nk) = (keys(old), keys(new));
    for d in new.iter().filter(|d| !ok.contains(&d.key())) {
        ui.toasts.add_toast(adw::Toast::new(&format!("{} connected", d.known.name)));
    }
    for d in old.iter().filter(|d| !nk.contains(&d.key())) {
        let msg = if d.known.role == devices::Role::BiosProgrammer {
            format!("{} unplugged. Anything in progress would be stopped safely.", d.known.name)
        } else {
            format!("{} unplugged", d.known.name)
        };
        ui.toasts.add_toast(adw::Toast::new(&msg));
    }
}

fn draw_devices(ui: &Ui, devs: &[devices::Device], drives: &[disks::Disk]) {
    let progs: Vec<_> = devs.iter().filter(|d| d.known.role == devices::Role::BiosProgrammer).collect();
    let boards: Vec<_> = devs.iter().filter(|d| d.known.role != devices::Role::BiosProgrammer).collect();

    fill(&ui.programmers, progs.iter().map(|d| device_row(d)).collect(), "No programmer plugged in. Plug in your CH341A.");
    fill(&ui.boards, boards.iter().map(|d| device_row(d)).collect(), "No boards plugged in.");
    fill(&ui.drives, drives.iter().map(drive_row).collect(), "No drives found.");

    let usable = drives.iter().filter(|d| d.blocked.is_none()).count();
    let mut parts: Vec<String> = devs.iter().map(|d| d.known.name.to_string()).collect();
    if usable > 0 {
        parts.push(format!("{usable} USB drive{}", if usable == 1 { "" } else { "s" }));
    }
    ui.plugged.set_text(&if parts.is_empty() { "Nothing plugged in yet. Plug in a board, the CH341A or a USB drive and it shows up here by itself.".to_string() } else { format!("Plugged in: {}.", parts.join(", ")) });
}

fn device_row(d: &devices::Device) -> gtk::Widget {
    let mut sub = d.known.hint.to_string();
    if let Some(t) = d.ttys.first() {
        sub.push_str(&format!(" · {t}"));
    }
    if let Some(s) = &d.serial {
        sub.push_str(&format!(" · serial {s}"));
    }
    let row = adw::ActionRow::builder().title(d.known.name).subtitle(&sub).build();
    let (icon, tip) = if d.accessible { ("emblem-ok-symbolic", "Ready") } else { ("dialog-warning-symbolic", "Needs the permission: Setup, then Install next to \u{201c}Permission for your boards and programmer\u{201d}") };
    let img = gtk::Image::from_icon_name(icon);
    img.set_tooltip_text(Some(tip));
    row.add_suffix(&img);
    row.upcast()
}

fn drive_row(d: &disks::Disk) -> gtk::Widget {
    let sub = match &d.blocked {
        Some(why) => format!("{} · {} · Not offered: {}", d.path(), d.size_text(), why),
        None => format!("{} · {} · Can take an OS image", d.path(), d.size_text()),
    };
    let row = adw::ActionRow::builder().title(&d.model).subtitle(&sub).build();
    if d.blocked.is_some() {
        row.add_css_class("dim-label");
        row.add_suffix(&gtk::Image::from_icon_name("action-unavailable-symbolic"));
    } else {
        row.add_suffix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
    }
    row.upcast()
}

fn refresh_tools(ui: &Rc<Ui>) {
    let st = deps::check();
    let mut rows: Vec<gtk::Widget> = Vec::new();
    let rule = udev::installed();
    {
        let row = adw::ActionRow::builder()
            .title("Permission for your boards and programmer")
            .subtitle(if rule { "Installed: you can use them without being an administrator." } else { "Needed once so Mix Flasher can open the CH341A, Flipper and boards." })
            .build();
        if rule {
            row.add_suffix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
        } else {
            let b = gtk::Button::builder().label("Install").valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
            let ui2 = ui.clone();
            b.connect_clicked(move |b| install(&ui2, b, Vec::new(), true));
            row.add_suffix(&b);
        }
        rows.push(row.upcast());
    }
    for s in &st {
        let sub = match s.found {
            Some(b) => format!("{} \u{b7} installed ({b})", s.tool.why),
            None => format!("{} \u{b7} not installed", s.tool.why),
        };
        let row = adw::ActionRow::builder().title(s.tool.name).subtitle(&sub).build();
        if s.found.is_some() {
            row.add_suffix(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
        } else {
            let b = gtk::Button::builder().label("Install").valign(gtk::Align::Center).build();
            let (ui2, tool) = (ui.clone(), s.tool);
            b.connect_clicked(move |b| install(&ui2, b, vec![tool], false));
            row.add_suffix(&b);
        }
        rows.push(row.upcast());
    }
    fill(&ui.tools, rows, "");
    let missing = st.iter().filter(|s| s.found.is_none()).count() + usize::from(!rule);
    ui.setup_banner.set_title(&format!("{missing} thing{} Mix Flasher uses still need installing.", if missing == 1 { "" } else { "s" }));
    ui.setup_banner.set_revealed(missing > 0);
}

// ----- small layout helpers -----

/// Smart-home and other devices: a safety checklist that must be ticked first, then a chip finder.
fn reverse_engineer_page() -> gtk::Widget {
    use fb_core::smarthome;

    let checks = boxed_list();
    let boxes: Vec<gtk::CheckButton> = smarthome::MAINS_CHECKLIST
        .iter()
        .map(|item| {
            let cb = gtk::CheckButton::new();
            let row = adw::ActionRow::builder().use_markup(false).title(*item).title_lines(0).activatable_widget(&cb).build();
            row.add_prefix(&cb);
            checks.append(&row);
            cb
        })
        .collect();

    let entry = gtk::SearchEntry::builder().placeholder_text("Type what\u{2019}s printed on the module or chip, e.g. CB3S, ESP-12F, W25Q64").build();
    entry.set_sensitive(false);
    let results = boxed_list();
    fill(&results, Vec::new(), "Tick every safety item above, then type a marking.");

    let update_lock = {
        let (boxes, entry, results) = (boxes.clone(), entry.clone(), results.clone());
        move || {
            let ready = boxes.iter().all(gtk::CheckButton::is_active);
            entry.set_sensitive(ready);
            if !ready {
                entry.set_text("");
                fill(&results, Vec::new(), "Tick every safety item above, then type a marking.");
            }
        }
    };
    for cb in &boxes {
        let f = update_lock.clone();
        cb.connect_toggled(move |_| f());
    }
    {
        let results = results.clone();
        entry.connect_search_changed(move |e| {
            let text = e.text();
            let rows: Vec<gtk::Widget> = smarthome::identify(&text)
                .into_iter()
                .map(|c| {
                    let mut sub = format!("Tools: {}", c.tools.join(", "));
                    if !c.firmwares.is_empty() {
                        sub.push_str(&format!("\nOpen firmware: {}", c.firmwares.join(", ")));
                    }
                    sub.push_str(&format!("\nFlashing mode: {}", c.flash_mode));
                    if let Some(w) = c.warning {
                        sub.push_str(&format!("\n\u{26a0} {w}"));
                    }
                    adw::ActionRow::builder().use_markup(false).title(c.name).subtitle(sub).subtitle_lines(0).build().upcast()
                })
                .collect();
            let empty = if text.trim().is_empty() { "Type a marking." } else { "Not in the list yet. You can still back it up with a USB-serial adapter or the clip." };
            fill(&results, rows, empty);
        });
    }

    column(&[
        section("Before you open anything", "Smart bulbs, plugs and switches run from the wall. Tick each one.", &checks),
        section_widget(
            "What\u{2019}s inside?",
            "The steps are always: identify, back up the whole chip (three matching reads), look inside, then write, with the backup ready to restore. Your own devices only.",
            &[entry.upcast(), results.upcast()],
        ),
    ])
}

fn boxed_list() -> gtk::ListBox {
    let l = gtk::ListBox::new();
    l.set_selection_mode(gtk::SelectionMode::None);
    l.add_css_class("boxed-list");
    l
}

fn fill(list: &gtk::ListBox, rows: Vec<gtk::Widget>, empty: &str) {
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    if rows.is_empty() && !empty.is_empty() {
        let r = adw::ActionRow::builder().title(empty).build();
        r.add_css_class("dim-label");
        list.append(&r);
    }
    for r in rows {
        list.append(&r);
    }
}

fn section(title: &str, sub: &str, list: &gtk::ListBox) -> gtk::Widget {
    section_widget(title, sub, &[list.clone().upcast()])
}

fn section_widget(title: &str, sub: &str, body: &[gtk::Widget]) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let t = gtk::Label::builder().label(title).xalign(0.0).css_classes(["title-3"]).build();
    let s = gtk::Label::builder().label(sub).xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
    b.append(&t);
    b.append(&s);
    for w in body {
        b.append(w);
    }
    b.upcast()
}

fn column(parts: &[gtk::Widget]) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 28);
    b.set_margin_top(24);
    b.set_margin_bottom(24);
    b.set_margin_start(16);
    b.set_margin_end(16);
    for p in parts {
        b.append(p);
    }
    let clamp = adw::Clamp::builder().maximum_size(760).child(&b).build();
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build().upcast()
}
