#!/usr/bin/env python3
"""Writes what the ESP32-S3 captured from YOUR OWN network to a .pcap file for Wireshark.

    python3 capture.py                 find the board
    python3 capture.py /dev/ttyACM0    use this port

It asks for your network's name and password, sends them to the board over the USB cable only,
and saves nothing but the capture. Needs only Python. Open the file with:  wireshark <file>
"""
import getpass
import glob
import os
import select
import struct
import sys
import termios
import time
import tty


def open_port(path):
    fd = os.open(path, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    tty.setraw(fd)
    mode = termios.tcgetattr(fd)
    mode[2] = (mode[2] | termios.CLOCAL | termios.CREAD) & ~termios.HUPCL
    mode[4] = mode[5] = termios.B921600
    termios.tcsetattr(fd, termios.TCSANOW, mode)
    return fd


def main():
    ports = sys.argv[1:] or sorted(glob.glob("/dev/ttyACM*") + glob.glob("/dev/ttyUSB*"))
    if not ports:
        sys.exit("No board found. Plug it in, or give the port: python3 capture.py /dev/ttyACM0")
    fd = open_port(ports[0])
    print("Use this only on a network that is yours.")
    name = input("Your network's name: ").strip()
    password = getpass.getpass("Its password: ")
    os.write(fd, f"stop\nname {name}\npassword {password}\n".encode())
    path = os.path.expanduser(time.strftime("~/capture-%Y%m%d-%H%M%S.pcap"))
    out = os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb")
    # pcap header: link type 105 is plain 802.11.
    out.write(struct.pack("<IHHiIII", 0xA1B2C3D4, 2, 4, 0, 0, 65535, 105))
    started = time.time()
    first = None
    data = bytearray()
    count = 0
    print(f"Writing {path}. Ctrl+C stops.")
    try:
        while True:
            if not select.select([fd], [], [], 0.5)[0]:
                continue
            chunk = os.read(fd, 8192)
            if not chunk:
                break
            data += chunk
            while True:
                i = data.find(b"MFPK")
                if i < 0:
                    text, data = data[:-3], data[-3:]
                    if not count:
                        sys.stdout.write(text.decode("ascii", "ignore"))
                        sys.stdout.flush()
                    break
                del data[:i]
                if len(data) < 12:
                    break
                us, length, kept = struct.unpack_from("<IHH", data, 4)
                if kept > 400 or kept > length:
                    del data[:4]
                    continue
                if len(data) < 12 + kept:
                    break
                first = us if first is None else first
                when = started + ((us - first) & 0xFFFFFFFF) / 1e6
                out.write(struct.pack("<IIII", int(when), int(when % 1 * 1e6), kept, length))
                out.write(data[12:12 + kept])
                del data[:12 + kept]
                count += 1
                if count % 100 == 0:
                    out.flush()
                    print(f"\r{count} packets", end="", flush=True)
    except KeyboardInterrupt:
        pass
    finally:
        os.write(fd, b"stop\n")
        out.close()
        print(f"\nSaved {count} packets to {path}")


if __name__ == "__main__":
    main()
