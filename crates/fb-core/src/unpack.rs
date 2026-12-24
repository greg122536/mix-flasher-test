//! Opens the two kinds of packed download: a .zip holding a firmware file, and a Flipper update
//! package (.tgz). An archive never chooses where anything is written on this computer.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path};

/// Writes the file `name` from a .zip to `to`, only if its size and SHA-256 are the checked ones.
pub fn zip_member(zip: &Path, name: &str, size: u64, sha256: &str, to: &Path) -> Result<(), String> {
    let bad = |e: &dyn std::fmt::Display| format!("Couldn't unpack {name}: {e}. Nothing was written.");
    let file = fs::File::open(zip).map_err(|e| bad(&e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| bad(&e))?;
    let entry = archive.by_name(name).map_err(|e| bad(&e))?;
    let mut body = Vec::new();
    // One byte more than expected is enough to know it's wrong, however much it unpacks to.
    entry.take(size + 1).read_to_end(&mut body).map_err(|e| bad(&e))?;
    if body.len() as u64 != size || crate::bios::sha256_hex(&body) != sha256 {
        return Err(bad(&"it isn't the checked version"));
    }
    fs::write(to, body).map_err(|e| bad(&e))
}

/// A Flipper update package, checked and held in memory.
#[derive(Debug)]
pub struct UpdatePackage {
    /// Its folder name, used under /ext/update on the Flipper.
    pub dir: String,
    /// (file name, contents).
    pub files: Vec<(String, Vec<u8>)>,
}

const MANIFEST: &str = "update.fuf";
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 32;

/// The chip settings ("option bytes") every standard update package carries. A package with any
/// other values is refused: wrong ones can lock the Flipper or stop it starting for good.
const STOCK_OPTION_BYTES: [(&str, &str); 3] = [
    ("OB reference", "AA 79 8F 0D 55 06 00 02 FF 01 00 00 00 00 00 00 00 00 00 80 FF 01 00 00 FF 00 00 00 00 00 FF 00 FF 00 00 00 00 00 FF 00 FF 01 00 00 00 00 00 00 00 00 00 00 FF 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 FF 3F 00 00 D7 10 00 00 28 01 00 00 00 5C 4B 96 FF A3 B4 68"),
    ("OB mask", "FF 7F 8F 0F FF 7F 8F 0F FF 01 00 00 FF 01 00 00 FF 01 00 80 FF 01 00 80 FF 00 FF 00 FF 00 FF 00 FF 00 FF 00 FF 00 FF 00 FF 01 00 00 FF 01 00 00 FF 01 00 00 FF 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 FF 3F 00 00 FF 3F 00 00 FF 11 00 00 FF 11 00 00 FF FF FF FE FF FF FF FE"),
    ("OB write mask", "00 7E 8F 0F 00 7E 8F 0F 00 00 00 00 00 00 00 00 00 00 00 80 00 00 00 80 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 FF 3F 00 00 FF 3F 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"),
];

/// Reads a .tgz update package: one folder of plain files with a manifest for the Flipper Zero.
pub fn update_package(tgz: &Path) -> Result<UpdatePackage, String> {
    let bad = |why: &str| format!("This isn't a Flipper update package Mix Flasher will use: {why}. Nothing was copied.");
    let file = fs::File::open(tgz).map_err(|e| bad(&e.to_string()))?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut dir: Option<String> = None;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut seen = HashSet::new();
    let mut total = 0;
    for entry in archive.entries().map_err(|e| bad(&e.to_string()))? {
        let entry = entry.map_err(|e| bad(&e.to_string()))?;
        let kind = entry.header().entry_type();
        let parts = plain_parts(&entry.path().map_err(|e| bad(&e.to_string()))?).ok_or_else(|| bad("it has a file name that isn't plain"))?;
        let top = parts.first().ok_or_else(|| bad("it has an empty name"))?;
        if dir.get_or_insert_with(|| top.clone()) != top {
            return Err(bad("it has more than one folder"));
        }
        match (parts.len(), kind.is_dir(), kind.is_file()) {
            (1, true, _) => {}
            (2, _, true) => {
                total += entry.size();
                if total > MAX_TOTAL || files.len() >= MAX_FILES || !seen.insert(parts[1].clone()) {
                    return Err(bad("it has too much in it, or a file twice"));
                }
                let mut body = Vec::new();
                entry.take(MAX_TOTAL).read_to_end(&mut body).map_err(|e| bad(&e.to_string()))?;
                files.push((parts[1].clone(), body));
            }
            _ => return Err(bad("it holds something other than plain files in one folder")),
        }
    }
    let dir = dir.ok_or_else(|| bad("it's empty"))?;
    let manifest = files.iter().find(|(n, _)| n == MANIFEST).ok_or_else(|| bad("it has no update.fuf"))?;
    check_manifest(&String::from_utf8_lossy(&manifest.1), &seen).map_err(|why| bad(&why))?;
    Ok(UpdatePackage { dir, files })
}

/// Reads a .tar.gz that holds plain files in one flat folder (like RuView's firmware bundles).
/// Anything else (links, sub-folders, odd names, too much) is refused.
pub fn flat_tgz(tgz: &Path, max_files: usize, max_total: u64) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let bad = |why: &str| format!("The download couldn't be unpacked safely: {why}. Nothing was written.");
    let file = fs::File::open(tgz).map_err(|e| bad(&e.to_string()))?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut out = std::collections::BTreeMap::new();
    let mut total = 0u64;
    for entry in archive.entries().map_err(|e| bad(&e.to_string()))? {
        let entry = entry.map_err(|e| bad(&e.to_string()))?;
        let kind = entry.header().entry_type();
        let path = entry.path().map_err(|e| bad(&e.to_string()))?.into_owned();
        let names: Vec<String> = path
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| match c {
                Component::Normal(n) => n.to_str().filter(|n| crate::install::safe_name(n) == *n).map(String::from),
                _ => None,
            })
            .collect::<Option<_>>()
            .ok_or_else(|| bad("a file name isn't plain"))?;
        match (names.len(), kind.is_dir(), kind.is_file()) {
            (0, true, _) => {}
            (1, _, true) => {
                total += entry.size();
                if total > max_total || out.len() >= max_files || out.contains_key(&names[0]) {
                    return Err(bad("it has too much in it, or a file twice"));
                }
                let mut body = Vec::new();
                entry.take(max_total).read_to_end(&mut body).map_err(|e| bad(&e.to_string()))?;
                out.insert(names[0].clone(), body);
            }
            _ => return Err(bad("it holds something other than plain files")),
        }
    }
    Ok(out)
}

