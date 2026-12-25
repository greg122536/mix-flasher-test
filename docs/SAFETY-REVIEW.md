# Safety review

What was checked so Mix Flasher can't damage your machines, what can't be checked without your hardware, and the order to test it in.

## Where things stand (December 2026)

The app now reads and writes: BIOS chips through the CH341A, boards, USB sticks and SD cards, and other computers through SSH and the Pi helper. Every write waits for you to press Write, and the riskiest ones ask you to type a word (FLASH or ERASE). The rules below guard them, and all are covered by automatic tests. None of it has been tried on your real hardware yet: follow the safe order at the end.

## Rules that are enforced and tested

| Risk | Rule | Where |
|---|---|---|
| Wiping a drive inside the computer | Only USB drives and SD cards are ever offered. NVMe, SATA (even when it claims to be removable), eMMC and virtual disks are blocked with no override | `disks.rs` |
| Wiping the drive the system runs from | Every system folder (`/`, `/boot`, `/home`, `/usr`, `/var`...) and swap is traced through LUKS, LVM, RAID and multi-drive btrfs to the real drives, which are blocked | `disks.rs` |
| Guessing wrong about the system drive | If any system folder or swap can't be traced (ZFS, bcache, loop, unknown device), every drive is blocked | `disks.rs` |
| Flashing this computer's own BIOS | flashprog only gets the CH341A or a Pico. `internal`, `linux_mtd`, `linux_spi` and anything unknown are refused, and options can't be slipped in through the port name | `programmer.rs` |
| A board taken for the BIOS programmer | The CH341A is matched by exact ID (1a86:5512). The CH340 on boards shares the vendor but never matches. Only one entry in the table can ever be a programmer | `devices.rs` |
| A Flipper taken for another STM32 device | Its USB name must say "Flipper" | `devices.rs` |
| Too-wide USB permissions | udev rules generated from the device table. A test fails if they drift apart, if WCH's whole vendor ID is ever granted, or if world-writable permissions appear | `devices.rs` |
| A typed chat ID running as a command | The bridge is started with separate arguments, never a shell | `projects.rs` |
| Overwriting your edited projects | Exporting a built-in project refuses if the folder exists | `projects.rs` |
| Opening a mains device while it's live | The Reverse engineer finder stays locked until every safety item is ticked, and locks again if one is unticked | `main.rs` |
| Writing a BIOS with no way back | Three reads must match before writing; backups saved 0600; you type FLASH; 1.8 V chips and images missing the Intel ME region are refused | `bios.rs` |
| Writing a system image to the wrong drive | Only unblocked USB drives and SD cards are offered, checked again (same drive, same size, still removable) right before writing; the write script itself refuses anything but `/dev/sdX` and `/dev/mmcblkN`; the stick is read back and compared | `oswrite.rs` |
| A bad or tampered download | Every system image is checked against the publisher's checksum, from the same site, before it's written | `oslist.rs` |
| Hands-off install wiping the wrong computer | Off unless you turn it on; you type ERASE; the password is stored only as a hash, the settings file is 0600 and deleted after | `autoinstall.rs` |
| The Pi helper giving away the Pi | Its sudo rule allows only `fb-helper`, checked with `visudo` first; only files in `~/fb-images` can be shown to the other computer | `helper.rs`, `fb-helper` |
| A Pi helper installing just because it was plugged in | Only a "carries everything" helper keeps a job; it needs the button held 3 s (let go first) or a typed code; one use, expiry, 10 power-ups, 5 wrong codes | `fb-helper`, `pihelper.rs` |
| A hands-off install erasing the wrong disk | With a model or size stated, the installer stops unless exactly one built-in disk matches | `autoinstall.rs` |
| An address turned into an SSH option | Addresses must be plain `user@host` with no spaces and can't start with `-`; every command uses `--` and quoting | `myrepos.rs` |
| Running a stranger's code | Online projects ask before building and build in a container; README commands are only offered if they run files from the project itself, never `curl | sh` | `online.rs`, `myrepos.rs` |
| Installing tools behind your back | Setup shows exactly what will be installed and asks for your password each time | `runner.rs`, `main.rs` |
| "Check my Flipper" changing something | Only read commands plus one small test file, `/ext/.mixflasher-check`, removed again; the clock and firmware change only from their own buttons; the SD card is never formatted | `flipper.rs`, `flipper_check.rs` |
| Wrong tool for a smart-home chip | A marking match is only a suggestion; the flashing tool's own chip check must agree before writing. Lockable chips warn that unlocking erases them | `smarthome.rs` |

## Chip safeguards (December 2026)

Aimed at the ways a chip gets destroyed or locked for good, not just written wrong.

