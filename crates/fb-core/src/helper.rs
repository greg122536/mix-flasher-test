//! The Pi helper: a Raspberry Pi (Zero 2 W, 4 or 5) plugged into the other computer, acting as
//! its keyboard, mouse and USB drive, driven from this computer over SSH.
//!
//! Setting it up happens once in a terminal (so the Pi's password is typed there): an SSH key
//! for this computer, the small `fb-helper` program, a rule letting only that program run as
//! root without a password, and USB gadget mode at boot. After that every button here is one
//! `ssh` command with no password.

use crate::myrepos::{check_ssh_target, shell_quote};
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};

/// The program installed on the Pi.
pub const AGENT: &str = include_str!("../../../packaging/helper/fb-helper");

/// What the Pi reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub gadget: bool,
    pub connected: bool,
    pub state: String,
    pub drive: String,
    pub images: Vec<String>,
    /// "controlled" or "carries" (see [`crate::pihelper::Kind`]).
    pub kind: String,
    /// The job kept on a "carries everything" helper, in words; empty if none.
    pub job: String,
}

#[must_use]
pub fn parse_status(out: &str) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_str(out.lines().rev().find(|l| l.trim_start().starts_with('{'))?).ok()?;
    Some(Status {
        gadget: v["gadget"].as_bool().unwrap_or(false),
        connected: v["connected"].as_bool().unwrap_or(false),
        state: v["state"].as_str().unwrap_or("").to_string(),
        drive: v["drive"].as_str().unwrap_or("").to_string(),
        images: v["images"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        kind: v["kind"].as_str().unwrap_or("controlled").to_string(),
        job: v["job"]["image"].as_str().map(|i| match v["job"]["problem"].as_str() {
            Some(p) => format!("Job on the Pi: {i}. It will not run: {p}"),
            None => format!("Job on the Pi: {i}, started by the {}. {}", v["job"]["method"].as_str().unwrap_or("button"), v["job_state"].as_str().unwrap_or("")),
        }).unwrap_or_default(),
    })
}

/// Whether the Pi already has this very image.
pub fn has_image(target: &str, name: &str, sha256: &str) -> bool {
    run(target, &["have", name, sha256]).is_ok_and(|o| o.lines().any(|l| l.trim() == "YES"))
}

/// The one-time setup, run in a terminal.
#[must_use]
pub fn setup_script(target: &str, agent_file: &Path) -> String {
    let t = shell_quote(target);
    let a = shell_quote(&agent_file.display().to_string());
    // The helper runs as root on the Pi, so it is checked there against this copy's fingerprint.
    let sum = crate::bios::sha256_hex(AGENT.as_bytes());
    format!(
        "set -e\n\
         echo 'Setting up the Pi helper on {target}. You may be asked for the Pi'\"'\"'s password a few times.'\n\
         [ -f ~/.ssh/id_ed25519 ] || ssh-keygen -q -t ed25519 -N '' -f ~/.ssh/id_ed25519\n\
         ssh-copy-id -i ~/.ssh/id_ed25519.pub {t}\n\
         ssh -- {t} 'umask 077 && mkdir -p ~/.cache/mix-flasher && cat > ~/.cache/mix-flasher/fb-helper.new' < {a}\n\
         ssh -t -- {t} 'set -e; f=~/.cache/mix-flasher/fb-helper.new; [ \"$(sha256sum < \"$f\" | cut -d\" \" -f1)\" = {sum} ] || {{ echo \"The helper changed on the way. Stopping.\"; exit 1; }}; sudo install -o root -g root -m 755 \"$f\" /usr/local/bin/fb-helper; rm -f \"$f\"; [ \"$(sha256sum < /usr/local/bin/fb-helper | cut -d\" \" -f1)\" = {sum} ] || {{ echo \"The installed helper does not match. Stopping.\"; sudo rm -f /usr/local/bin/fb-helper; exit 1; }}; echo \"$USER ALL=(root) NOPASSWD: /usr/local/bin/fb-helper\" | sudo tee /etc/sudoers.d/fb-helper.new >/dev/null; sudo chmod 440 /etc/sudoers.d/fb-helper.new; sudo visudo -cf /etc/sudoers.d/fb-helper.new && sudo mv /etc/sudoers.d/fb-helper.new /etc/sudoers.d/fb-helper; sudo fb-helper setup'\n\
         echo\n\
         read -r -p 'Reboot the Pi now? [Y/n] ' a; case \"$a\" in n*|N*) ;; *) ssh -- {t} 'sudo reboot' || true ;; esac\n\
         echo; read -r -p 'Done. Press Enter to close this window.' _"
    )
}

