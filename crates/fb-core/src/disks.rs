//! Drives the app may write an operating system image to.
//!
//! The rule: only drives plugged in over USB, and SD cards, are ever offered. Every drive built into
//! the computer (NVMe, SATA, eMMC, virtual disks, anything not on USB) is blocked with no override,
//! whatever the kernel's "removable" flag says, and so is any drive the running system uses. "Uses" is traced all the way down: a system folder on an encrypted (LUKS), LVM, RAID or
//! multi-drive btrfs volume, and active swap, all mark every physical drive underneath as the system's.
//! If the app can't work out which drive runs the computer (for example ZFS, or an unknown root device),
//! it offers no drive at all rather than guess.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// Mount points that mean "this drive runs the computer".
const SYSTEM_MOUNTS: &[&str] = &["/", "/boot", "/boot/efi", "/efi", "/home", "/usr", "/var", "/nix", "/gnu", "/opt", "/srv"];

/// Shown on every drive when the system drive couldn't be identified.
pub const UNKNOWN_SYSTEM: &str = "Mix Flasher couldn't tell which drive runs your computer, so it offers none. Nothing will be written.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// Kernel name, such as `sdb` or `mmcblk0`.
    pub name: String,
    pub model: String,
    pub bytes: u64,
    pub removable: bool,
    pub usb: bool,
    /// Built into the computer: never offered, no override.
    pub built_in: bool,
    /// Where its partitions are mounted right now (display only).
    pub mounts: Vec<String>,
    /// `None` if the app may write to it; otherwise the plain-language reason it may not.
    pub blocked: Option<String>,
}

impl Disk {
    pub fn path(&self) -> String {
        format!("/dev/{}", self.name)
    }

    /// Size for people: "29.7 GB".
    pub fn size_text(&self) -> String {
        let gb = self.bytes as f64 / 1e9;
        if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", self.bytes as f64 / 1e6) }
    }
}

/// Maps a partition's kernel name (`sdb1`, `mmcblk0p2`, `nvme0n1p3`) to its disk's name.
pub fn parent_disk(part: &str) -> String {
    if part.starts_with("mmcblk") || part.starts_with("nvme") || part.starts_with("loop") {
        if let Some(i) = part.rfind('p') {
            let (head, tail) = part.split_at(i);
            let digits = &tail[1..];
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && head.ends_with(|c: char| c.is_ascii_digit()) {
                return head.to_string();
            }
        }
        return part.to_string();
    }
    part.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()
}

/// Kernel names of real drives. Anything else under a system folder (bcache, loop, nbd, a network
/// block device...) can't be traced, so it counts as unknown.
fn is_drive_name(d: &str) -> bool {
    ["sd", "nvme", "mmcblk", "vd", "hd", "xvd"].iter().any(|p| d.starts_with(p))
}

/// Physical disks under a kernel block name, following device-mapper (LUKS, LVM) and md RAID through
/// `/sys/block/<name>/slaves`. Depth-limited so a broken sysfs can't loop forever.
/// Returns false if any branch couldn't be traced to a real drive: the caller must then fail closed.
fn physical(name: &str, sys_block: &Path, depth: u8, out: &mut BTreeSet<String>) -> bool {
    if depth > 8 {
        return false;
    }
    if name.starts_with("dm-") || name.starts_with("md") {
        let Ok(rd) = fs::read_dir(sys_block.join(name).join("slaves")) else { return false };
        let mut any = false;
        let mut complete = true;
        for s in rd.flatten() {
            any = true;
            complete &= physical(&s.file_name().to_string_lossy(), sys_block, depth + 1, out);
        }
        return any && complete;
    }
    let d = parent_disk(name);
    if !is_drive_name(&d) {
        return false;
    }
    out.insert(d);
    true
}

/// Undoes /proc/mounts escaping (`\040` for a space).
fn unescape(s: &str) -> String {
    s.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\")
}

