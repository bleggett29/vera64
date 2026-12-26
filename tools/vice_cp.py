#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GPL-3.0-or-later.
"""Checkpoint lockstep against VICE x64sc over long runs (whole game boots, disk writes).

Runs VICE and vera64 with the same disk (each on its own copy), boots to READY,
optionally loads a PRG, types text through the keyboard buffer at given
instruction counts, and every K C64 instructions records the C64's and the
drive's last instruction with its clock. Then compares the two, and the disk
images afterwards.

  tools/vice_cp.py --roms ROMDIR --disk radlands.d64 --n 16000000 --every 20000 \\
      --keys 0:'LOAD"*",8,1\\r' --keys 1000000:'RUN\\r' [--prg prog.prg] [--out DIR]

Needs x64sc and an X display (DISPLAY, e.g. Xvfb).
"""
import argparse, os, re, shutil, subprocess, sys

ap = argparse.ArgumentParser()
ap.add_argument('--roms', required=True)
ap.add_argument('--disk', required=True)
ap.add_argument('--n', type=int, required=True)
ap.add_argument('--every', type=int, default=20000)
ap.add_argument('--keys', action='append', default=[], help='N:TEXT, \\r for RETURN')
ap.add_argument('--prg', help='BASIC PRG loaded at $0801 after boot (pointers set)')
ap.add_argument('--out', default='/tmp/v64cp')
ap.add_argument('--vera', default='./target/release/vera64')
ap.add_argument('--model', help='machine model for both (VICE -model names: c64, c64c, ntsc, newntsc, oldntsc)')
ap.add_argument('--cart', help='.crt cartridge attached in both')
ap.add_argument('--tape', help='.tap in the datasette of both, PLAY pressed at power-on')
ap.add_argument('--play-late', action='store_true', help='press PLAY at READY instead of at power-on')
ap.add_argument('--tape-at', action='append', default=[], help='N:play|stop|forward|rewind, a datasette key after N instructions')
ap.add_argument('--poke-at', action='append', default=[], help='N:ADDR=HEX[,ADDR=HEX] written through I/O after N instructions in both (e.g. CIA 1 port B bit 4 low: dc03=10,dc01=00 stands in for SPACE)')
ap.add_argument('--wobble', help='tape wobble amplitude in both (VICE -dstapewobbleamp; default 1000)')
ap.add_argument('--no-drive', action='store_true', help='no drive in either (VICE -drive8type 0)')
ap.add_argument('--sound', action='store_true', help='SID on in both, real-time VICE, compare WAVs too')
a = ap.parse_args()
os.makedirs(a.out, exist_ok=True)
O = a.out
ext = os.path.splitext(a.disk)[1].lower() or '.d64'
vdisk, edisk = f'{O}/vice{ext}', f'{O}/vera_in{ext}'
shutil.copy(a.disk, vdisk); shutil.copy(a.disk, edisk)
if a.tape:
    # VICE records onto its own copy
    shutil.copy(a.tape, f'{O}/vice.tap')

def keybytes(t):
    t = t.encode().decode('unicode_escape').upper()
    b = bytes(13 if c == '\n' else ord(c) for c in t)
    if len(b) > 14:
        sys.exit('keyboard text too long (14 max): ' + t)
    return b
keys = {}
for k in a.keys:
    n, t = k.split(':', 1)
    keys[int(n)] = keybytes(t)

pre = []
vera_pre = []
pokes0 = []
if a.prg:
    d = open(a.prg, 'rb').read()
    end = 0x0801 + len(d) - 2
    lo, hi = end & 0xff, end >> 8
    pre += [f'l "{os.path.abspath(a.prg)}" 0', f'> 002d {lo:02x} {hi:02x} {lo:02x} {hi:02x} {lo:02x} {hi:02x}']
    vera_pre += ['--load', a.prg]
    pokes0.append(f'002d={lo:02x}{hi:02x}{lo:02x}{hi:02x}{lo:02x}{hi:02x}')

