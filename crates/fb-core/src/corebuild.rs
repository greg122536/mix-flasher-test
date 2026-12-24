//! "Build my own coreboot": a coreboot image for a supported computer, built in a container
//! from a pinned coreboot release, using the Intel parts (descriptor, ME, network firmware) from
//! the owner's own backup. Nothing here writes to a chip: the result goes through the BIOS
//! tab's normal write step with all its checks.
//!
//! Only boards where the build needs nothing but the backup are offered: the X230, T430 and
//! OptiPlex 9010 SFF (Sandy/Ivy Bridge, coreboot's own memory setup). The T440p/W541 need
//! Intel's mrc.bin (coreboot's own Haswell memory setup is unfinished) and the X200/T400 need a
//! generated descriptor: those go the prebuilt Libreboot way instead.

use std::path::{Path, PathBuf};

/// coreboot release 26.12; the commit is checked after cloning.
pub const CB_TAG: &str = "26.12";
pub const CB_COMMIT: &str = "d0eb345a82e6e1244982013d3c5a962f59948b96";
/// coreboot's own server first, then its official GitHub mirror.
pub const CB_REPOS: [&str; 2] = ["https://review.coreboot.org/coreboot.git", "https://github.com/coreboot/coreboot.git"];
/// coreboot's toolchain image, pinned by digest.
pub const SDK_IMAGE: &str = "docker.io/coreboot/coreboot-sdk:2026-09-27_97eb3c4d52@sha256:59e184a7db1af6dfd9437913c62fb47bf8443a5cc35635b2dd1a39c752a4361c";
/// The only submodules these boards need.
pub const SUBMODULES: [&str; 3] = ["3rdparty/intel-microcode", "3rdparty/libgfxinit", "3rdparty/libhwbase"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Board {
    /// The BIOS tab's computer id.
    pub computer: &'static str,
    pub name: &'static str,
    pub options: &'static [&'static str],
    /// Something the owner must confirm first, if any.
    pub confirm: &'static str,
}

pub const BOARDS: &[Board] = &[
    Board { computer: "x230", name: "ThinkPad X230", options: &["CONFIG_VENDOR_LENOVO=y", "CONFIG_BOARD_LENOVO_X230=y"], confirm: "" },
    Board { computer: "t430", name: "ThinkPad T430", options: &["CONFIG_VENDOR_LENOVO=y", "CONFIG_BOARD_LENOVO_T430=y"], confirm: "" },
    Board {
        computer: "optiplex",
        name: "Dell OptiPlex 9010 SFF",
        options: &["CONFIG_VENDOR_DELL=y", "CONFIG_BOARD_DELL_OPTIPLEX_9010=y"],
        confirm: "This is only for the OptiPlex 9010 in the small (SFF) case. A 7010, or a 9010 in a mini-tower or desktop case, has a different board: it wouldn't start.",
    },
];

#[must_use]
pub fn board(computer: &str) -> Option<&'static Board> {
    BOARDS.iter().find(|b| b.computer == computer)
}

/// Why a computer the BIOS tab knows can't be built here (and what to do instead).
#[must_use]
pub fn not_here(computer: &str) -> Option<&'static str> {
    match computer {
        "t440p" => Some("The T440p and W541 need Intel's memory setup file (mrc.bin), which Mix Flasher doesn't download for you: use Libreboot's ready-made image for your model instead."),
        "x200" | "t400" => Some("These need a specially made flash descriptor: use Libreboot's ready-made image for your model instead."),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payload {
    /// Starts systems the old way, like a classic BIOS. Works with nearly everything.
    SeaBios,
    /// A UEFI setup (edk2), for systems that want UEFI.
    Uefi,
}

/// A choice that can be saved and shared: only these three things, checked against the list,
/// so nobody can hand over a setup that changes anything risky.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub computer: String,
    pub payload: Payload,
    pub picture: bool,
}

impl Setup {
    #[must_use]
    pub fn to_json(&self) -> String {
        let p = match self.payload {
            Payload::SeaBios => "seabios",
            Payload::Uefi => "uefi",
        };
        format!("{{\"computer\": \"{}\", \"payload\": \"{p}\", \"picture\": {}}}\n", self.computer, self.picture)
    }

