# Mix Flasher guide

How to use each page, in the order most people need them. Every page also explains itself
on screen; this is the same help in one place.

## Before anything: Setup

1. Open **Setup** from the sidebar, or press **Set up** on the banner at the top of Start.
2. Press **Install everything missing**. A box lists exactly what will be installed. Press
   Install, then type your password when your system asks.
3. Unplug and replug anything that was already plugged in, so the new USB permission applies.

You can also install one tool at a time with its own **Install** button. Nothing is ever
installed without that box and your password.

## Flash a BIOS (CH341A)

What you need: a CH341A programmer, a SOIC-8 clip (or a probe for WSON chips), and the laptop
or desktop whose BIOS you're changing. Not this computer: Mix Flasher refuses to touch the
chip of the machine it runs on.

1. **Computer:** pick the machine (ThinkPad X230, T430, T440p, X200, OptiPlex...). The page
   shows where the chip is.
2. **Check:** the CH341A must put out 3.3 V, not 5 V. The page shows where to put a multimeter.
   Most cheap CH341As are 5 V on the data lines and can damage the chip; a fixed board or a
   Raspberry Pi Pico running serprog is safer.
3. **Ready:** unplug the laptop's charger and battery (and the CMOS coin cell where shown).
4. **Chip and clip:** clip on with pin 1 (red wire) on the dot, then plug the CH341A into
   this computer. Mix Flasher reads the chip's ID and tells you which wire to check if it fails.
5. **Backup:** it reads the chip three times. All three must match exactly before you can go
   on. The backup is saved only for you (other users can't read it). Keep a second copy on a
   USB stick.
6. **Next:** write coreboot, Libreboot or Heads, or put your backup back. You type FLASH to
   confirm. Chips that need 1.8 V, and images without the parts the laptop needs, are refused.

### Build my own coreboot (X230, T430, OptiPlex 9010 SFF)

After every chip of the computer is backed up, "Build my own coreboot…" appears in the last step.

- Choose how it starts systems: SeaBIOS (like a classic BIOS, starts almost anything) or UEFI.
- Optionally choose a boot picture (PNG or JPEG). It's fitted to 1024×768.
- Press Build. It needs podman (or docker). The first time it downloads coreboot's build tools
  (about 3 GB). coreboot 26.12 is fetched and its exact release is checked. The Intel parts
  (descriptor, ME, network firmware with your network address) come from your backup unchanged.
- The result must be the right size and keep those parts byte for byte, or it isn't offered.
  "Use this image" takes it to the normal write step: you still type FLASH, and a two-chip
  computer gets each chip's part.
- Builds are kept in `~/.local/share/mix-flasher/coreboot-builds/`, each with its settings, a
  README and a SHA-256. "Save this setup" makes a small file you can share; it can't carry
  anything but the computer, how it starts and whether there's a picture.

The T440p/W541 and X200/T400 aren't built here (they need parts Mix Flasher doesn't fetch). Use
Libreboot's ready-made image for them, and run Libreboot's "inject" step first.

## Projects (ESP32, Pico, Uno, Flipper Zero)

1. Plug the board in. It's found by itself and the page switches to it.
2. Projects are folded by kind (games, lights, music, tools...). Open a fold and pick one.
3. Optional: **Add file** to add your own files, or **Paste code** to paste a whole sketch.
4. Press **Write**. If the board needs a button held (Pico BOOTSEL, ESP32 BOOT), the page
   says so and waits.

**Search online** looks on GitHub, GitLab and Codeberg. Results are folded by what they
seem to be. Anything not checked by Mix Flasher asks before it's built, and builds run sealed
in a container.

New projects you add are sorted into the right fold by themselves.

## Flipper Zero

Choose **Flipper Zero** at the top of the Projects page.

- **Firmware**: Unleashed (with or without its extra apps) and Momentum are in the list. Add one
  and press **Write**. They unlock radio settings: use only frequencies and devices that are
  legal where you live and that you own.
- **Official firmware** (back to stock, or repair): download the update file (.tgz) from
  flipperzero.one/update, add it with **Add a file**, and press Write. Or use qFlipper.
- **Check my Flipper**: press **Check now**. It reports the firmware, radio, battery, SD card,
  region and clock as OK, Warning or Problem, with what to do. It writes only a small test file
  on the SD card and removes it. Fixes are separate buttons (install a firmware, set the
  clock). It never formats the card: do that on the Flipper under Settings > Storage.
- A Flipper can't run Linux or Android. Its extra software is apps (.fap) and firmwares.

### Hacking tools

