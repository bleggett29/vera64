#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
"""Compare a vera64 trace with a VICE `chis` trace, instruction by instruction.
Usage: cmptrace.py VICE.txt VERA.txt [max_report]
Matches on PC/A/X/Y/SP/flags (B ignored) and cycle count relative to the first
common instruction."""
import sys, re
def vice(path):
    rx = re.compile(r'^\.[C8]:([0-9a-f]{4})\s.*?A:([0-9a-f]{2}) X:([0-9a-f]{2}) Y:([0-9a-f]{2}) SP:([0-9a-f]{2}) (\S{8})\s+(\d+)')
    for l in open(path):
        m = rx.match(l)
        if m: yield (int(m[1],16),int(m[2],16),int(m[3],16),int(m[4],16),int(m[5],16),m[6],int(m[7]))
def vera(path):
    for l in open(path):
        p = l.split()
        yield (int(p[0],16),int(p[1],16),int(p[2],16),int(p[3],16),int(p[4],16),p[5],int(p[6]))
def fl(s): return s[:2]+s[4:]   # drop '-' and B
a = list(vice(sys.argv[1])); b = vera(sys.argv[2])
first = a[0][0]
# align: skip vera entries until the first VICE pc
b = list(b)
# (a VICE drive trace that lost its start still has absolute clocks: use those)
j = next((i for i,e in enumerate(b) if e[0]==first and e[6]==a[0][6]), None) if a[0][6] > 1000 else None
if j is None:
    j = next(i for i,e in enumerate(b) if e[0]==first)
off = a[0][6]-b[j][6]
print(f"aligned at vera #{j}, clock offset {off}")
maxr = int(sys.argv[3]) if len(sys.argv)>3 else 5
bad=0
for i,(x,y) in enumerate(zip(a,b[j:])):
    if x[:5]!=y[:5] or fl(x[5])!=fl(y[5]) or x[6]!=y[6]+off:
        print(f"#{i} MISMATCH\n vice pc={x[0]:04x} a={x[1]:02x} x={x[2]:02x} y={x[3]:02x} sp={x[4]:02x} {x[5]} clk={x[6]}\n vera pc={y[0]:04x} a={y[1]:02x} x={y[2]:02x} y={y[3]:02x} sp={y[4]:02x} {y[5]} clk={y[6]+off} (raw {y[6]})")
        if i>0:
            p=a[i-1]; q=b[j+i-1]
            print(f" prev vice pc={p[0]:04x} clk={p[6]} | vera pc={q[0]:04x} clk={q[6]+off}")
        bad+=1
        if bad>=maxr: break
else:
    print(f"all {min(len(a),len(b)-j)} instructions match")
