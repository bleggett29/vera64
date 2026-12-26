#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
"""Compare two 16-bit mono WAVs sample by sample: cmpwav.py VICE.wav VERA.wav
Finds the alignment (VICE may start or stop at a different sample), then
reports how many samples match exactly."""
import sys, struct
def load(p):
    d = open(p, 'rb').read()
    i = d.index(b'data') + 8
    n = (len(d) - i) // 2
    return struct.unpack(f'<{n}h', d[i:i + 2 * n])
a = load(sys.argv[1]); b = load(sys.argv[2])
# align on the first 4096 non-silent VICE samples
start = next((i for i, v in enumerate(a) if v != 0), 0)
probe = a[start:start + 4096]
off = None
for o in range(-start, len(b) - start - len(probe) + 1):
    if b[start + o:start + o + len(probe)] == probe:
        off = o; break
if off is None:
    print(f'no alignment found (VICE {len(a)} samples, vera {len(b)})'); sys.exit(1)
n = min(len(a), len(b) - off) if off >= 0 else min(len(a) + off, len(b))
lo = max(0, -off)
same = sum(1 for i in range(lo, n) if a[i] == b[i + off])
first_bad = next((i for i in range(lo, n) if a[i] != b[i + off]), None)
print(f'offset {off} samples; compared {n - lo}: {same} identical' + (f', first difference at VICE sample {first_bad}' if first_bad is not None else ' (all)'))
sys.exit(0 if first_bad is None else 1)
