#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
"""Compare a VICE screenshot with a vera64 one by colour class (palettes differ)."""
import sys
from PIL import Image
from collections import Counter, defaultdict
a = Image.open(sys.argv[1]).convert('RGB'); b = Image.open(sys.argv[2]).convert('RGB')
assert a.size == b.size, (a.size, b.size)
w, h = a.size; pa = a.load(); pb = b.load()
votes = defaultdict(Counter)
for y in range(h):
    for x in range(w):
        votes[pa[x, y]][pb[x, y]] += 1
mp = {k: v.most_common(1)[0][0] for k, v in votes.items()}
bad = [(x, y) for y in range(h) for x in range(w) if mp[pa[x, y]] != pb[x, y]]
print(f"{len(bad)} of {w*h} pixels differ")
if bad:
    xs = [p[0] for p in bad]; ys = [p[1] for p in bad]
    print(f"bbox x {min(xs)}-{max(xs)} y {min(ys)}-{max(ys)}; first {bad[:8]}")
    if len(sys.argv) > 3:
        d = Image.new('RGB', (w, h))
        for p in bad: d.putpixel(p, (255, 0, 0))
        Image.blend(b, d, 0.5).save(sys.argv[3])
