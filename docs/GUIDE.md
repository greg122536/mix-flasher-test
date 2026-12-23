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
     keyboard and mouse. Type the Pi's address and press **Set up** once. A terminal window
     sets up the Pi, then it restarts. Pi Zero 2 W: use the port marked USB, not PWR. Pi 4 or
     5: use the USB-C port.
4. Press **Write**. It downloads, checks, writes, then reads the stick back to compare.

**Booting the other computer:** pick its brand under **Control the other computer** to see
which key opens its boot menu. With the Pi helper, press **Keep pressing it for 20 s**, then
switch the computer on. The arrow keys, Enter, typing and the mouse work from Mix Flasher.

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

**Search for people (rescue)** asks everyone to keep still and listens for breathing. It
can't prove nobody is there and isn't a rescue device: call emergency services.

## If something goes wrong

- **A board or the CH341A isn't found:** try another cable (many only charge), then Setup's
  permission row, then unplug and replug.
- **"Blocked" next to a drive:** that drive is part of this computer or holds your system.
  That's on purpose and can't be overridden.
- **A download fails its check:** it's deleted and nothing is written. Try again later; the
  mirror may have been mid-update.