/// Works out which physical disks the running system uses.
///
/// `canon` turns a device path such as `/dev/mapper/luks-root` into its kernel name (`dm-0`); it returns
/// `None` if the path doesn't exist. `btrfs` lists the member devices of each mounted btrfs filesystem.
/// Returns `Err` when the root filesystem can't be traced to a disk: the caller must then block every drive.
pub fn system_disks(
    proc_mounts: &str,
    proc_swaps: &str,
    sys_block: &Path,
    btrfs: &[Vec<String>],
    canon: &dyn Fn(&str) -> Option<String>,
) -> Result<BTreeSet<String>, String> {
    let mut sys = BTreeSet::new();
    let mut root_found = false;
    for line in proc_mounts.lines() {
        let mut f = line.split_whitespace();
        let (Some(src), Some(mnt)) = (f.next(), f.next()) else { continue };
        let mnt = unescape(mnt);
        if !SYSTEM_MOUNTS.contains(&mnt.as_str()) {
            continue;
        }
        if !src.starts_with("/dev/") {
            if mnt == "/" {
                return Err(format!("the root folder is on \"{src}\", which isn't a drive Mix Flasher can trace"));
            }
            continue; // a network share or tmpfs on /home or /var lives on no local drive
        }
        let untraceable = || Err(format!("{mnt} is on {src}, which Mix Flasher can't trace to a drive"));
        let Some(k) = canon(&unescape(src)) else { return untraceable() };
        let mut found = BTreeSet::new();
        if !physical(&k, sys_block, 0, &mut found) {
            return untraceable();
        }
        // A btrfs filesystem can span several drives: if one member is the system's, all are.
        for members in btrfs {
            if members.iter().any(|m| m == &k) {
                for m in members {
                    if !physical(m, sys_block, 0, &mut found) {
                        return untraceable();
                    }
                }
            }
        }
        if mnt == "/" {
            root_found = true;
        }
        sys.extend(found);
    }
    if !root_found {
        return Err("no root folder found in the mount list".into());
    }
    for line in proc_swaps.lines().skip(1) {
        if let Some(src) = line.split_whitespace().next() {
            // Swap files live on a filesystem already traced above; zram is compressed RAM.
            if !src.starts_with("/dev/") || src.starts_with("/dev/zram") {
                continue;
            }
            let traced = canon(&unescape(src)).is_some_and(|k| physical(&k, sys_block, 0, &mut sys));
            if !traced {
                return Err(format!("swap is on {src}, which Mix Flasher can't trace to a drive"));
            }
        }
    }
    Ok(sys)
}

/// Reads /proc/mounts-style text into disk name -> mount points (display only; follows dm/md too).
pub fn mounts_by_disk(proc_mounts: &str, sys_block: &Path, canon: &dyn Fn(&str) -> Option<String>) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for line in proc_mounts.lines() {
        let mut f = line.split_whitespace();
        let (Some(src), Some(mnt)) = (f.next(), f.next()) else { continue };
        if !src.starts_with("/dev/") {
            continue;
        }
        let Some(k) = canon(&unescape(src)) else { continue };
        let mut disks = BTreeSet::new();
        let _ = physical(&k, sys_block, 0, &mut disks); // display only: a partial answer is fine
        for d in disks {
            map.entry(d).or_default().push(unescape(mnt));
        }
    }
    map
}

/// Shown on every drive that is part of the computer.
pub const BUILT_IN: &str = "Built into this computer. Mix Flasher never touches these.";

/// Decides whether a drive may be written to, and if not, why not.
/// `external` is true only for a drive on USB or an SD card (see [`is_external`]).
pub fn judge(is_system: bool, external: bool, bytes: u64, read_only: bool) -> Option<String> {
    if is_system {
        return Some("This drive runs your computer.".into());
    }
    if !external {
        return Some(BUILT_IN.into());
    }
    if read_only {
        return Some("The drive is write-protected (check the lock switch on an SD card).".into());
    }
    if bytes == 0 {
        return Some("No card or media inside.".into());
    }
    if bytes > 2_000_000_000_000 {
        return Some("Larger than 2 TB: too big to be an SD card or stick, so it's left alone.".into());
    }
    None
}

/// True if the sysfs device path runs through a USB host controller's root hub (a path part such as `usb2`).
fn on_usb(canonical: &Path) -> bool {
    canonical.components().any(|c| {
        let c = c.as_os_str().to_string_lossy();
        c.strip_prefix("usb").is_some_and(|n| !n.is_empty() && n.chars().all(|d| d.is_ascii_digit()))
    })
}

/// Whether a drive is one Mix Flasher may ever offer: a USB drive (`sd*` on USB), or an SD card
/// (`mmcblk*` whose card type is "SD"). The kernel's "removable" flag is deliberately not trusted:
/// some built-in drives and hot-swap bays set it. NVMe, eMMC ("MMC"), virtual and Thunderbolt drives
/// are always built in.
pub fn is_external(name: &str, on_usb: bool, mmc_type: &str) -> bool {
    if name.starts_with("sd") {
        return on_usb;
    }
    if name.starts_with("mmcblk") {
        return on_usb || mmc_type == "SD";
    }
    false
}

