#!/usr/bin/env python3
"""Inspect a .g64 track bitstream: sync runs, GCR nibble decode, headers.

Usage: g64inspect.py FILE.g64 TRACK [--bits] [--dump N]
Bit-oriented: the 1541 writes 10-bit GCR symbols, so byte dumps are not aligned.
"""
import struct, sys

GCRTAB = [0x0A,0x0B,0x12,0x13,0x0E,0x0F,0x16,0x17,
          0x09,0x19,0x1A,0x1B,0x0D,0x1D,0x1E,0x15]
DEC = {v: i for i, v in enumerate(GCRTAB)}

def load_track(path, track):
    d = open(path, 'rb').read()
    assert d[:8] == b'GCR-1541', d[:8]
    num = d[9]
    maxlen = struct.unpack_from('<H', d, 10)[0]
    off = struct.unpack_from('<I', d, 12 + 4*(2*(track-1)))[0]
    ln = struct.unpack_from('<H', d, off)[0]
    return d[off+2:off+2+ln], num, maxlen

def bitstr(raw):
    return ''.join(format(b, '08b') for b in raw)

def runs(bits):
    """yield (start, length, value) circular over the track (one pass + wrap)."""
    n = len(bits)
    b = bits + bits[:64]
    i = 0
    while i < n:
        v = b[i]
        j = i
        while j < len(b) and b[j] == v:
            j += 1
        yield i, j - i, v
        i = j

def decode_nibbles(bits, start, count):
    """Decode count nibbles starting at bit offset start (circular)."""
    n = len(bits)
    out = []
    for k in range(count):
        v = 0
        for i in range(5):
            v = (v << 1) | int(bits[(start + 5*k + i) % n])
        out.append(DEC.get(v, -1))
    return out

def nibbles_to_bytes(nibs):
    if -1 in nibs or len(nibs) % 2:
        return None
    return bytes((nibs[i] << 4) | nibs[i+1] for i in range(0, len(nibs), 2))

def find_headers(bits):
    """Scan every bit offset for a 1541 header: 08 chk sec trk id2 id1 0f 0f."""
    n = len(bits)
    hs = []
    for s in range(n):
        nib = decode_nibbles(bits, s, 16)
        if nib[0] != 0 or nib[1] != 8:
            continue
        h = nibbles_to_bytes(nib)
        if h is None:
            continue
        if h[6] != 0x0f or h[7] != 0x0f:
            continue
        chk = 0
        for x in h[2:6]:
            chk ^= x
        if chk != h[1]:
            continue
        hs.append((s, h))
    return hs

def main():
    path = sys.argv[1]
    track = int(sys.argv[2])
    raw, num, maxlen = load_track(path, track)
    bits = bitstr(raw)
    n = len(bits)
    print(f"{path} track {track}: {len(raw)} bytes, FF {raw.count(0xff)}, 55 {raw.count(0x55)}")
    # 1-runs (sync + data)
    mx = 0
    cur = 0
    for c in bits + bits[:96]:
        cur = cur + 1 if c == '1' else 0
        mx = max(mx, cur)
    print(f"longest 1-run: {mx} bits ({mx/8:.1f} bytes)")
    big = [(s, l) for s, l, v in runs(bits) if v == '1' and l >= 16]
    print(f"1-runs >=16 bits: {len(big)}: {sorted(set(l for _, l in big))[:12]} ...")
    # show the first few sync runs and what follows
    for s, l in big[:4]:
        after = (s + l) % n
        nibs = decode_nibbles(bits, after, 16)
        h = nibbles_to_bytes(nibs)
        print(f"  sync@{s} len {l}: nibs {nibs[:12]} -> {h.hex() if h else None}")
    hs = find_headers(bits)
    print(f"valid headers: {len(hs)} distinct sectors: {sorted(set(h[2] for _, h in hs))}")
    for s, h in hs[:6]:
        print(f"  @{s} {h.hex()} sec {h[2]} trk {h[3]} id {h[4]:02x}{h[5]:02x}")
    if '--dump' in sys.argv:
        k = int(sys.argv[sys.argv.index('--dump')+1])
        print(bits[:k])

if __name__ == '__main__':
    main()