| Risk | Safeguard |
|---|---|
| Burning eFuses, fuses or lock bits (ESP32 flash voltage, AVR fuses, STM32 read protection, Pico 2 one-time memory) | Refused for every program, from every page and every project, by one last check that every command passes through (`chipguard`). Reading them stays allowed |
| A "force" switch skipping a tool's own check that the firmware is for this chip | Refused (esptool `--force`, avrdude `-F`/`-u`, flashprog `-f`) |
| Write protection that can be permanent on some flash chips | Only status, list and disable are allowed |
| A downloaded or catalogue project that sets fuses, burns a bootloader or writes the board with its own command | Its settings and scripts are read before building; it's refused with the reason |
| Writing while the clip has slipped to the other chip, or onto a different chip than was backed up | Right before writing, the chip is checked again and read once more |
| Writing with no way back (a backup of another computer of the same size counted before) | That read must match a saved backup exactly, or nothing is written |
| A BIOS file of the wrong kind (only the BIOS part for a full-image chip, or the reverse) | Refused before writing |
| 5 V on the data lines (the common black CH341A) | The 3.3 V multimeter check, before the clip goes on a computer |
| 1.8 V chips on a 3.3 V programmer | Refused |
| A write that doesn't check out | flashprog reads it back; if it doesn't match, it says not to turn the computer on and offers the backup |

What software can't prevent: a clip put on backwards, the computer's battery or charger left
connected, or a 1.8 V chip with a wrong marking. The guide asks for each of these in its
checklist before the CH341A is plugged in.

## Zero-trust audit (December 2026)

Everything from outside was treated as hostile: the network, downloads, boards, online projects, other users on the computer and the build pipeline. Found and fixed:

| Hole | How it could be used | Fix |
|---|---|---|
| Setup wrote the USB permission rule to a predictable file in `/tmp`, then installed it as root | Another user on the computer swaps the file in between and gets their own rule (which can run programs) installed as root | No file: the rule is built into the app and passed straight to the root step |
| Pi setup copied the helper to `/tmp` on the Pi, then installed it as root | Another Pi user swaps it and gets root | Copied into a private folder in your home; its SHA-256 is checked before and after installing; the sudo rule is checked before it's put in place |
| The Pi helper (runs as root) attached `~/fb-images/NAME` by name | Swap the file for a link to the Pi's own SD card after the check: the other computer gets the Pi's whole disk | Opened once without following links, must be an ordinary file you own; the kernel is handed that open file |
| The drive-write script (runs as root) read whatever image path it was given | A program running as you passes a link to `/etc/shadow` and it's copied to your stick | Opened once, must be an ordinary file owned by the person who asked; the drive must be on USB or an SD card by the kernel's own view |
| Online projects were fetched with plain `git clone` | An address starting with `-`, a git transport that runs commands, or a link in the project pointing at `~/.ssh` | Only https on the project's own site, after `--`; other transports off; links fetched as plain files; no hooks or submodules |
| All online builds shared one tool cache | One project plants code in the tools used to build the next | One cache per project; builds drop all extra powers, can't gain privileges, limited processes and memory; PlatformIO version pinned |
| Pico firmware was copied out of the build box without checks | The project makes `firmware.uf2` a link to your files | Links refused; must be an ordinary file under 64 MB with valid UF2 blocks; plain file names only |
| GitLab release files could be hosted anywhere | A project points its "release" at any server | Only files hosted by the project's own site |
| Ubuntu images were checked only against a list from the same site | A hacked mirror swaps both the image and the list | Ubuntu's signature on the list is checked with its key, built in and pinned by fingerprint |
| Any device on the home network could pose as a sensor | Fake people, or a fake "nobody here" during a search | Each sensor is pinned to its address; impostors are dropped and you're warned |
| App folders could be readable by other users | Others read your BIOS backups or what the live view learned about your home | Both app folders are made private (0700) every time the app starts |
| The test workflow used movable action tags and piped install scripts into a shell | Someone changes the tag or script and runs code in the build | Actions pinned to exact commits, arduino-cli pinned with its checksum, official Rust image instead of a piped script, `--locked` builds, no stored token |
| The SSH address check trimmed spaces before checking (found by the stress test) | A typed address with a trailing space or line break could pass | The text is checked exactly as it's used |
| Building coreboot runs a large toolchain and downloaded code | The build reaches your files, or a changed coreboot is built | Container gets only its own work folder, no extra powers, runs as you; toolchain image pinned by digest; coreboot's release commit checked before building |
| A built coreboot image could carry a different descriptor or ME, or lose the network address | The computer won't start, the ME region changes, or the network card loses its address | Descriptor protection left as it was; the built image must keep the backup's descriptor, ME and network firmware byte for byte, or it's refused; it still goes through the normal write checks and typed FLASH |
| A shared coreboot setup could carry risky settings | Someone shares a setup that unlocks or changes the chip | A setup holds only three choices, checked against the list; anything else is refused |
| Your backup copied into the build folder | Left behind with your network address and serials | Private files, deleted as soon as the build ends |
| The graphics BIOS backup (root) saved and changed the owner of files inside your own folder | A program running as you puts a link where the first read goes; after you enter your password, a system file such as the password list becomes yours | Root saves into a folder only it can reach; the copy into your folder is made with your own rights, and root no longer changes any owner |
| The last-gate check could be passed by writing an option differently | `--programmer=internal`, `-pinternal`, `-fw`, `--forc`, `-qF`, `-Ulfuse:w:...`, `sudo -u root ...`, `env`/`timeout`/`sh -c` in front, or a burn command next to `summary` | Options are read the way each tool reads them; commands run through another program are checked too |
| A PlatformIO project could hide fuse or lock settings from the check | `name: value` instead of `=`, a value carried onto the next line, or settings moved to another file with `extra_configs` | The settings are read as PlatformIO reads them, every `.ini` file is checked, and extra files the check can't read are refused |
| A sketch folder with links was followed | A link in a project deletes a folder outside it, or copies one of your files into the firmware | Links are removed or skipped |
| Links were followed on arm64 and 32-bit ARM | The "don't follow links" flag was a number that means something else there, so a project's link could copy your file onto a board | The system's own constant is used |
| A crafted graphics BIOS file crashed the app | Opening it closes Mix Flasher | Every read of the file is checked |
| A USB drive's name or a board's serial number was read as text markup | A crafted device blanks or restyles its own line, for example to hide why a drive isn't offered | Shown as plain text |
| An unchecked download carried on from an old part file | Two different images with the same name are joined into one and written to a drive | Without a SHA-256 the old part is thrown away first |
| The built coreboot descriptor was compared only if it described itself sensibly | An image with an odd descriptor changes the region table or access rights unnoticed | The first 4 KiB are always compared byte for byte |
| The Pi helper set its clock from a job before checking it | A job that is then refused still moves the Pi's clock | Checked first; a refused job changes nothing |
| Keys typed all at once got more than five guesses at the start code | A keyboard that types very fast keeps guessing within one read | Guessing stops at the fifth wrong code |
| The overnight test's hours box was pasted into a program | Someone allowed to start the workflow runs commands in it | Passed as a number |

