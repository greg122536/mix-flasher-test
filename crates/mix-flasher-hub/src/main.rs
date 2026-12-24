//! Mix Flasher hub: the Live view on a Raspberry Pi's 3.5 inch touch screen, with no desktop.
//!
//! Sensors send here over the home network (UDP 5005, home addresses only) or a USB cable. The
//! picture comes from the same renderer as the desktop window and goes straight to the Linux
//! framebuffer. Setup is in packaging/pi-hub/.

mod config;
mod screen;
mod sense;
mod touch;
mod ui;
mod usb;

use config::Config;
use fb_core::render::{draw, Canvas};
use fb_core::ruview::UDP_PORT;
use std::io::Read;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

/// What the reading threads send to the main loop.
pub enum Msg {
    Touch(touch::Sample),
    /// A packet from a sensor on a USB cable.
    Usb(Vec<u8>),
}

const USAGE: &str = "mix-flasher-hub [--config FILE] [--touch-test]\n\
  --config FILE  settings (default /etc/mix-flasher-hub.conf)\n\
  --touch-test   print what the touch panel reports, for setting it up";

struct Args {
    config: PathBuf,
    touch_test: bool,
}

fn args(mut a: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args { config: PathBuf::from(config::DEFAULT_PATH), touch_test: false };
    while let Some(arg) = a.next() {
        match arg.as_str() {
            "--config" => out.config = a.next().ok_or(USAGE)?.into(),
            "--touch-test" => out.touch_test = true,
            _ => return Err(USAGE.to_string()),
        }
    }
    Ok(out)
}

fn touch_path(cfg: &Config) -> Option<PathBuf> {
    cfg.touch_device.clone().or_else(|| std::fs::read_to_string("/proc/bus/input/devices").ok().and_then(|t| touch::find_device(&t)))
}

/// Reads the panel until it goes away.
fn read_touch(path: &Path, to: &SyncSender<Msg>) -> std::io::Result<()> {
    let mut f = std::fs::File::open(path)?;
    let mut samples = touch::Assembler::default();
    let mut buf = [0u8; touch::EVENT_SIZE];
    loop {
        f.read_exact(&mut buf)?;
        if let Some(s) = touch::parse_event(&buf, touch::EVENT_SIZE).and_then(|e| samples.push(e)) {
            if to.send(Msg::Touch(s)).is_err() {
                return Ok(());
            }
        }
    }
}

fn touch_test(cfg: &Config) -> Result<(), String> {
    let path = touch_path(cfg).ok_or("No ADS7846 or XPT2046 touch panel found.")?;
    println!("Touch the corners of the screen ({}). Ctrl+C to stop.", path.display());
    let (tx, rx) = sync_channel(64);
    let p = path.clone();
    let reader = std::thread::spawn(move || read_touch(&p, &tx));
    for msg in rx {
        if let Msg::Touch(s) = msg {
            let (x, y) = cfg.calibration.apply(s.x, s.y, 480, 320);
            println!("raw {} {}  ->  screen {x:.0} {y:.0}  {}", s.x, s.y, if s.down { "down" } else { "up" });
        }
    }
    reader.join().map_err(|_| "the touch reader stopped")?.map_err(|e| format!("Can't read {}: {e}", path.display()))
}

fn listen() -> Result<UdpSocket, String> {
    UdpSocket::bind(("0.0.0.0", UDP_PORT))
        .and_then(|s| s.set_nonblocking(true).map(|()| s))
        .map_err(|e| format!("Can't listen on {UDP_PORT}: {e}"))
}