Every board has a **Hacking tools** section (the second list on the Projects page). They're for
your own devices and networks: they listen, scan or debug, and none of them attacks anyone else's.

- **ESP32 boards:** Wi-Fi network scanner, Bluetooth scanner, Wi-Fi channel counter, Bluetooth
  tracker finder (AirTags and others that may be following you), Wi-Fi hot and cold, and a
  capture-the-flag box to practise web hacking on its own little network. The S3 also has
  capturing your own Wi-Fi for Wireshark, a USB macro button, an IR remote learner, an I2C
  scanner, a pin meter and a serial bridge.
- **Pico:** Raspberry Pi's debug probe (SWD and serial), a mouse jiggler, a macro button that
  types a saved line, a serial sniffer for gadgets' debug ports, an I2C scanner.
- **Uno:** a programmer for other chips (ArduinoISP), a logic probe, an I2C scanner, and the
  crack-the-safe game.
- **Flipper Zero:** the community firmwares, plus "Check my Flipper…" (battery, SD card, radio,
  firmware and clock, with buttons to fix what it can).

## My GitHub

1. The first time, press **Sign in to GitHub**. A terminal window opens your browser to
   sign in; then press the refresh button.
2. Your repositories appear folded by where they can go: ESP32, Pico, Uno, Flipper, Raspberry
   Pi, This computer, Server.
3. **Board** projects: choose the board model and sketch, then **Add to board**. It opens on
   Projects, ready to Write.
4. **This computer:** **Install** shows the commands it found in the project and runs the one
   you pick in a terminal window you can watch.
5. **Raspberry Pi / Server:** type the address (like `pi@raspberrypi.local` or
   `me@192.168.1.20`). The project is copied over SSH and the command runs there in a
   terminal window.

## Install a system on another computer

1. **What:** pick a system. Servers are open first: Ubuntu Server, Debian, Proxmox, Rocky,
   Alma and Alpine. Desktops and others are in their own folds. Mix Flasher
   always finds the newest release and checks its checksum after downloading.
2. **Hands-off (Ubuntu Server only, optional):** turn it on and fill in the computer name,
   your user name, a password and optionally your SSH key. The installer then runs on its own.
   The other computer's **whole disk is erased**, so you type ERASE to confirm.
3. **Where:**
   - **USB stick or SD card:** only removable drives are offered, never a drive inside this
     computer. It's checked again just before writing.
   - **Pi helper:** a Raspberry Pi plugged into the other computer acts as its USB drive,
     keyboard and mouse (see **Raspberry Pi helper** below). For a Pi you set up yourself, type
     its address and press **Set up** once.
4. Press **Download and write** (or the Pi button). It downloads, checks, writes, then reads
   the stick back to compare.

If you know the other computer's disk, fill in **Only this disk** (part of its model name,
and/or its size in GB). The install then stops, writing nothing, unless exactly one built-in
disk matches. This works for hands-off Ubuntu Server only; with other systems you pick the
disk yourself on the other computer.

**Booting the other computer:** pick its brand under **Control the other computer** to see
which key opens its boot menu. With the Pi helper, press **Keep pressing it for 20 s**, then
switch the computer on. The arrow keys, Enter, typing and the mouse work from Mix Flasher.

## Raspberry Pi helper