L = ['bank ram', f'bsave "{O}/ram.bin" 0 0000 ffff', 'bank cpu'] + (['tapectrl 1'] if a.tape and not a.play_late else []) + ['z f0000'] + (['tapectrl 1'] if a.tape and a.play_late else []) + pre
vera_at = []
done = 0
tkeys = {}
for k in a.tape_at:
    n, t = k.split(':', 1)
    tkeys.setdefault(int(n), []).append(t)
    vera_at += ['--tape-at', k]
TK = {'stop': 0, 'play': 1, 'forward': 2, 'rewind': 3, 'record': 4}
pk = {}
for k in a.poke_at:
    n, spec = k.split(':', 1)
    pk.setdefault(int(n), []).append(spec)
    vera_at += ['--at', f'{n}:' + ','.join('io:' + x for x in spec.split(','))]
while done < a.n:
    for spec in pk.get(done, []):
        for item in spec.split(','):
            ad, h = item.split('=')
            L.append(f'> {ad} ' + ' '.join(h[i:i + 2] for i in range(0, len(h), 2)))
    for t in tkeys.get(done, []):
        L.append(f'tapectrl {TK[t]}')
    if done in keys:
        b = keys[done]
        L += ['> 0277 ' + ' '.join(f'{x:02x}' for x in b), f'> 00c6 {len(b):02x}']
        if done == 0:
            pokes0.append(f'0277={b.hex()},00c6={len(b):02x}')
        else:
            vera_at += ['--at', f'{done}:0277={b.hex()},00c6={len(b):02x}']
    L += [f'z {a.every:x}', 'chis 1'] + ([] if a.no_drive else ['device 8:', 'chis 1', 'device c:'])
    done += a.every
L += (['detach 1'] if a.tape else []) + ['quit']
open(f'{O}/cmds.txt', 'w').write('\n'.join(L) + '\n')
R = a.roms
if os.path.exists(f'{O}/mon.log'):
    os.remove(f'{O}/mon.log')