    pub fn from_json(text: &str) -> Result<Setup, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|_| "That isn't a saved coreboot setup.".to_string())?;
        let obj = v.as_object().ok_or("That isn't a saved coreboot setup.")?;
        if obj.keys().any(|k| !["computer", "payload", "picture"].contains(&k.as_str())) {
            return Err("That setup has settings Mix Flasher doesn't allow; nothing was loaded.".into());
        }
        let computer = obj.get("computer").and_then(|c| c.as_str()).filter(|c| board(c).is_some()).ok_or("That setup is for a computer Mix Flasher can't build for.")?;
        let payload = match obj.get("payload").and_then(|p| p.as_str()) {
            Some("seabios") => Payload::SeaBios,
            Some("uefi") => Payload::Uefi,
            _ => return Err("That setup's start-up choice isn't one Mix Flasher knows.".into()),
        };
        let picture = obj.get("picture").and_then(serde_json::Value::as_bool).unwrap_or(false);
        Ok(Setup { computer: computer.into(), payload, picture })
    }
}

/// Paths inside the container.
pub const IFD: &str = "/work/blobs/flashregion_0_flashdescriptor.bin";
pub const ME: &str = "/work/blobs/flashregion_2_intel_me.bin";
pub const GBE: &str = "/work/blobs/flashregion_3_gbe.bin";
pub const SPLASH: &str = "/work/splash.png";

/// The coreboot settings. Everything not listed keeps coreboot's default for the board.
#[must_use]
pub fn defconfig(b: &Board, payload: Payload, picture: bool) -> String {
    let mut out: Vec<String> = b.options.iter().map(|s| (*s).to_string()).collect();
    out.extend([
        "CONFIG_HAVE_IFD_BIN=y".into(),
        format!("CONFIG_IFD_BIN_PATH=\"{IFD}\""),
        "CONFIG_HAVE_ME_BIN=y".into(),
        format!("CONFIG_ME_BIN_PATH=\"{ME}\""),
        // Keep the descriptor's own region protection: coreboot's default would unlock every
        // region, which changes the descriptor and lets the running system rewrite the ME.
        "CONFIG_DO_NOT_TOUCH_DESCRIPTOR_REGION=y".into(),
        // The network firmware (with this computer's MAC address) is added by the build script
        // only if the backup has one.
        "CONFIG_MAINBOARD_USE_LIBGFXINIT=y".into(),
    ]);
    match payload {
        Payload::SeaBios => out.extend(["CONFIG_PAYLOAD_SEABIOS=y".into(), "CONFIG_SEABIOS_STABLE=y".into()]),
        Payload::Uefi => out.extend(["CONFIG_PAYLOAD_EDK2=y".into(), "CONFIG_EDK2_UEFIPAYLOAD=y".into()]),
    }
    if picture || payload == Payload::Uefi {
        out.push("CONFIG_GENERIC_LINEAR_FRAMEBUFFER=y".into());
    }
    if picture {
        out.extend([
            "CONFIG_BOOTSPLASH_IMAGE=y".into(),
            format!("CONFIG_BOOTSPLASH_FILE=\"{SPLASH}\""),
            "CONFIG_BOOTSPLASH_CONVERT=y".into(),
            "CONFIG_BOOTSPLASH_CONVERT_RESIZE=y".into(),
            "CONFIG_BOOTSPLASH_CONVERT_RESOLUTION=\"1024x768\"".into(),
            "CONFIG_BOOTSPLASH=y".into(),
        ]);
    }
    out.join("\n") + "\n"
}