Only use it on computers you own. **Which Pi works:** Pi Zero, Zero W and Zero 2 W (port
marked USB, not PWR), Pi 4 and Pi 5 (USB-C port), and a Compute Module 4 with a microSD slot
(IO board's micro-USB port). A Pi 3, 3B+ or 2 can't act as a USB device.

1. Open **Pi helper**. Pick your Pi; the picture shows which port goes where.
2. Pick the kind:
   - **Controlled from this computer:** it waits and does nothing until you press a button in
     Mix Flasher.
   - **Carries everything:** you load the job beforehand and it runs on its own, but never
     just because it was plugged in.
3. Pick how it reaches this computer: home Wi-Fi, a network cable, or the USB cable. While
   the Pi is in the other computer, this computer can only reach it over Wi-Fi or a network
   cable.
4. Put a microSD card (16 GB or more) in this computer and press **Download and write the
   card**. It gets Raspberry Pi OS Lite and the helper. **See everything that goes on the Pi**
   shows the files first. The Pi lets in only this computer's SSH key, and that user may run
   only the helper as root.
5. Start the Pi, wait a few minutes, press **Look for the helper**.

**Controlled:** on **Install a system**, choose what to install and press **Send to the Pi and
start the install**. It sends the image if the Pi doesn't have it, shows progress, plugs it in
as a USB drive and presses the boot-menu key. Turn on or restart the other computer then. The
Pi can't see the other computer's screen, so watch that for how the install is going.

**Carries everything:** choose **Load it onto a "carries everything" helper**, the way to start
it, and how long it stays usable. A hands-off install still asks you to type ERASE.

- **Button:** a push button between header pin 9 (ground) and pin 11 (GPIO17), the 5th and
  6th pins of the inner row counting from the SD card end. No resistor. Wire it with the Pi
  unplugged.
- **Code** (Pi 4 and 5): Mix Flasher shows a 6-digit code once. Type it on a keyboard plugged
  into the Pi and press Enter. Five wrong tries cancel the job.

Then plug the Pi into the other computer. Wait for two short blinks again and again (armed),
hold the button for 3 seconds (or type the code), and when the light blinks fast, restart the
other computer. The Pi presses the boot-menu key for 2 minutes. If a boot menu appears, choose
the USB drive with that computer's own keyboard. A Pi Zero is best powered by a charger in
its PWR port as well, so it stays on during the restart.

A job works once. It also stops working after its expiry date, or after 10 power-ups (a Pi
with no network can't tell the date while it's off). Light: steady blinking = checking; two
short blinks = armed; very fast = running; on = done; long flashes = refused.

## Plug in a board

Pictures of each board with the right port, the cable and the buttons, plus what to do if it
isn't found (a charge-only cable is the usual reason).

## Live view (Wi-Fi sensing)

This needs ESP32 sensor boards placed around a room. They report how Wi-Fi signals change as
people move and breathe. It's for your own home, and the positions are estimates, not
measurements.

1. Open **Live view** from the top-left button. A privacy notice comes first, every time: tick
   that you'll only use it in your own space with everyone's agreement, then press Continue.
   **Privacy and the law** at the top of the window shows it again. Use **Demo** to try it
   with pretend sensors.
2. Drag the sensors on the **Flat plan** to where they really are, and add your Wi-Fi router.
   That makes positions much better.
3. **Learning this space:** the room starts empty. As people use it, Mix Flasher works out:
   - the room's size, from where people go;
   - a **bed** where someone sleeps (long and still, slow breathing), sized twin to king;
   - a **desk** where someone sits facing a wall, a **table** where people sit together;
   - a **counter** where people stand at different spots along a wall, a **coffee corner**
     where they stop a few minutes at one spot, a **dresser** for short stops near the bed.

   Each guess shows how sure it is and why. Sure guesses are added by themselves (turn off
   **Build the room from it by itself** to stop that). **Build it now** adds less sure ones
   too. Delete a wrong guess on the plan and it won't come back. **Forget what's learned**
   starts again.
4. **That's me:** pick which person is you. Everyone else is labelled with how far away they
   are, like `17 ft away (± 5 ft)`. The ± is how far off it might be. More sensors make it
   smaller.

**Sensor boards:** "Set up a sensor board…" (left of the Live view) puts RuView on an
ESP32-S3, C6 or C5: it backs up the board, installs, and points it at this computer. The same
"Wi-Fi sensing node (RuView)" is on the Projects page.

**Phones, computers and cameras** on your network are shown on the plan with an icon. Cameras
are only ever marked "possible camera": check before trusting it.

**Several rooms and the whole home:** "Add a space" makes another room, each with its own plan
and learning. "Put it next to…" says which room shares a wall with which (they get a doorway),
and "Whole home view" shows them together.

**Woods and yards:** turn on "Outdoors (woods, yard)". There are no walls; "Add a tree here"
and the other outdoor items (bush, rock, rubble) mark what's there, and it learns where people
stop and walk.

**Wall wire scan…:** with the wall wire finder board (Projects page, ESP32 or Uno, with its
build guide), hold it in the air and press 1, then mark spots as you move along the wall. It
shows where a live wire is likely. It's a hint only, never a go-ahead to drill: switch off the
circuit and use a proper detector.

**Show this on a Raspberry Pi screen:** the Live view on a Pi 3 with the 3.5" touch screen.
Set it up with `packaging/pi-hub/README.md`.

**Search for people (rescue)** asks everyone to keep still and listens for breathing. It
can't prove nobody is there and isn't a rescue device: call emergency services.

## If something goes wrong

- **A board or the CH341A isn't found:** try another cable (many only charge), then Setup's
  permission row, then unplug and replug.
- **"Blocked" next to a drive:** that drive is part of this computer or holds your system.
  That's on purpose and can't be overridden.
- **A download fails its check:** it's deleted and nothing is written. Try again later; the
  mirror may have been mid-update.
