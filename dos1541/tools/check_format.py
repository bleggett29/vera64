#!/usr/bin/env python3
"""Sync-aware validator of a formatted 1541 G64 track (public physical layout:
5x FF sync, 10-byte GCR header, gap, 5x FF, 325-byte GCR data block, gap)."""
import struct, re, sys

GCR = [0x0A,0x0B,0x12,0x13,0x0E,0x0F,0x16,0x17,0x09,0x19,0x1A,0x1B,
       0x0D,0x1D,0x1E,0x15]
DEC = {v: i for i, v in enumerate(GCR)}
ZONES = {}
for _t in range(1, 36):
    if _t <= 17: ZONES[_t] = (3, 21, 7)
    elif _t <= 24: ZONES[_t] = (2, 19, 18)
    elif _t <= 30: ZONES[_t] = (1, 18, 12)
    else: ZONES[_t] = (0, 17, 8)


def g5(bits, i):
    v = 0
    for k in range(5):
        v = (v << 1) | (bits[i + k] == '1')
    return DEC.get(v)


def dec(bits, start, nbytes):
    out = []
    i = start
    for _ in range(nbytes):
        hi = g5(bits, i)
        lo = g5(bits, i + 5)
        if hi is None or lo is None:
            return None
        out.append((hi << 4) | lo)
        i += 10
    return out


def bits_of(path, half=0):
    d = open(path, 'rb').read()
    off = struct.unpack_from('<I', d, 12)[0]
    toff = struct.unpack_from('<I', d, 12 + 4 * half)[0]
    ln = struct.unpack_from('<H', d, toff)[0]
    raw = d[toff + 2:toff + 2 + ln]
    return ''.join(format(b, '08b') for b in raw)


def check(path, track=1, verbose=True):
    zone, nsec, gap = ZONES.get(track, (3, 21, 8))
    base = bits_of(path, (track - 1) * 2)
    bits = base * 3           # the track is circular: allow reads to wrap
    # locate the first header: sync run then a valid 10-byte header
    starts = []
    for m in re.finditer('1{40,}', base):
        a, l = m.start(), m.end() - m.start()
        h = dec(bits, a + l, 10)
        if h is None:
            continue
        chk = h[2] ^ h[3] ^ h[4] ^ h[5]
        if h[0] != 0x08 or h[1] != chk or h[3] != track or h[6] != 0x0F or h[7] != 0x0F:
            continue
        starts.append((a + l, h))
    if verbose:
        print(f"track {track}: zone {zone}, expect {nsec} sectors, {len(starts)} valid headers")
    seen = sorted(set(h[2] for _, h in starts))
    good = 0
    for i, (p, h) in enumerate(starts):
        sec = h[2]
        q = p + 80
        g1 = bits[q:q + 72]                       # header gap: always 9 bytes
        # sync is a run of ones (40 normally; the BAM/dir write path emits an
        # extra $FF sync byte, 48 ones)
        o = 0
        while o < 64 and bits[q + 72 + o] == '1':
            o += 1
        d = dec(bits, q + 72 + o, 260)
        dq = bits[q + 72 + o + 2600:q + 72 + o + 2600 + gap * 8]
        ok_g = g1 == '01010101' * 9
        ok_s = o >= 40
        # sectors 0/1 on track 18 hold the BAM and directory (non-zero data)
        special = (track == 18 and sec in (0, 1))
        ok_d = d is not None and d[0] == 0x07 and (special or all(x == 0 for x in d[1:260]))
        # the BAM/dir write path emits one more sync byte and one gap byte less
        ok_q = dq.startswith('01010101' * (gap - 1)) and dq[gap * 8 - 8:gap * 8].count('1') == 0
        if verbose and not (ok_g and ok_s and ok_d and ok_q):
            print(f"  sec {sec:2d} @{p}: gap={'OK' if ok_g else 'BAD'} sync={'OK' if ok_s else 'BAD'} data={'OK' if ok_d else 'BAD'} tailgap={'OK' if ok_q else 'BAD'}")
        if ok_g and ok_s and ok_d and ok_q:
            good += 1
    if verbose:
        print(f"  sectors present: {seen}")
        print(f"  fully good sectors: {good}/{nsec}")
    return good, nsec, seen


if __name__ == '__main__':
    check(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 1)
