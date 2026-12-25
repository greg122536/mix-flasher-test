> [!CAUTION]
> **UNTESTED: WORK IN PROGRESS. Not ready for real use.**
>
> This is the public test copy of Mix Flasher. It has not been tested on real hardware yet, and
> parts are still being built. It writes to BIOS chips, boards and drives: a mistake can leave a
> computer that won't start or a board that won't work. Don't use it on anything you can't
> afford to lose, and keep backups.

# Mix Flasher

A Linux app for putting things onto hardware safely, with one button wherever it can be
automatic and a clear prompt wherever your hands are needed.

| Page | What it does |
|---|---|
| **Start** | "What do you want to do?" cards, and a banner when tools are missing |
| **Flash a BIOS** | Step by step with a CH341A: 3.3 V check, chip, clip, three matching backups, then write or restore (you type FLASH) |
| **Projects** | Games, lights, music and tools for ESP32, Pico, Uno and Flipper Zero, folded by board and kind. Pick one, add files or paste code, press Write. Also searches GitHub, GitLab and Codeberg |
| **My GitHub** | Your own repositories, sorted by where each can go: a board, this computer, a Raspberry Pi or a server |
| **Install a system** | Ubuntu Server and 18 more, downloaded and checked, onto a USB stick or through a Pi that acts as the other computer's USB drive, keyboard and mouse. Optional hands-off Ubuntu install |
| **Plug in a board** | Pictures of where the cable goes and which buttons to press, for each board |
| **Reverse engineer** | Identify and back up smart plugs, bulbs and other gadgets you own |
| **Devices** | Everything plugged in, and which drives are blocked |
| **Setup** | Every tool Mix Flasher uses, installed with one button (your password is asked) |
| **Live view** | What Wi-Fi sensors see: learns your room from how it's used, shows people and how far they are from you in feet |

**Linux only** (CachyOS, Arch, Debian, Ubuntu, Pop!_OS, Fedora, openSUSE and others).

## Download and install

### CachyOS / Arch (recommended: a real package)

```bash
sudo pacman -S --needed git base-devel rust gtk4 libadwaita
git clone https://github.com/greg122536/mix-flasher-test.git
cd mix-flasher-test/packaging/arch
makepkg -si
```

That installs the app, its menu entry and the USB permission rule. Start it from the
app menu ("Mix Flasher") or by typing `mix-flasher`.

To update later: `cd mix-flasher-test && git pull && cd packaging/arch && makepkg -si`.

### Debian / Ubuntu / Pop!_OS (24.04 or newer)

```bash
sudo apt install git cargo libgtk-4-dev libadwaita-1-dev
git clone https://github.com/greg122536/mix-flasher-test.git && cd mix-flasher-test
cargo build --release
sudo install -Dm755 target/release/mix-flasher /usr/local/bin/mix-flasher
```

### Fedora

```bash
sudo dnf install git cargo gtk4-devel libadwaita-devel
git clone https://github.com/greg122536/mix-flasher-test.git && cd mix-flasher-test
cargo build --release
sudo install -Dm755 target/release/mix-flasher /usr/local/bin/mix-flasher
```

### Raspberry Pi

Raspberry Pi OS 13 (trixie) 64-bit has new enough GTK. Use the Debian steps above.

## First use

1. **Open Setup** (or press **Set up** on the banner). Press **Install everything missing**.
   It shows what it will install, then asks for your password once. This includes the
   permission rule for your boards and programmer.
2. **Unplug and replug** any board or programmer that was already plugged in.
3. Pick a card on **Start**. Every page tells you what to plug in and what to press, and
   waits for you where your hands are needed.

The full walk-through for each page is in [docs/GUIDE.md](docs/GUIDE.md).

## What Mix Flasher will never do

- Touch a drive built into your computer, or the drive your system runs from.
- Flash this computer's own BIOS chip.
- Write anything before you press Write (and type FLASH or ERASE where it asks).
- Install anything without showing you first and asking for your password.
- Keep your passwords: the hands-off installer stores only a scrambled form, and deletes
  even that when the stick is written.

More in [docs/SAFETY-REVIEW.md](docs/SAFETY-REVIEW.md).

## For developers

```bash
cargo test -p fb-core                      # 190 tests
cargo clippy --workspace --all-targets -- -D warnings
FB_STRESS_SECS=60 cargo test --release -p fb-core stress -- --ignored   # stress tests
```

The **full test** (`.github/workflows/overnight.yml`) takes about 35 minutes: build, lint,
tests, a live check that every system still downloads, every project compiled for its
board, the whole app built and tested on arm64, and two 15-minute stress rounds side by
side. Start it by pushing the `overnight-test` branch, or from the Actions tab (Run
workflow), where you can give the stress rounds more hours for a long soak.

- `crates/fb-core`: everything without a window (detection, safety rules, downloads,
  learning, tests).
- `crates/mix-flasher`: the GTK4 / libadwaita app.
- `projects/`: the built-in board projects.
- `packaging/`: Arch package, udev rule, desktop entry, the Pi helper.
- `docs/`: the guide and the safety review.

## Licence

None chosen yet. All rights reserved until the owner picks one.
