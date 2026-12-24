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