/// Member devices of every mounted btrfs filesystem, from /sys/fs/btrfs/<uuid>/devices.
fn btrfs_members(sys_fs_btrfs: &Path) -> Vec<Vec<String>> {
    let Ok(rd) = fs::read_dir(sys_fs_btrfs) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| fs::read_dir(e.path().join("devices")).ok())
        .map(|d| d.flatten().map(|x| x.file_name().to_string_lossy().to_string()).collect())
        .collect()
}

/// Lists drives. `sys` is the sysfs root (normally /sys); the texts are /proc/mounts and /proc/swaps.
pub fn scan_at(sys: &Path, proc_mounts: &str, proc_swaps: &str, canon: &dyn Fn(&str) -> Option<String>) -> Vec<Disk> {
    let sys_block = sys.join("block");
    let system = system_disks(proc_mounts, proc_swaps, &sys_block, &btrfs_members(&sys.join("fs/btrfs")), canon);
    let mounts = mounts_by_disk(proc_mounts, &sys_block, canon);
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&sys_block) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !(name.starts_with("sd") || name.starts_with("mmcblk") || name.starts_with("nvme") || name.starts_with("vd")) {
            continue;
        }
        if name.starts_with("mmcblk") && (name.contains("boot") || name.contains("rpmb")) {
            continue; // eMMC hardware boot areas, not real drives
        }
        let p = e.path();
        let read = |f: &str| fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        let removable = read("removable") == "1";
        let usb = fs::canonicalize(&p).is_ok_and(|c| on_usb(&c));
        let built_in = !is_external(&name, usb, &read("device/type"));
        let bytes = read("size").parse::<u64>().unwrap_or(0).saturating_mul(512);
        let read_only = read("ro") == "1";
        let mut model = read("device/model");
        if model.is_empty() {
            model = if name.starts_with("mmcblk") { "SD card".into() } else { "Drive".into() };
        }
        let blocked = match &system {
            Err(_) => Some(UNKNOWN_SYSTEM.to_string()),
            Ok(s) => judge(s.contains(&name), !built_in, bytes, read_only),
        };
        out.push(Disk { blocked, mounts: mounts.get(&name).cloned().unwrap_or_default(), name, model, bytes, removable, usb, built_in });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Turns a real device path into its kernel name by following symlinks (/dev/mapper/x -> /dev/dm-0).
pub fn canon_real(path: &str) -> Option<String> {
    let p: PathBuf = fs::canonicalize(path).ok()?;
    let s = p.to_string_lossy();
    s.strip_prefix("/dev/").map(|x| x.to_string())
}