/// The script run inside the container, in /work. It stops at the first error.
#[must_use]
pub fn build_script() -> String {
    let subs = SUBMODULES.join(" ");
    format!(
        r#"#!/bin/sh
set -eu
export HOME=/work/home
mkdir -p "$HOME" /work/out
# coreboot's own server, or its official GitHub mirror when that can't be reached.
if ! git ls-remote {primary} HEAD >/dev/null 2>&1; then
    git config --global url.https://github.com/coreboot/.insteadOf https://review.coreboot.org/
fi
if [ ! -d coreboot/.git ]; then
    git clone --depth 1 --branch {tag} {primary} coreboot || {{ rm -rf coreboot; git clone --depth 1 --branch {tag} {mirror} coreboot; }}
fi
cd coreboot
got=$(git rev-parse HEAD)
if [ "$got" != "{commit}" ]; then
    echo "coreboot {tag} isn't the release Mix Flasher checked (got $got). Stopping." >&2
    exit 1
fi
git submodule update --init --checkout --depth 1 {subs}
echo "== Taking the Intel parts from your backup"
make -C util/ifdtool >/dev/null
mkdir -p /work/blobs
(cd /work/blobs && /work/coreboot/util/ifdtool/ifdtool -x /work/backup.rom >/dev/null)
cp /work/defconfig .config
if [ -s {gbe} ]; then printf 'CONFIG_HAVE_GBE_BIN=y\nCONFIG_GBE_BIN_PATH="{gbe}"\n' >> .config; fi
make olddefconfig
echo "== Building (this takes a while)"
make -j"$(nproc)"
cp build/coreboot.rom /work/out/coreboot.rom
cp .config /work/out/build.config
./build/cbfstool build/coreboot.rom print > /work/out/contents.txt
echo "== Built"
"#,
        primary = CB_REPOS[0],
        mirror = CB_REPOS[1],
        tag = CB_TAG,
        commit = CB_COMMIT,
        gbe = GBE,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Podman,
    Docker,
}

impl Engine {
    #[must_use]
    pub fn program(self) -> &'static str {
        match self {
            Engine::Podman => "podman",
            Engine::Docker => "docker",
        }
    }
}

/// The container command: only the work folder is shared, no extra rights, as this user.
#[must_use]
pub fn container_argv(engine: Engine, workdir: &Path, uid: u32, gid: u32, name: &str) -> Vec<String> {
    let mut a: Vec<String> = vec![engine.program().into(), "run".into(), "--rm".into(), format!("--name={name}"), "--security-opt=no-new-privileges".into(), "--cap-drop=ALL".into()];
    match engine {
        Engine::Podman => a.push("--userns=keep-id".into()),
        Engine::Docker => a.extend(["-u".into(), format!("{uid}:{gid}")]),
    }
    a.extend(["-v".into(), format!("{}:/work", workdir.display()), "-w".into(), "/work".into(), SDK_IMAGE.into(), "sh".into(), "/work/build.sh".into()]);
    a
}

/// A region of an Intel flash image (0 descriptor, 1 BIOS, 2 ME, 3 network), as a byte range.
#[must_use]
pub fn region(image: &[u8], n: usize) -> Option<std::ops::Range<usize>> {
    if !crate::bios::has_descriptor(image) {
        return None;
    }
    let word = |at: usize| image.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let flmap0 = word(0x14)?;
    let frba = (((flmap0 >> 16) & 0xff) as usize) << 4;
    let reg = word(frba + 4 * n)?;
    let base = ((reg & 0x7fff) as usize) << 12;
    let limit = ((((reg >> 16) & 0x7fff) as usize) << 12) | 0xfff;
    (limit > base && limit < image.len()).then_some(base..limit + 1)
}

/// The built image must fit the computer exactly and keep the backup's descriptor, ME and
/// network firmware byte for byte, or it isn't offered for writing.
pub fn check_output(built: &[u8], backup: &[u8], picture: bool, contents: &str) -> Result<(), String> {
    if built.len() != backup.len() {
        return Err(format!("The new image is {} bytes but your chips hold {}; it can't be used.", built.len(), backup.len()));
    }
    if !crate::bios::has_descriptor(built) {
        return Err("The new image has no flash descriptor; it can't be used.".into());
    }
    // The first 4 KiB hold the region table and access rights, whatever that table says of itself.
    if built.get(..4096) != backup.get(..4096) {
        return Err("The flash descriptor in the new image isn't exactly the one from your backup; it can't be used.".into());
    }
    for (n, what) in [(0, "flash descriptor"), (2, "Intel ME"), (3, "network firmware")] {
        match (region(built, n), region(backup, n)) {
            (Some(a), Some(b)) if a == b && built[a.clone()] == backup[b.clone()] => {}
            (None, None) => {}
            _ => return Err(format!("The {what} in the new image isn't exactly the one from your backup; it can't be used.")),
        }
    }
    if picture && !contents.contains("bootsplash.jpg") {
        return Err("The boot picture didn't make it into the image.".into());
    }
    Ok(())
}