Still to do, can't be fixed from here:

- Other systems in Install a system (Debian, Fedora, Rocky, Alma, Proxmox, Alpine, Arch, Kali, Mint, CachyOS, openSUSE, Pop!_OS) are checked against their publisher's checksum over HTTPS, but not yet their signatures: their sites and keys can't be reached from the machine this was built on. NixOS publishes no signatures.
- Sensor packets can't be signed: the sensors run RuView's firmware, which doesn't support it. Address pinning stops other devices, not a device that takes over a sensor's address while it's off.

## Tests run

Latest (December 2026): 190 automatic tests, clippy clean, plus two stress tests that feed random and damaged input to every reader and simulate days of sensing (run for 7 hours in the overnight test). The stress test found that the SSH address check trimmed spaces before checking, so a typed address with a trailing space or line break could pass; fixed. Earlier results:

- 43 automatic tests (`cargo test -p fb-core`), all passing, including fake system layouts: an internal NVMe with a USB stick; a system installed on a USB drive; LUKS on USB; LVM on LUKS across two drives; RAID; multi-drive btrfs; swap on USB; `/home` and `/boot` on USB; ZFS and unknown roots; a SATA drive marked removable; soldered eMMC next to an SD card; broken sysfs loops.
- `cargo clippy` with every warning treated as an error: clean.
- The Uno sketches compiled and linked with avr-gcc against the official Arduino core, all warnings on: Blink, Button and LED, Serial hello.
- The Uno notifier's message handling run on a computer under memory checkers: normal messages, broken lines, a 500-character line, a message split in two, the button. No errors.
- The window run on a virtual screen: every tab draws, every built-in drive in the test machine shows as blocked, the Reverse engineer lock works both ways.
- `mix-flasher --probe` on the test machine: the system drive and every built-in drive blocked.

## What can't be tested here

There is no USB hardware in the build machine. Not yet tested on real devices: the CH341A, any board, the Flipper, a real USB stick or SD card, your laptops. Also untested: the ESP32 sketch compile (the ESP32 toolchain couldn't be downloaded here) and the package names on each distro.

## Safe order to test on your own hardware

1. `mix-flasher --probe` with nothing plugged in. Your system drive and every internal drive must say BLOCKED. If any internal drive doesn't, stop and send me the output.
2. Plug in a USB stick and run it again: only the stick should be offered.
3. Plug in the CH341A with **no clip and no chip**: it should show as the BIOS programmer. Plug in the Uno: it should show as a board, never as the programmer.
4. Flash Blink to the Uno. That proves the board path with nothing at risk.
5. When milestone 2 lands: practise reading a **cheap loose chip** (a W25Q64 costs a couple of dollars) in the CH341A's socket. Three reads must match.
6. Only then, the laptop: battery out, charger out, read-only backup first, three matching reads, keep the backup in two places before any write.

## Found and fixed during this review

- Built-in drives that report "removable" (hot-swap bays, some card readers) could have been offered. Now only USB drives and SD cards can be.
- `/home` or `/boot` on a device that couldn't be traced was skipped instead of blocking everything. Fixed.
- Encrypted or LVM volumes whose underlying drives couldn't be read were skipped. Fixed.
- bcache and loop roots counted as "found" without reaching a real drive. Fixed.
- Swap on an untraceable device was ignored. Fixed (zram and swap files are fine).
- "/usb" anywhere in a device path counted as USB. Now it must be a real USB root hub.