subprocess.run(['x64sc', '-default', '+easyflashcrtwrite'] + (['-model', a.model] if a.model else []) + ['-kernal', f'{R}/kernal-901227-03.bin', '-basic', f'{R}/basic-901226-01.bin',
                '-chargen', f'{R}/chargen-901225-01.bin', '-dos1541', f'{R}/dos1541-325302-01_901229-05.bin',
                ] + (['-dos1581', f'{R}/dos1581-318045-02.bin'] if ext == '.d81' else []) + (['-drive8type', '0'] if a.no_drive else ['-drive8type', '1581' if ext == '.d81' else '1541', '-drive8truedrive', '+virtualdev8', '-8', vdisk]) + (['-cartcrt', a.cart] if a.cart else []) + (['-1', f'{O}/vice.tap'] if a.tape else []) + (['-dstapewobbleamp', a.wobble] if a.wobble else []) + ['-initbreak', 'reset',
                '-moncommands', f'{O}/cmds.txt', '-monlog', '-monlogname', f'{O}/mon.log', '-monchislines', '200000']
               + (['-sounddev', 'wav', '-soundarg', f'{O}/vice.wav'] if a.sound else ['+sound', '-warp']),
               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
cmd = [a.vera, 'trace', '--roms', R] + (['--model', a.model] if a.model else []) + ([] if a.no_drive else ['--d64', edisk]) + (['--cart', a.cart] if a.cart else []) + (['--tape', a.tape, '--tape-play-late' if a.play_late else '--tape-play', '--save-tape', f'{O}/vera.tap'] if a.tape else []) + (['--tape-wobble', a.wobble] if a.wobble else []) + ['--ram', f'{O}/ram.bin', '--skip', '983041'] + vera_pre
if pokes0:
    cmd += ['--poke', ','.join(pokes0)]
cmd += ['--wav', f'{O}/vera.wav'] if a.sound else ['--no-sound']
cmd += vera_at + ['--n', str(a.n), '--checkpoint', str(a.every), '--out', f'{O}/vera_cp.txt',
                  '--png', f'{O}/vera_end.png'] + ([] if a.no_drive else ['--save-image', f'{O}/vera_out{ext}'])
subprocess.run(cmd, check=True)

rx = re.compile(r'^\.([C8]):([0-9a-f]{4})\s.*?A:([0-9a-f]{2}) X:([0-9a-f]{2}) Y:([0-9a-f]{2}) SP:([0-9a-f]{2}) (\S{8})\s+(\d+)', re.I)
def P(l):
    m = rx.match(l); return (m[2].lower(), m[3].lower(), m[4].lower(), m[5].lower(), m[6].lower(), m[7][:2] + m[7][4:], int(m[8]))
Ls = open(f'{O}/mon.log').readlines()
idx = [i + 1 for i, l in enumerate(Ls) if l.startswith('Stepping through')][1:]
vice = []
for k, s in enumerate(idx):
    e = idx[k + 1] if k + 1 < len(idx) else len(Ls)
    seg = Ls[s + 1:e]
    vice.append((next((P(l) for l in seg if l.startswith('.C:')), None), next((P(l) for l in seg if l.startswith('.8:')), None)))
vera = []
for l in open(f'{O}/vera_cp.txt'):
    x, y = l.split('|'); x = x.split(); y = y.split()
    vera.append(((x[1], x[2], x[3], x[4], x[5], x[6][:2] + x[6][4:], int(x[7])),
                 (y[0], y[1], y[2], y[3], y[4], y[5][:2] + y[5][4:], int(y[6])) if len(y) > 1 and not a.no_drive else None))
bad = 0
for side, name in ((0, 'C64'), (1, 'drive')):
    j = next((i for i, (v, w) in enumerate(zip(vice, vera)) if v[side] != w[side]), None)
    if j is not None:
        print(f'first {name} mismatch: checkpoint {j}')
for i, (v, w) in enumerate(zip(vice, vera)):
    if v != w:
        bad += 1
        if bad == 1:
            print(f'first mismatch at checkpoint {i} (instruction {(i + 1) * a.every})\n vice {v}\n vera {w}')
print(f'checkpoints: {len(vice) - bad} of {len(vice)} match (C64 and drive registers and clocks)')
same = a.no_drive or open(vdisk, 'rb').read() == open(f'{O}/vera_out{ext}', 'rb').read()
changed = open(vdisk, 'rb').read() != open(a.disk, 'rb').read()
if not a.no_drive:
  print(f'disk image after the run: {"identical to VICE" if same else "DIFFERS from VICE"}'
        f' ({"written to" if changed else "unchanged"})')
# Both drives are caught up in whole instructions, but not at the same moments: now and then one is
# reported a step further, by an instruction and an interrupt entry. That is not a divergence if the C64 agrees,
# the clocks are close and the next checkpoint matches again.
pairs = list(zip(vice, vera))
apart = sum(1 for i, (v, w) in enumerate(pairs) if v != w and v[0] == w[0] and v[1] and w[1]
            and abs(v[1][-1] - w[1][-1]) <= 20 and i + 1 < len(pairs) and pairs[i + 1][0] == pairs[i + 1][1])
if apart:
    print(f'of the others, {apart} of {bad}: the C64 matches, the drive was caught an instruction apart')
ok = bad == apart and same
if a.tape:
    vt, et = open(f'{O}/vice.tap', 'rb').read(), open(f'{O}/vera.tap', 'rb').read()
    if vt != open(a.tape, 'rb').read() or et != open(a.tape, 'rb').read():
        tsame = vt[20:] == et[20:]
        n = next((i for i in range(min(len(vt), len(et)) - 20) if vt[20 + i] != et[20 + i]), None)
        print(f'tape after the run: {"identical to VICE" if tsame else "DIFFERS from VICE"} ({len(vt) - 20} / {len(et) - 20} bytes'
              + (f', first difference at byte {n}' if n is not None and not tsame else '') + ')')
        ok = ok and tsame
if a.sound:
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(__file__), 'cmpwav.py'), f'{O}/vice.wav', f'{O}/vera.wav'])
    ok = ok and r.returncode == 0
sys.exit(0 if ok else 1)
