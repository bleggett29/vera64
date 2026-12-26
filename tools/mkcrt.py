#!/usr/bin/env python3
# Build a .crt cartridge image from raw ROM chips.
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
#   mkcrt.py OUT.crt --type N --exrom 0|1 --game 0|1 --name NAME  BANK:LOAD:FILE[:OFFSET:SIZE] ...
import argparse, struct
ap = argparse.ArgumentParser()
ap.add_argument("out"); ap.add_argument("chips", nargs="+")
ap.add_argument("--type", type=int, default=0); ap.add_argument("--exrom", type=int, default=0)
ap.add_argument("--game", type=int, default=1); ap.add_argument("--name", default="VERA64 TEST")
ap.add_argument("--chiptype", type=int, default=0)
a = ap.parse_args()
out = bytearray(b"C64 CARTRIDGE   " + struct.pack(">IHHBB", 0x40, 0x0100, a.type, a.exrom, a.game) + bytes(6))
out += a.name.encode()[:32].ljust(32, b"\0")
for c in a.chips:
    f = c.split(":")
    bank, load, path = int(f[0]), int(f[1], 16), f[2]
    data = open(path, "rb").read()
    if len(f) > 3:
        off, size = int(f[3], 16), int(f[4], 16)
        data = data[off:off + size]
    out += b"CHIP" + struct.pack(">IHHHH", 0x10 + len(data), a.chiptype, bank, load, len(data)) + data
open(a.out, "wb").write(out)
print(a.out, len(out))