/// The names in a path, if every one is plain (no "..", spaces or anything odd).
fn plain_parts(p: &Path) -> Option<Vec<String>> {
    p.components()
        .map(|c| match c {
            Component::Normal(n) => n.to_str().filter(|n| crate::install::safe_name(n) == *n).map(String::from),
            _ => None,
        })
        .collect()
}

fn check_manifest(text: &str, files: &HashSet<String>) -> Result<(), String> {
    let mut keys: HashMap<&str, &str> = HashMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        if let Some((k, v)) = line.split_once(':') {
            if keys.insert(k.trim(), v.trim()).is_some() {
                return Err(format!("its list says \"{}\" twice", k.trim()));
            }
        }
    }
    let get = |k: &str| keys.get(k).copied().unwrap_or("");
    if get("Filetype") != "Flipper firmware upgrade configuration" {
        return Err("its update.fuf isn't a Flipper update list".into());
    }
    if get("Target") != "7" {
        return Err("it's for a different hardware target, not the Flipper Zero (f7)".into());
    }
    for (key, needed) in [("Loader", true), ("Firmware", true), ("Radio", false), ("Resources", false), ("Splashscreen", false)] {
        let name = get(key);
        if (needed || !name.is_empty()) && !files.contains(name) {
            return Err(format!("the {key} file it names is missing"));
        }
    }
    if STOCK_OPTION_BYTES.iter().any(|(k, v)| get(k) != *v) {
        return Err("it would change the chip's protection settings from the standard ones".into());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mf-unpack-{}-{name}", std::process::id()))
    }

    pub(crate) fn manifest() -> String {
        let mut m = "Filetype: Flipper firmware upgrade configuration\nVersion: 2\nTarget: 7\nLoader: updater.bin\nFirmware: firmware.dfu\n".to_string();
        for (k, v) in STOCK_OPTION_BYTES {
            m.push_str(&format!("{k}: {v}\n"));
        }
        m
    }

    /// A small package: the given manifest plus the loader and firmware it names.
    pub(crate) fn package(name: &str, manifest: &str, extra: &[&str]) -> PathBuf {
        let path = tmp(name);
        let gz = flate2::write::GzEncoder::new(fs::File::create(&path).unwrap(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        let mut names = vec!["f7-update-x/update.fuf", "f7-update-x/updater.bin", "f7-update-x/firmware.dfu"];
        names.extend(extra);
        for n in names {
            let body = if n.ends_with("update.fuf") { manifest.as_bytes() } else { b"data" };
            let mut h = tar::Header::new_gnu();
            // Written by hand so a test can put a bad name in.
            h.as_gnu_mut().unwrap().name[..n.len()].copy_from_slice(n.as_bytes());
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append(&h, body).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap().flush().unwrap();
        path
    }

    #[test]
    fn a_good_package_is_read() {
        let p = package("good", &manifest(), &[]);
        let got = update_package(&p).unwrap();
        assert_eq!(got.dir, "f7-update-x");
        assert_eq!(got.files.len(), 3);
        let _ = fs::remove_file(p);
    }

    #[test]
    fn odd_packages_are_refused() {
        let other_target = manifest().replace("Target: 7", "Target: 18");
        let locked = manifest().replace("OB reference: AA", "OB reference: CC");
        let no_radio = manifest() + "Radio: radio.bin\n";
        let twice = manifest() + "Target: 7\n";
        for (i, (m, extra, why)) in [
            (other_target, "", "hardware target"),
            (locked, "", "protection"),
            (no_radio, "", "missing"),
            (twice, "", "twice"),
            (manifest(), "f7-update-x/../evil", "plain"),
            (manifest(), "other/file.bin", "more than one folder"),
            (manifest(), "f7-update-x/sub/file.bin", "plain files"),
        ]
        .into_iter()
        .enumerate()
        {
            let extras: Vec<&str> = [extra].into_iter().filter(|e| !e.is_empty()).collect();
            let p = package(&format!("bad{i}"), &m, &extras);
            let e = update_package(&p).unwrap_err();
            assert!(e.contains(why), "{why}: {e}");
            let _ = fs::remove_file(p);
        }
    }

    #[test]
    fn only_the_checked_file_comes_out_of_a_zip() {
        let (zip_path, out) = (tmp("a.zip"), tmp("out.uf2"));
        let mut w = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        w.start_file("fw.uf2", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"hello").unwrap();
        w.finish().unwrap();
        let sha = crate::bios::sha256_hex(b"hello");
        assert!(zip_member(&zip_path, "fw.uf2", 4, &sha, &out).is_err());
        assert!(zip_member(&zip_path, "fw.uf2", 5, &"0".repeat(64), &out).is_err());
        assert!(zip_member(&zip_path, "other.uf2", 5, &sha, &out).is_err());
        assert!(!out.exists());
        zip_member(&zip_path, "fw.uf2", 5, &sha, &out).unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"hello");
        let _ = (fs::remove_file(zip_path), fs::remove_file(out));
    }
}