/// Lists drives on the real system.
pub fn scan() -> Vec<Disk> {
    scan_at(
        Path::new("/sys"),
        &fs::read_to_string("/proc/mounts").unwrap_or_default(),
        &fs::read_to_string("/proc/swaps").unwrap_or_default(),
        &canon_real,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Device paths map to themselves, except the mapper names given.
    fn canon_with(map: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |p: &str| {
            if let Some((_, k)) = map.iter().find(|(from, _)| *from == p) {
                return Some(k.to_string());
            }
            if p == "/dev/root" { None } else { p.strip_prefix("/dev/").map(|s| s.to_string()) }
        }
    }

    /// Builds a fake /sys with the given block devices (name, plugged in over USB, size in sectors), dm
    /// slaves and btrfs members. USB drives live under a usb1 root hub, like the real sysfs, and
    /// /sys/block/<name> is a link to the device, as it is on a real system.
    fn fake_sys(tag: &str, disks: &[(&str, bool, u64)], slaves: &[(&str, &[&str])], btrfs: &[&[&str]]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("fb-sys-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("block")).unwrap();
        for (n, usb, size) in disks {
            let real = if *usb {
                root.join("devices/pci0000:00/0000:00:14.0/usb1/1-1/1-1:1.0/host0/block").join(n)
            } else {
                root.join("devices/pci0000:00/0000:00:1d.0/nvme/block").join(n)
            };
            fs::create_dir_all(&real).unwrap();
            let d = root.join("block").join(n);
            std::os::unix::fs::symlink(&real, &d).unwrap();
            fs::write(d.join("removable"), if *usb { "1\n" } else { "0\n" }).unwrap();
            fs::write(d.join("size"), format!("{size}\n")).unwrap();
            fs::write(d.join("ro"), "0\n").unwrap();
        }
        for (dm, under) in slaves {
            let s = root.join("block").join(dm).join("slaves"); // dm/md devices: plain folders are enough
            fs::create_dir_all(&s).unwrap();
            for u in *under {
                fs::create_dir_all(s.join(u)).unwrap();
            }
        }
        for (i, members) in btrfs.iter().enumerate() {
            let d = root.join("fs/btrfs").join(format!("uuid{i}")).join("devices");
            fs::create_dir_all(&d).unwrap();
            for m in *members {
                fs::create_dir_all(d.join(m)).unwrap();
            }
        }
        root
    }

    fn blocked_names(disks: &[Disk]) -> Vec<(String, bool)> {
        disks.iter().map(|d| (d.name.clone(), d.blocked.is_some())).collect()
    }

    #[test]
    fn partition_names_map_to_their_disk() {
        assert_eq!(parent_disk("sdb1"), "sdb");
        assert_eq!(parent_disk("sda"), "sda");
        assert_eq!(parent_disk("sdaa3"), "sdaa");
        assert_eq!(parent_disk("mmcblk0p2"), "mmcblk0");
        assert_eq!(parent_disk("mmcblk0"), "mmcblk0");
        assert_eq!(parent_disk("nvme0n1p3"), "nvme0n1");
        assert_eq!(parent_disk("nvme0n1"), "nvme0n1");
        assert_eq!(parent_disk("nvme10n2p11"), "nvme10n2");
        assert_eq!(parent_disk("vda1"), "vda");
    }

    #[test]
    fn plain_usb_stick_is_offered_and_internal_nvme_is_not() {
        let sys = fake_sys("plain", &[("nvme0n1", false, 1_000_000_000), ("sdb", true, 60_000_000)], &[], &[]);
        let d = scan_at(&sys, "/dev/nvme0n1p2 / btrfs rw 0 0\n/dev/sdb1 /run/media/rig/STICK vfat rw 0 0\n", "Filename\n", &canon_with(&[]));
        assert_eq!(blocked_names(&d), vec![("nvme0n1".into(), true), ("sdb".into(), false)]);
        assert_eq!(d[1].mounts, vec!["/run/media/rig/STICK".to_string()]);
    }

    #[test]
    fn system_on_a_removable_usb_drive_is_still_blocked() {
        let sys = fake_sys("usbroot", &[("sda", true, 120_000_000)], &[], &[]);
        let d = scan_at(&sys, "/dev/sda2 / ext4 rw 0 0\n", "", &canon_with(&[]));
        assert_eq!(d[0].blocked.as_deref(), Some("This drive runs your computer."));
    }

    #[test]
    fn encrypted_root_on_usb_is_traced_through_the_mapper() {
        // LUKS root on a removable USB SSD: /dev/mapper/luks-root -> dm-0 -> sdb2.
        let sys = fake_sys("luks", &[("sdb", true, 500_000_000), ("sdc", true, 60_000_000)], &[("dm-0", &["sdb2"])], &[]);
        let d = scan_at(&sys, "/dev/mapper/luks-root / btrfs rw 0 0\n", "", &canon_with(&[("/dev/mapper/luks-root", "dm-0")]));
        assert_eq!(blocked_names(&d), vec![("sdb".into(), true), ("sdc".into(), false)]);
    }

    #[test]
    fn lvm_on_luks_spanning_two_drives_blocks_both() {
        // root LV dm-1 -> dm-0 (LUKS) -> sda3 and sdb1.
        let sys = fake_sys("lvm", &[("sda", false, 900_000_000), ("sdb", true, 60_000_000), ("sdc", true, 60_000_000)], &[("dm-1", &["dm-0"]), ("dm-0", &["sda3", "sdb1"])], &[]);
        let d = scan_at(&sys, "/dev/mapper/vg-root / ext4 rw 0 0\n", "", &canon_with(&[("/dev/mapper/vg-root", "dm-1")]));
        assert_eq!(blocked_names(&d), vec![("sda".into(), true), ("sdb".into(), true), ("sdc".into(), false)]);
    }

    #[test]
    fn md_raid_members_are_all_system() {
        let sys = fake_sys("md", &[("sda", true, 60_000_000), ("sdb", true, 60_000_000)], &[("md0", &["sda1", "sdb1"])], &[]);
        let d = scan_at(&sys, "/dev/md0 / ext4 rw 0 0\n", "", &canon_with(&[]));
        assert!(d.iter().all(|x| x.blocked.is_some()));
    }

    #[test]
    fn multi_drive_btrfs_marks_every_member() {
        // Root btrfs on nvme0n1p2, with a second member on a USB drive that /proc/mounts never names.
        let sys = fake_sys("btrfs", &[("nvme0n1", false, 1_000_000_000), ("sdb", true, 60_000_000), ("sdc", true, 60_000_000)], &[], &[&["nvme0n1p2", "sdb1"]]);
        let d = scan_at(&sys, "/dev/nvme0n1p2 / btrfs rw 0 0\n", "", &canon_with(&[]));
        assert_eq!(blocked_names(&d), vec![("nvme0n1".into(), true), ("sdb".into(), true), ("sdc".into(), false)]);
    }

    #[test]
    fn swap_partition_on_a_usb_drive_blocks_it() {
        let sys = fake_sys("swap", &[("nvme0n1", false, 1_000_000_000), ("sdb", true, 60_000_000)], &[], &[]);
        let swaps = "Filename\tType\tSize\tUsed\tPriority\n/dev/sdb2 partition 8388604 0 -2\n";
        let d = scan_at(&sys, "/dev/nvme0n1p2 / ext4 rw 0 0\n", swaps, &canon_with(&[]));
        assert_eq!(blocked_names(&d), vec![("nvme0n1".into(), true), ("sdb".into(), true)]);
    }

    #[test]
    fn unknown_root_blocks_every_drive() {
        for (tag, mounts) in [("zfs", "rpool/ROOT/arch / zfs rw 0 0\n"), ("devroot", "/dev/root / ext4 rw 0 0\n"), ("none", "")] {
            let sys = fake_sys(tag, &[("sdb", true, 60_000_000)], &[], &[]);
            let d = scan_at(&sys, mounts, "", &canon_with(&[]));
            assert_eq!(d[0].blocked.as_deref(), Some(UNKNOWN_SYSTEM), "case {tag}");
        }
    }

    #[test]
    fn home_or_boot_on_a_usb_drive_also_blocks_it() {
        let sys = fake_sys("home", &[("nvme0n1", false, 1_000_000_000), ("sdb", true, 60_000_000), ("sdc", true, 60_000_000)], &[], &[]);
        let d = scan_at(&sys, "/dev/nvme0n1p2 / ext4 rw 0 0\n/dev/sdb1 /home ext4 rw 0 0\n/dev/sdc1 /boot vfat rw 0 0\n", "", &canon_with(&[]));
        assert!(d.iter().all(|x| x.blocked.is_some()));
    }

    #[test]
    fn mount_points_with_spaces_are_read_correctly() {
        let sys = fake_sys("space", &[("nvme0n1", false, 1_000_000_000), ("sdb", true, 60_000_000)], &[], &[]);
        let d = scan_at(&sys, "/dev/nvme0n1p2 / ext4 rw 0 0\n/dev/sdb1 /run/media/rig/MY\\040STICK vfat rw 0 0\n", "", &canon_with(&[]));
        assert_eq!(d[1].mounts, vec!["/run/media/rig/MY STICK".to_string()]);
        assert!(d[1].blocked.is_none());
    }

    #[test]
    fn internal_empty_locked_and_huge_drives_are_blocked() {
        assert_eq!(judge(false, false, 500_000_000_000, false).as_deref(), Some(BUILT_IN));
        assert!(judge(false, true, 0, false).unwrap().contains("No card"));
        assert!(judge(false, true, 4_000_000_000_000, false).unwrap().contains("2 TB"));
        assert!(judge(false, true, 32_000_000_000, true).unwrap().contains("write-protected"));
        assert_eq!(judge(false, true, 32_000_000_000, false), None);
    }

    #[test]
    fn only_usb_drives_and_sd_cards_count_as_external() {
        assert!(is_external("sdb", true, ""));
        assert!(!is_external("sda", false, "")); // SATA drive, even if it claims to be removable
        assert!(is_external("mmcblk0", false, "SD")); // card in the laptop's own slot
        assert!(!is_external("mmcblk0", false, "MMC")); // soldered eMMC storage
        assert!(!is_external("mmcblk0", false, "")); // unknown type: treated as built in
        assert!(!is_external("nvme0n1", true, ""));
        assert!(!is_external("vda", false, ""));
        assert!(on_usb(Path::new("/sys/devices/pci0000:00/0000:00:14.0/usb2/2-1/2-1:1.0/host3/target3:0:0/3:0:0:0/block/sdb")));
        assert!(!on_usb(Path::new("/sys/devices/pci0000:00/0000:00:17.0/ata1/host0/block/sda")));
        assert!(!on_usb(Path::new("/sys/devices/virtual/usbdisk/block/sdz"))); // "usb" in a name is not a USB hub
    }

    #[test]
    fn built_in_drives_are_blocked_even_when_marked_removable() {
        // A SATA drive in a hot-swap bay (removable=1) and soldered eMMC: both stay untouchable.
        let sys = fake_sys("builtin", &[("nvme0n1", false, 1_000_000_000), ("sda", false, 900_000_000), ("mmcblk0", false, 60_000_000), ("mmcblk1", false, 60_000_000)], &[], &[]);
        fs::write(sys.join("block/sda/removable"), "1\n").unwrap();
        fs::create_dir_all(sys.join("block/mmcblk0/device")).unwrap();
        fs::write(sys.join("block/mmcblk0/device/type"), "MMC\n").unwrap();
        fs::create_dir_all(sys.join("block/mmcblk1/device")).unwrap();
        fs::write(sys.join("block/mmcblk1/device/type"), "SD\n").unwrap();
        let d = scan_at(&sys, "/dev/nvme0n1p2 / ext4 rw 0 0\n", "", &canon_with(&[]));
        let by = |n: &str| d.iter().find(|x| x.name == n).unwrap().clone();
        assert_eq!(by("sda").blocked.as_deref(), Some(BUILT_IN));
        assert_eq!(by("mmcblk0").blocked.as_deref(), Some(BUILT_IN));
        assert!(by("mmcblk1").blocked.is_none(), "an SD card in the laptop's slot may be written");
        assert!(by("nvme0n1").blocked.is_some());
    }

    #[test]
    fn untraceable_system_folders_and_swap_block_everything() {
        let sys = fake_sys("untrace", &[("nvme0n1", false, 1_000_000_000), ("sdb", true, 60_000_000)], &[("dm-3", &[])], &[]);
        let ok_root = "/dev/nvme0n1p2 / ext4 rw 0 0\n";
        let cases: [(&str, String, &str); 5] = [
            ("home on a device path that doesn't resolve", format!("{ok_root}/dev/root /home ext4 rw 0 0\n"), ""),
            ("home on dm with no slaves", format!("{ok_root}/dev/dm-3 /home ext4 rw 0 0\n"), ""),
            ("root on bcache", "/dev/bcache0 / ext4 rw 0 0\n".into(), ""),
            ("root on a loop file", "/dev/loop0 / ext4 rw 0 0\n".into(), ""),
            ("swap on nbd", ok_root.into(), "Filename\n/dev/nbd0 partition 1 0 -2\n"),
        ];
        for (what, mounts, swaps) in cases {
            let d = scan_at(&sys, &mounts, swaps, &canon_with(&[]));
            assert!(d.iter().all(|x| x.blocked.as_deref() == Some(UNKNOWN_SYSTEM)), "{what}");
        }
        // zram swap, a swap file and a network /home are fine: the USB stick is still offered.
        let d = scan_at(&sys, &format!("{ok_root}nas:/home /home nfs rw 0 0\n"), "Filename\n/dev/zram0 partition 1 0 100\n/swapfile file 1 0 -2\n", &canon_with(&[]));
        assert!(d.iter().find(|x| x.name == "sdb").unwrap().blocked.is_none());
    }

    #[test]
    fn slave_loops_in_a_broken_sysfs_do_not_hang() {
        let sys = fake_sys("loop", &[("sdb", true, 60_000_000)], &[("dm-0", &["dm-1"]), ("dm-1", &["dm-0"])], &[]);
        let r = system_disks("/dev/dm-0 / ext4 rw 0 0\n", "", &sys.join("block"), &[], &canon_with(&[]));
        // Nothing physical underneath: root can't be traced, so it must fail closed.
        assert!(r.is_err());
    }
}