fn run(cfg: &Config) -> Result<(), String> {
    fb_core::install::Dirs::make_private().map_err(|e| format!("Couldn't make the data folder private: {e}"))?;
    let mut sense = sense::Sense::load(&fb_core::install::Dirs::data());
    let mut screen = screen::Screen::open(cfg.framebuffer.as_deref(), cfg.size, cfg.bits)?;
    let (w, h) = screen.geometry.canvas_size();
    #[allow(clippy::cast_precision_loss)]
    let (wf, hf) = (w as f32, h as f32);
    eprintln!("Drawing on {} ({}x{}, {} bit).", screen.path.display(), screen.geometry.w, screen.geometry.h, screen.geometry.bits);

    let (tx, rx) = sync_channel::<Msg>(1024);
    // The panel's driver may come up after this program does, so keep looking for it.
    {
        let (tx, cfg) = (tx.clone(), cfg.clone());
        std::thread::spawn(move || loop {
            if let Some(path) = touch_path(&cfg) {
                if let Err(e) = read_touch(&path, &tx) {
                    eprintln!("Touch panel {}: {e}", path.display());
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        });
    }
    let mut have_touch = false;

    let mut ui = ui::Ui::new(&sense.room, cfg.privacy_accepted);
    let mut gestures = touch::Recognizer::default();
    let ports = usb::Ports::default();
    let mut socket: Option<Result<UdpSocket, String>> = None;
    let mut cv = Canvas::new(w, h);
    let start = Instant::now();
    let period = Duration::from_secs(1) / cfg.fps;
    let (mut last_scan, mut last_write) = (None::<Instant>, Instant::now());

    loop {
        let frame = Instant::now();
        let now = start.elapsed().as_secs_f64();
        // Nothing is listened to until the privacy screen has been agreed to.
        if ui.agreed {
            if socket.is_none() {
                socket = Some(listen());
            }
            if let Some(Ok(s)) = &socket {
                let mut buf = [0u8; 4096];
                for _ in 0..2000 {
                    let Ok((n, from)) = s.recv_from(&mut buf) else { break };
                    sense.network(&buf[..n], now, from.ip());
                }
            }
            if last_scan.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
                last_scan = Some(Instant::now());
                ports.scan(&tx);
                // If the port was taken (another sensing program), try again.
                if matches!(socket, Some(Err(_))) {
                    socket = Some(listen());
                }
            }
        }
        if let Some(g) = gestures.tick(now) {
            ui.handle(g, &sense.room, wf, hf);
        }

        if !ui.agreed {
            have_touch = have_touch || touch_path(cfg).is_some();
            ui::draw_privacy(&mut cv, have_touch);
        } else if ui.help {
            // Sensing and learning carry on behind the help.
            let _ = sense.live(now);
            ui::draw_help(&mut cv);
        } else {
            let mut live = sense.live(now);
            if let Some(Err(e)) = &socket {
                live.banner = Some(e.clone());
            }
            #[allow(clippy::cast_possible_truncation)]
            draw(&mut cv, &sense.room, ui.view, &live, now as f32);
            ui::draw_chrome(&mut cv, ui.view_name(), gestures.finger());
        }
        // Once a second regardless, in case the console wrote over the picture.
        let force = last_write.elapsed() >= Duration::from_secs(1);
        if force {
            last_write = Instant::now();
        }
        screen.show(&cv, force).map_err(|e| format!("Can't write to the screen: {e}"))?;

        // Sleep until the next frame, taking touches and cable packets as they come. Always a
        // little sleep, so a slow frame can't use a whole core.
        let deadline = (frame + period).max(Instant::now() + Duration::from_millis(10));
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Msg::Touch(s)) => {
                    let at = cfg.calibration.apply(s.x, s.y, w, h);
                    for g in gestures.update(s.down, at, start.elapsed().as_secs_f64()) {
                        ui.handle(g, &sense.room, wf, hf);
                    }
                }
                Ok(Msg::Usb(p)) => {
                    if ui.agreed {
                        sense.cable(&p, start.elapsed().as_secs_f64());
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return Err("internal channel closed".into()),
            }
            if Instant::now() >= deadline {
                break;
            }
        }
    }
}

fn main() -> std::process::ExitCode {
    let result = args(std::env::args().skip(1)).and_then(|a| {
        let (cfg, bad) = Config::parse(&std::fs::read_to_string(&a.config).unwrap_or_default());
        for b in bad {
            eprintln!("{}: {b}", a.config.display());
        }
        if a.touch_test {
            touch_test(&cfg)
        } else {
            run(&cfg)
        }
    });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
