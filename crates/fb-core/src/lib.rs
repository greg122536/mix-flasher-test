//! Mix Flasher core: finds programmers, boards and removable drives, and checks which tools are installed.
//!
//! Linux only. Everything here reads sysfs and /proc, so it needs no root and no extra libraries.

#[cfg(not(target_os = "linux"))]
compile_error!("Mix Flasher runs on Linux only.");

pub mod autoinstall;
pub mod bios;
pub mod catalog;
pub mod chipguard;
pub mod connect;
pub mod deps;
pub mod devices;
pub mod disks;
pub mod flipper;
pub mod helper;
pub mod install;
pub mod learn;
pub mod locate;
pub mod myrepos;
pub mod oslist;
pub mod oswrite;
pub mod online;
pub mod pictures;
pub mod probe;
pub mod programmer;
pub mod render;
pub mod runner;
pub mod room;
pub mod sensing;
pub mod ruview;
pub mod smarthome;
pub mod sorting;
#[cfg(test)]
mod stress;
pub mod tomography;
pub mod udev;
pub mod vitals;
pub mod wire;