/// The newest intact backup of each of a computer's chips, in chip order, joined into one
/// image (what the build starts from). `None` until every chip is backed up.
#[must_use]
pub fn full_backup(dir: &Path, computer: &str, chips: &[u64]) -> Option<(Vec<u8>, Vec<PathBuf>)> {
    let mut data = Vec::new();
    let mut used = Vec::new();
    for c in chips {
        let p = crate::bios::backups_for(dir, *c).into_iter().find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&format!("{computer}-"))))?;
        data.extend(std::fs::read(&p).ok()?);
        used.push(p);
    }
    (!chips.is_empty() && crate::bios::has_descriptor(&data)).then_some((data, used))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 12 MB image with a descriptor: regions 0 (4 KB), 3 network (8 KB), 2 ME (~5 MB), 1 BIOS.
    fn fake_image(fill: u8) -> Vec<u8> {
        let mut d = vec![fill; 12 * 1024 * 1024];
        d[0x10..0x14].copy_from_slice(&[0x5a, 0xa5, 0xf0, 0x0f]);
        d[0x14..0x18].copy_from_slice(&0x0004_0000u32.to_le_bytes()); // FRBA = 0x40
        let reg = |base: u32, limit: u32| ((limit >> 12) << 16) | (base >> 12);
        let regs = [reg(0, 0xfff), reg(0x50_0000, 0xbf_ffff), reg(0x3000, 0x4f_ffff), reg(0x1000, 0x2fff)];
        for (i, r) in regs.iter().enumerate() {
            d[0x40 + 4 * i..0x44 + 4 * i].copy_from_slice(&r.to_le_bytes());
        }
        d
    }

    #[test]
    fn regions_are_read_from_the_descriptor() {
        let d = fake_image(0);
        assert_eq!(region(&d, 0), Some(0..0x1000));
        assert_eq!(region(&d, 3), Some(0x1000..0x3000));
        assert_eq!(region(&d, 2), Some(0x3000..0x50_0000));
        assert_eq!(region(&[0u8; 4096], 0), None);
    }

    #[test]
    fn output_must_keep_the_backups_intel_parts() {
        let backup = fake_image(0x11);
        let mut built = backup.clone();
        built[0x60_0000] = 0x22; // the BIOS part may change
        assert!(check_output(&built, &backup, false, "").is_ok());
        let mut bad = built.clone();
        bad[0x2000] ^= 1; // network firmware (MAC address) changed
        assert!(check_output(&bad, &backup, false, "").unwrap_err().contains("network"));
        let mut bad = built.clone();
        bad[0x10_0000] ^= 1;
        assert!(check_output(&bad, &backup, false, "").unwrap_err().contains("ME"));
        assert!(check_output(&built[..8 * 1024 * 1024], &backup, false, "").is_err());
        assert!(check_output(&built, &backup, true, "fallback/payload").unwrap_err().contains("picture"));
        assert!(check_output(&built, &backup, true, "bootsplash.jpg  0x1000  bootsplash").is_ok());
    }

    #[test]
    fn settings_per_board_and_choice() {
        let x230 = board("x230").unwrap();
        let c = defconfig(x230, Payload::SeaBios, false);
        assert!(c.contains("CONFIG_BOARD_LENOVO_X230=y\n") && c.contains("CONFIG_PAYLOAD_SEABIOS=y\n"));
        assert!(c.contains(&format!("CONFIG_ME_BIN_PATH=\"{ME}\"")));
        assert!(!c.contains("BOOTSPLASH") && !c.contains("LINEAR_FRAMEBUFFER"));
        assert!(c.contains("CONFIG_DO_NOT_TOUCH_DESCRIPTOR_REGION=y\n"));
        let c = defconfig(board("optiplex").unwrap(), Payload::Uefi, true);
        assert!(c.contains("CONFIG_BOARD_DELL_OPTIPLEX_9010=y") && c.contains("CONFIG_PAYLOAD_EDK2=y"));
        assert!(c.contains("CONFIG_BOOTSPLASH_IMAGE=y") && c.contains("CONFIG_GENERIC_LINEAR_FRAMEBUFFER=y"));
        // Never anything that would change the Intel parts or the chip's protection.
        for b in BOARDS {
            for p in [Payload::SeaBios, Payload::Uefi] {
                let c = defconfig(b, p, true);
                assert!(!c.contains("ME_CLEANER") && !c.contains("LOCK") && !c.contains("UNLOCK"), "{c}");
            }
        }
        assert!(board("t440p").is_none() && not_here("t440p").is_some() && not_here("x200").is_some());
    }

    #[test]
    fn container_shares_only_the_work_folder() {
        let a = container_argv(Engine::Docker, Path::new("/home/me/.local/share/mix-flasher/coreboot-builds/x"), 1000, 1000, "mix-flasher-coreboot");
        assert_eq!(a.iter().filter(|x| *x == "-v").count(), 1);
        assert!(a.contains(&"--cap-drop=ALL".to_string()) && a.contains(&"1000:1000".to_string()));
        assert!(a.iter().all(|x| !x.contains("--privileged") && !x.contains("/dev")));
        assert!(a.contains(&SDK_IMAGE.to_string()) && SDK_IMAGE.contains("@sha256:"));
        let p = container_argv(Engine::Podman, Path::new("/w"), 1000, 1000, "n");
        assert!(p.contains(&"--userns=keep-id".to_string()));
    }

    #[test]
    fn the_script_checks_the_release() {
        let s = build_script();
        assert!(s.contains(CB_COMMIT) && s.contains("exit 1") && s.contains("set -eu"));
        assert!(s.contains("--branch 26.12"));
    }

    #[test]
    fn shared_setups_only_carry_safe_choices() {
        let s = Setup { computer: "x230".into(), payload: Payload::Uefi, picture: true };
        assert_eq!(Setup::from_json(&s.to_json()).unwrap(), s);
        assert!(Setup::from_json(r#"{"computer": "x230", "payload": "seabios", "picture": false, "extra": "CONFIG_X=y"}"#).is_err());
        assert!(Setup::from_json(r#"{"computer": "t440p", "payload": "seabios"}"#).is_err());
        assert!(Setup::from_json(r#"{"computer": "x230", "payload": "grub"}"#).is_err());
    }

    #[test]
    fn full_backup_joins_this_computers_chips_in_order() {
        let dir = std::env::temp_dir().join(format!("fb-cb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let img = fake_image(0x33);
        let (low, high) = img.split_at(8 * 1024 * 1024);
        crate::bios::save_backup(&dir, "x230", "chip1", "1", low).unwrap();
        assert!(full_backup(&dir, "x230", &[8 * 1024 * 1024, 4 * 1024 * 1024]).is_none());
        crate::bios::save_backup(&dir, "x230", "chip2", "1", high).unwrap();
        crate::bios::save_backup(&dir, "t430", "chip2", "2", &vec![0u8; 4 * 1024 * 1024]).unwrap();
        let (data, used) = full_backup(&dir, "x230", &[8 * 1024 * 1024, 4 * 1024 * 1024]).unwrap();
        assert_eq!(data, img);
        assert_eq!(used.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_descriptor_is_compared_even_when_it_describes_itself_badly() {
        // A descriptor whose own region entry makes no sense must not switch the comparison off.
        let mut backup = vec![0xffu8; 8192];
        backup[0x10..0x14].copy_from_slice(&[0x5a, 0xa5, 0xf0, 0x0f]);
        backup[0x14..0x18].copy_from_slice(&0x0004_0000u32.to_le_bytes()); // region table at 0x40
        for n in 0..4 {
            backup[0x40 + 4 * n..0x44 + 4 * n].copy_from_slice(&0x0000_7fffu32.to_le_bytes()); // unused
        }
        assert!(check_output(&backup, &backup, false, "").is_ok());
        let mut built = backup.clone();
        built[0x40..0x44].copy_from_slice(&0x0001_0000u32.to_le_bytes()); // rewritten region table
        built[0x60] = 0; // and the access rights
        assert!(check_output(&built, &backup, false, "").is_err());
        let mut built = backup.clone();
        built[0x60] = 0;
        assert!(check_output(&built, &backup, false, "").is_err());
    }

}
