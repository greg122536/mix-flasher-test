# The Live view on a Raspberry Pi with a 3.5" screen

`mix-flasher-hub` shows the Live view on a Raspberry Pi 3 with the common 3.5" 480x320 SPI touch
screen ("3.5inch RPi LCD (A)": ILI9486 display, XPT2046 touch). It needs no desktop. Raspberry Pi
OS Lite is enough.

## Before you start

The Live view senses people through walls using Wi-Fi: where they are, how they move and their
breathing. That is personal information.

- Only use it in your own home or spaces you are responsible for, with the knowledge and
  agreement of the people who live or stay there.
- Never use it to watch, follow, spy on or check up on anyone. Doing that is a serious invasion
  of their privacy and, in many places, a crime.
- What it shows are estimates, not proof. It is not a rescue or medical device.
- What it learns stays on the Pi, in a folder only the hub's user can open. It is never uploaded.

## 1. Turn on the screen

Power off, fit the screen on the Pi's pins, start the Pi, and add these lines at the end of
`/boot/firmware/config.txt` (`sudo nano /boot/firmware/config.txt`):

```
dtparam=spi=on
dtoverlay=piscreen,drm,speed=24000000,rotate=90
```

`piscreen` is the Raspberry Pi firmware's own overlay for an ILI9486 screen with this kind of
touch panel. If the picture is upside down, use `rotate=270`. If the screen stays white, your
screen is wired differently: use the overlay its maker gives, and check that it appears as
`/dev/fb0` or `/dev/fb1`.

To stop the text console blanking the screen or drawing a cursor on it, add this to the end of
the **single line** in `/boot/firmware/cmdline.txt`:

```
consoleblank=0 vt.global_cursor_default=0
```

Then `sudo reboot`.

## 2. Build and install

On the Pi, in a copy of the Mix Flasher source folder. It needs a recent Rust, which
<https://rustup.rs> installs (the one in the system's packages may be too old). Only the hub is
built, so no desktop libraries are needed; a Pi 3 takes a while.

```sh
sudo apt install build-essential
cargo build --release --locked -p mix-flasher-hub
sudo install -m 755 target/release/mix-flasher-hub /usr/local/bin/
sudo useradd --system --no-create-home --home-dir /var/lib/mix-flasher-hub --shell /usr/sbin/nologin mixhub
sudo usermod -aG video,input,dialout mixhub
sudo install -m 644 packaging/pi-hub/mix-flasher-hub.conf /etc/mix-flasher-hub.conf
sudo install -m 644 packaging/pi-hub/mix-flasher-hub.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now mix-flasher-hub
```

If something is wrong, `journalctl -u mix-flasher-hub` says what.

## 3. Point the sensors at the Pi

Set each sensor's target address to the Pi's home-network address (`hostname -I` shows it), port
5005. A sensor sends to one address, so it then shows on the Pi instead of your computer. It
helps to give the Pi a fixed address in your router. A sensor plugged into the Pi with a USB
cable is read too, if its firmware sends packets over the cable.

## Using the screen

- At each start, read the privacy screen and tap **I agree**. Nothing is sensed before that.
- Tap the top: flat plan, 3D, walk-through.
- Tap the left or right edge: turn.
- 3D: drag to look around. Walk: drag up or down to move, sideways to look.
- Hold a finger still: help.
- The line from each sensor shows which way it points.

If touches land in the wrong place, run `sudo mix-flasher-hub --touch-test`, touch the corners,
and set `swap_xy`, `invert_x`, `invert_y` or the edge values in `/etc/mix-flasher-hub.conf`. Then
`sudo systemctl restart mix-flasher-hub`.

## Your room plan

The hub learns the room by itself. To use the plan you made on your computer instead, copy it
over (the computer's copy is `~/.local/share/mix-flasher/room.txt`):

```sh
sudo systemctl stop mix-flasher-hub
sudo install -o mixhub -g mixhub -m 600 room.txt /var/lib/mix-flasher-hub/mix-flasher/room.txt
sudo systemctl start mix-flasher-hub
```

To forget what it has learned: stop it, then
`sudo rm /var/lib/mix-flasher-hub/mix-flasher/learned.txt`.

## Removing it

```sh
sudo systemctl disable --now mix-flasher-hub
sudo rm /etc/systemd/system/mix-flasher-hub.service /usr/local/bin/mix-flasher-hub /etc/mix-flasher-hub.conf
sudo userdel mixhub
sudo rm -r /var/lib/mix-flasher-hub
```
