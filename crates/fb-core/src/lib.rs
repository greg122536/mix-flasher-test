//! Mix Flasher core: finds programmers, boards and removable drives, and checks which tools are installed.
//!
//! Linux only. Everything here reads sysfs and /proc, so it needs no root and no extra libraries.

#[cfg(not(target_os = "linux"))]
compile_error!("Mix Flasher runs on Linux only.");

pub mod autoinstall;
pub mod bios;
pub mod corebuild;
pub mod catalog;
pub mod chipguard;
pub mod connect;
pub mod deps;
pub mod devices;
pub mod disks;
pub mod flipper;
pub mod flipper_check;
pub mod gpu;
pub mod helper;
pub mod install;
pub mod lan;
pub mod learn;
pub mod locate;
pub mod myrepos;
pub mod oslist;
pub mod oswrite;
pub mod output;
pub mod owner;
pub mod online;
pub mod opening;
pub mod pictures;
pub mod pihelper;
pub mod probe;
pub mod programmer;
pub mod render;
pub mod runner;
pub mod room;
pub mod sensing;
pub mod ruview;
pub mod smarthome;
pub mod sorting;
pub mod spaces;
#[cfg(test)]
mod stress;
pub mod tomography;
pub mod udev;
pub mod unpack;
pub mod vitals;
pub mod wiring;
pub mod wire;
pub mod wallscan;

#[cfg(test)]
mod ci_tests {
    /// The hours box on "Run workflow" is free text; it must stay a number, never become a program.
    #[test]
    fn the_overnight_hours_box_cant_run_commands() {
        let yml = include_str!("../../../.github/workflows/overnight.yml");
        let marker = std::env::temp_dir().join(format!("mf-awk-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let lines: Vec<&str> = yml.lines().map(str::trim).filter(|l| l.starts_with("export FB_STRESS_SECS=")).collect();
        assert!(!lines.is_empty());
        for line in lines {
            let out = std::process::Command::new("bash")
                .args(["-c", &format!("{line}; echo \"$FB_STRESS_SECS\"")])
                .env("STRESS_HOURS", format!("1; system(\"touch {}\")", marker.display()))
                .output()
                .unwrap();
            assert!(!marker.exists(), "the text was run: {line}");
            let ok = std::process::Command::new("bash").args(["-c", &format!("{line}; echo \"$FB_STRESS_SECS\"")]).env("STRESS_HOURS", "9").output().unwrap();
            assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "18000", "{}", String::from_utf8_lossy(&out.stderr));
        }
        let _ = std::fs::remove_file(&marker);
    }
}