/// `ssh` without prompts, running `fb-helper` with these words on the Pi.
pub fn argv(target: &str, words: &[&str]) -> Result<Vec<String>, String> {
    check_ssh_target(target)?;
    let mut remote = String::from("sudo -n /usr/local/bin/fb-helper");
    for w in words {
        remote.push(' ');
        remote.push_str(&shell_quote(w));
    }
    Ok(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--", target, &remote].iter().map(|s| (*s).to_string()).collect())
}

/// Runs a helper command and returns its output.
pub fn run(target: &str, words: &[&str]) -> Result<String, String> {
    let a = argv(target, words)?;
    let out = Command::new(&a[0]).args(&a[1..]).stdin(Stdio::null()).output().map_err(|e| format!("Couldn't start ssh: {e}"))?;
    // The Pi's tools may colour their output: shown as plain text.
    let text = crate::output::strip_ansi(&format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    if out.status.success() {
        return Ok(text);
    }
    if text.contains("Permission denied") || text.contains("password is required") {
        Err("The Pi didn't let Mix Flasher in. Press \u{201c}Set up the Pi\u{201d} first.".into())
    } else if text.contains("not found") || text.contains("No such file") {
        Err("The helper isn't installed on the Pi yet. Press \u{201c}Set up the Pi\u{201d}.".into())
    } else if text.contains("timed out") || text.contains("Could not resolve") || text.contains("No route") || text.contains("refused") {
        Err("Can't reach the Pi. Is it on, on your network, and is the address right?".into())
    } else {
        Err(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The Pi didn't answer.").trim_start_matches("ERROR: ").to_string())
    }
}

/// A safe file name for the Pi's image folder.
#[must_use]
pub fn image_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    let n = n.trim_start_matches('.').to_string();
    if n.is_empty() { "image.iso".into() } else { n }
}

/// Sends an image to the Pi's `~/fb-images`, reporting bytes sent, then checks its SHA-256 there.
pub fn send_image(target: &str, file: &Path, sha256: &str, mut sent: impl FnMut(u64)) -> Result<String, String> {
    check_ssh_target(target)?;
    let name = image_name(&file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let q = shell_quote(&name);
    let remote = format!("mkdir -p ~/fb-images && cat > ~/fb-images/{q}.part && cd ~/fb-images && sha256sum {q}.part | cut -d' ' -f1 && mv {q}.part {q}");
    let mut child = Command::new("ssh").args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--", target, &remote]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Couldn't start ssh: {e}"))?;
    let mut input = child.stdin.take().ok_or("ssh didn't start")?;
    let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        input.write_all(&buf[..n]).map_err(|_| "The connection to the Pi dropped.".to_string())?;
        total += n as u64;
        sent(total);
    }
    drop(input);
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let got = String::from_utf8_lossy(&out.stdout).trim().to_lowercase();
    if !out.status.success() {
        let err = crate::output::strip_ansi(&String::from_utf8_lossy(&out.stderr));
        return Err(format!("Sending to the Pi failed: {}", err.lines().last().unwrap_or("")));
    }
    if got != sha256.to_lowercase() {
        return Err("The copy on the Pi doesn't match (it was changed on the way). Try again.".into());
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_quoted_and_targets_checked() {
        let a = argv("pi@helper.local", &["type", "it's $(reboot)"]).unwrap();
        assert_eq!(a[0], "ssh");
        assert_eq!(a.last().unwrap(), "sudo -n /usr/local/bin/fb-helper 'type' 'it'\\''s $(reboot)'");
        assert!(argv("-oProxyCommand=x", &["status"]).is_err());
    }

    #[test]
    fn status_and_names() {
        let s = parse_status("noise\n{\"gadget\": true, \"connected\": true, \"state\": \"configured\", \"drive\": \"u.iso\", \"images\": [\"u.iso\"]}\n").unwrap();
        assert!(s.connected && s.drive == "u.iso" && s.images == ["u.iso"]);
        assert!(parse_status("ERROR: x").is_none());
        assert_eq!(image_name("ubuntu 26.04 (server).iso"), "ubuntu_26.04__server_.iso");
        assert_eq!(image_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(image_name(".hidden"), "hidden");
    }

    #[test]
    fn setup_runs_the_agent_with_sudo_rules_checked() {
        let s = setup_script("pi@helper.local", Path::new("/tmp/a b/fb-helper"));
        assert!(s.contains("ssh-copy-id -i ~/.ssh/id_ed25519.pub 'pi@helper.local'"));
        assert!(s.contains("< '/tmp/a b/fb-helper'"));
        assert!(s.contains("visudo -cf"));
        assert!(AGENT.starts_with("#!/usr/bin/env python3"));
    }

    /// Runs the helper's pure parts with Python: key reports and the image-folder guard.
    #[test]
    fn the_agent_types_and_guards_its_folder() {
        if Command::new("python3").arg("-V").output().is_err() {
            return;
        }
        let home = std::env::temp_dir().join(format!("fbh-{}", std::process::id()));
        std::fs::create_dir_all(home.join("fb-images")).unwrap();
        std::fs::write(home.join("fb-images/u.iso"), b"x").unwrap();
        std::fs::write(home.join("secret"), b"x").unwrap();
        // A planted link to another file must never be shown to the other computer.
        std::os::unix::fs::symlink(home.join("secret"), home.join("fb-images/link.iso")).unwrap();
        let code = r#"
import sys, types, os, pwd
m = types.ModuleType("fbh"); exec(compile(sys.stdin.read(), "fb-helper", "exec"), m.__dict__)
m.images_dir = lambda: os.environ["FBH_HOME"] + "/fb-images"
assert m.char_report("A") == bytes([2,0,4,0,0,0,0,0])
assert m.char_report("?") == bytes([2,0,0x38,0,0,0,0,0])
assert m.char_report("é") is None
assert m.combo_report("ctrl+alt+delete") == bytes([5,0,0x4c,0,0,0,0,0])
assert m.combo_report("F12")[2] == 0x45
assert len(m.KEYBOARD) == 63 and len(m.MOUSE) == 52
fd = m.open_image("u.iso"); assert os.readlink(f"/proc/self/fd/{fd}").endswith("/fb-images/u.iso"); os.close(fd)
for bad in ["../secret", "", ".x", "/etc/passwd", "nope.iso", "link.iso"]:
    try:
        m.open_image(bad); raise SystemExit("allowed " + bad)
    except ValueError:
        pass
print("OK")
"#;
        let mut c = Command::new("python3").args(["-I", "-c", code]).env("FBH_HOME", &home).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(AGENT.as_bytes()).unwrap();
        let out = c.wait_with_output().unwrap();
        let _ = std::fs::remove_dir_all(&home);
        assert!(String::from_utf8_lossy(&out.stdout).contains("OK"), "{}", String::from_utf8_lossy(&out.stderr));
    }
}
