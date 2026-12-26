#!/usr/bin/env python3
# prg2tap.py: write a PRG as a .tap in the C64 KERNAL's own tape format
# (header block and data block, each recorded twice), for testing tape
# loading in VERA64 and VICE.
#
#   python3 tools/prg2tap.py in.prg out.tap [NAME] [--version 0|1]
#
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
import sys

S, M, L = 0x30, 0x42, 0x56           # short / medium / long pulse (TAP units: 8 cycles)


def byte_pulses(b):
    out = [L, M]                      # new-data marker
    ones = 0
    for i in range(8):
        bit = (b >> i) & 1
        ones += bit
        out += [M, S] if bit else [S, M]
    check = 1 ^ (ones & 1)            # makes the count of ones odd
    out += [M, S] if check else [S, M]
    return out


def block(payload, leader):
    out = []
    for copy in (0x80, 0x00):
        out += [S] * (leader if copy else 0x4F)
        for c in range(9, 0, -1):     # countdown $89..$81, then $09..$01
            out += byte_pulses(copy | c)
        x = 0
        for b in payload:
            out += byte_pulses(b)
            x ^= b
        out += byte_pulses(x)
        out += [L, S]                 # end-of-data marker
    out += [S] * 0x4E                 # trailer
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    version = 1
    if "--version" in sys.argv:
        version = int(sys.argv[sys.argv.index("--version") + 1])
        args = [a for a in args if a != str(version)]
    prg = open(args[0], "rb").read()
    name = (args[2] if len(args) > 2 else "TEST").upper().encode()[:16]
    start = prg[0] | prg[1] << 8
    body = prg[2:]
    end = start + len(body)
    hdr = bytes([1, start & 255, start >> 8, end & 255, end >> 8]) + name.ljust(16, b" ")
    hdr = hdr.ljust(192, b" ")
    pulses = block(hdr, 0x6A00) + block(body, 0x1500)
    data = bytearray()
    # a little silence first, as on a real tape
    if version:
        data += bytes([0, 0x20, 0x4E, 0x00])   # 20000 cycles
    data += bytes(pulses)
    if version:
        data += bytes([0, 0x00, 0x71, 0x02])   # 160000 cycles of silence at the end
    out = b"C64-TAPE-RAW" + bytes([version, 0, 0, 0]) + len(data).to_bytes(4, "little") + bytes(data)
    open(args[1], "wb").write(out)
    print(f"{args[1]}: {name.decode()} ${start:04X}-${end:04X}, {len(pulses)} pulses, {len(out)} bytes")


main()
