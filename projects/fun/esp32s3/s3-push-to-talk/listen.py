#!/usr/bin/env python3
"""Saves what the ESP32-S3 hears as .wav files and, if you have one, writes down the words.

Works with "Push to talk" and "Voice recorder". Needs only Python (nothing to pip install).
Everything stays on this computer.

    python3 listen.py                  find the board and listen
    python3 listen.py /dev/ttyACM0     use this port
    python3 listen.py --no-words       only save the sound

For the words, install one of these (once):
  whisper.cpp (small and fast; model "base.en" is about 148 MB):
    sudo pacman -S --needed base-devel cmake git
    git clone --depth 1 --branch v1.9.6 https://github.com/ggml-org/whisper.cpp ~/whisper.cpp
    cmake -B ~/whisper.cpp/build -S ~/whisper.cpp
    cmake --build ~/whisper.cpp/build -j --config Release
    sh ~/whisper.cpp/models/download-ggml-model.sh base.en
  or OpenAI Whisper (a few GB with its libraries; model "base" is about 139 MB):
    sudo pacman -S --needed python-pipx ffmpeg
    pipx install openai-whisper

The model is downloaded once; after that no internet is needed.
"""
import glob
import os
import select
import shutil
import subprocess
import sys
import termios
import time
import tty
import wave

RATE = 16000


def open_port(path):
    fd = os.open(path, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    tty.setraw(fd)
    mode = termios.tcgetattr(fd)
    mode[2] = (mode[2] | termios.CLOCAL | termios.CREAD) & ~termios.HUPCL
    mode[4] = mode[5] = termios.B921600
    termios.tcsetattr(fd, termios.TCSANOW, mode)
    return fd


def transcribe(path):
    home = os.path.expanduser("~/whisper.cpp")
    cli = shutil.which("whisper-cli") or os.path.join(home, "build/bin/whisper-cli")
    model = os.environ.get("WHISPER_MODEL", os.path.join(home, "models/ggml-base.en.bin"))
    if os.path.isfile(cli) and os.path.isfile(model):
        subprocess.run([cli, "-m", model, "-nt", "-np", "-f", path], check=False)
        return
    other = shutil.which("whisper") or os.path.expanduser("~/.local/bin/whisper")
    if os.path.isfile(other):
        subprocess.run([other, path, "--model", "base", "--fp16", "False", "--output_format", "txt",
                        "--output_dir", os.path.dirname(path)], check=False)
        return
    print("(No speech-to-text installed: see the top of listen.py.)")


def save(folder, sound, words):
    if len(sound) < RATE // 2:  # under a quarter of a second
        return
    os.makedirs(folder, mode=0o700, exist_ok=True)
    path = os.path.join(folder, time.strftime("%Y%m%d-%H%M%S") + ".wav")
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(bytes(sound))
    print(f"\nSaved {len(sound) / 2 / RATE:.1f} s to {path}")
    if words:
        transcribe(path)


def main():
    args = sys.argv[1:]
    words = "--no-words" not in args
    args = [a for a in args if a != "--no-words"]
    ports = args or sorted(glob.glob("/dev/ttyACM*") + glob.glob("/dev/ttyUSB*"))
    if not ports:
        sys.exit("No board found. Plug it in, or give the port: python3 listen.py /dev/ttyACM0")
    try:
        fd = open_port(ports[0])
    except PermissionError:
        sys.exit(f"Not allowed to open {ports[0]}: add yourself to the group that owns it (uucp on Arch).")
    folder = os.path.expanduser("~/esp32-recordings")
    print(f"Listening on {ports[0]}. Recordings go to {folder}. Ctrl+C stops.")
    data = bytearray()
    sound = bytearray()
    hello = 0.0
    while True:
        if time.time() - hello > 2 and not sound:
            os.write(fd, b"hello\n")
            hello = time.time()
        if not select.select([fd], [], [], 0.5)[0]:
            continue
        chunk = os.read(fd, 8192)
        if not chunk:
            sys.exit("The board was unplugged.")
        data += chunk
        while True:
            start = data.find(b"MFAU")
            if start < 0:
                keep = 3  # a marker may be only half here
                text, data = data[:-keep], data[-keep:]
                sys.stdout.write(text.decode("ascii", "ignore"))
                sys.stdout.flush()
                break
            sys.stdout.write(data[:start].decode("ascii", "ignore"))
            del data[:start]
            if len(data) < 6:
                break
            size = int.from_bytes(data[4:6], "little")
            if len(data) < 6 + size:
                break
            if size:
                sound += data[6:6 + size]
                if len(sound) > RATE * 2 * 600:  # ten minutes: save and start again
                    save(folder, sound, words)
                    sound = bytearray()
            else:
                save(folder, sound, words)
                sound = bytearray()
            del data[:6 + size]


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        print()
