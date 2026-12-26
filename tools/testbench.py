#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
# Licensed under the GNU General Public License v3 or later.
"""Run VICE's testprogs (the C64 part of testbench/x64sc-testlist.txt) in
VERA64 and compare each result with x64sc's own, from the testbench's
results file.

  tools/testbench.py --testprogs DIR --roms ROMDIR [--results FILE]
      [--filter SUBSTRING] [-j N] [--out DIR] [--cmpscreens BIN]

DIR is a checkout of VICE's testprogs (the SVN repository, or the GitHub
mirror libsidplayfp/VICE-testprogs). Tests are run as x64sc's testbench
runs them (testprog: a 1541 on device 8, the debug cartridge at $D7FF,
-limitcycles from power-on, autostart, the C64C defaults: 8565, 6526A,
8580), with the testlist's options mapped to VERA64's models: vicii-pal /
vicii-ntsc / vicii-ntscold, vicii-old / vicii-new, cia-old / cia-new,
sid-old / sid-new, mountd64 / mountg64 / mountd81 / mountcrt. Tests needing hardware
VERA64 doesn't have (REU, GeoRAM, 1571/1581, ...) and the interactive and
analyzer ones are skipped. Screenshot tests are judged by the testbench's
own cmpscreens against the test's reference picture.

Output: one line per test that differs from x64sc, and a summary; the full
table goes to OUT/results.csv."""
import argparse, concurrent.futures as cf, csv, os, subprocess, sys

ap = argparse.ArgumentParser()
ap.add_argument('--testprogs', required=True)
ap.add_argument('--roms', required=True)
ap.add_argument('--results', help="x64sc's result file (default: the newest in testbench/results)")
ap.add_argument('--filter', action='append', default=[], help='only tests whose path/name contains this (repeatable)')
ap.add_argument('-j', type=int, default=os.cpu_count() or 2)
ap.add_argument('--out', default='/tmp/v64tb')
ap.add_argument('--vera', default='./target/release/vera64')
ap.add_argument('--vice', help='also run each test in this x64sc (e.g. x64sc 3.7.1, the version VERA64 follows) and compare with it instead of the results file')
ap.add_argument('--cmpscreens', help='built from testbench/cmpscreens.c (built here if missing)')
a = ap.parse_args()

TB = os.path.join(a.testprogs, 'testbench')
os.makedirs(a.out, exist_ok=True)
cmp_bin = a.cmpscreens or os.path.join(a.out, 'cmpscreens')
if not os.path.exists(cmp_bin):
    subprocess.run(['gcc', '-O2', '-o', cmp_bin, os.path.join(TB, 'cmpscreens.c'), '-lm'], check=True)
if not a.results:
    rs = sorted(f for f in os.listdir(os.path.join(TB, 'results')) if f.startswith('x64sc-r') and f.endswith('-result.txt'))
    a.results = os.path.join(TB, 'results', rs[-1])

# x64sc's results: path,prog,result,type,d64,g64,crt,cia,sid,videotype,videosubtype
vice = {}
for row in csv.reader(open(a.results)):
    if len(row) >= 11:
        vice[(row[0], row[1], row[3], row[4], row[5], row[6], row[7], row[8], row[9], row[10])] = row[2]

UNSUPPORTED = ('plus60k', 'plus256k', 'dqbb', 'ramcart', 'isepic', 'mountd71', 'mountp64')

tests = []
for line in open(os.path.join(TB, 'x64sc-testlist.txt')):
    line = line.strip()
    if not line or line.startswith('#'):
        continue
    f = line.split(',')
    path, prog, typ, cycles, opts = f[0], f[1], f[2], int(f[3]), f[4:]
    if a.filter and not any(s in path + prog for s in a.filter):
        continue
    t = dict(path=path, prog=prog, type=typ, cycles=cycles, d64='', g64='', d81='', crt='', cia='-1', sid='-1', vt='-1', vst='-1', expect='ok', skip=None, reu=0, geo=0)
    for o in opts:
        o = o.strip()
        if o.startswith('expect:'):
            t['expect'] = o[7:]
        elif o.startswith(('comment:', 'warn:')) or o == '' or o == 'default':
            pass
        elif o.startswith('mountd64:'):
            t['d64'] = o[9:]
        elif o.startswith('mountg64:'):
            t['g64'] = o[9:]
        elif o.startswith('mountd81:'):
            t['d81'] = o[9:]
        elif o.startswith('mountcrt:'):
            t['crt'] = o[9:]
        elif o in ('vicii-pal', 'vicii-ntsc', 'vicii-ntscold'):
            t['vt'] = {'vicii-pal': 'PAL', 'vicii-ntsc': 'NTSC', 'vicii-ntscold': 'NTSCOLD'}[o]
        elif o in ('vicii-old', 'vicii-new'):
            vt = t['vt'] if t['vt'] != '-1' else 'PAL'
            t['vst'] = {('PAL', 'vicii-old'): '6569', ('PAL', 'vicii-new'): '8565', ('NTSC', 'vicii-old'): '6567', ('NTSC', 'vicii-new'): '8562'}.get((vt, o), '-1')
        elif o in ('cia-old', 'cia-new'):
            t['cia'] = '0' if o == 'cia-old' else '1'
        elif o in ('sid-old', 'sid-new'):
            t['sid'] = '0' if o == 'sid-old' else '1'
        elif o.startswith('reu') and o[3:-1].isdigit() and o[-1] in 'km':
            t['reu'] = int(o[3:-1]) * (1024 if o[-1] == 'm' else 1)
        elif o.startswith('geo') and o[3:-1].isdigit() and o[-1] in 'km':
            t['geo'] = int(o[3:-1]) * (1024 if o[-1] == 'm' else 1)
        elif o.startswith(UNSUPPORTED):
            t['skip'] = 'needs ' + o
        else:
            t['skip'] = 'option ' + o
    if typ not in ('exitcode', 'screenshot'):
        t['skip'] = typ
    t['vice'] = vice.get((path, prog, typ, t['d64'], t['g64'], t['crt'], t['cia'], t['sid'], t['vt'], t['vst']), '?')
    tests.append(t)

def model(t):
    vt, vst = t['vt'], t['vst']
    if vt == 'NTSCOLD':
        return 'oldntsc'
    if vt == 'NTSC':
        return 'ntsc' if vst == '6567' else 'newntsc'
    return 'c64' if vst == '6569' else 'c64c'

def refshot(t):
    """getscreenshotname in testbench.sh, for x64sc's default 8565."""
    d = os.path.join(TB, t['path'], 'references')
    name = t['prog'] or t['crt']
    vt, vst = t['vt'], t['vst']
    sub = vst if vst in ('6569', '8565') else '8565'
    if vt == 'NTSC':
        sub = {'8565': '8562', '6569': '6567'}.get(sub, sub) if vst == '-1' else vst
    cands = [f'{name}-{sub}.png']
    if vt == 'NTSC':
        cands.append(f'{name}-ntsc.png')
    if vt == 'NTSCOLD':
        cands.append(f'{name}-ntscold.png')
    cands.append(f'{name}.png')
    for c in cands:
        p = os.path.join(d, c)
        if os.path.exists(p):
            return p
    return None

def run(t):
    if t['skip']:
        return 'skip'
    tdir = os.path.join(TB, t['path'])
    cmd = [a.vera, 'testprog', '--roms', a.roms, '--model', model(t), '--cycles', str(t['cycles']),
           '--cia', '6526' if t['cia'] == '0' else '6526a', '--sid', '6581' if t['sid'] == '0' else '8580']
    if t['prog']:
        cmd += ['--prg', os.path.join(tdir, t['prog'])]
    for k in ('d64', 'g64', 'd81'):
        if t[k]:
            cmd += ['--d64', os.path.join(tdir, t[k])]
    if t['crt']:
        cmd += ['--cart', os.path.join(tdir, t['crt'])]
    if t['reu']:
        cmd += ['--reu', str(t['reu'])]
    if t['geo']:
        cmd += ['--georam', str(t['geo'])]
    shot = None
    if t['type'] == 'screenshot':
        ref = refshot(t)
        if not ref:
            return 'noref'
        shot = os.path.join(a.out, (t['path'] + (t['prog'] or t['crt'])).replace('/', '_').replace('.', '_') + f"-{model(t)}.png")
        cmd += ['--png', shot]
    try:
        p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=1800)
    except subprocess.TimeoutExpired:
        return 'hang'
    if p.returncode == 3:
        return 'unsupported'
    if p.returncode not in (0, 1, 255):
        return f'crash({p.returncode})'
    if t['type'] == 'exitcode':
        return {0: 'ok', 255: 'error', 1: 'timeout'}[p.returncode]
    if p.returncode == 255:
        return 'error'
    yo = '23' if model(t) in ('ntsc', 'newntsc', 'oldntsc') else '35'
    ryo = '23' if ('ntsc' in os.path.basename(ref) or '8562' in ref or '6567' in ref) else '35'
    c = subprocess.run([cmp_bin, ref, '32', ryo, shot, '32', yo], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return 'ok' if c.returncode == 0 else 'error'

def vice_run(t):
    """The same test in x64sc, as x64sc-hooks.sh runs it."""
    if t['skip']:
        return 'skip'
    R = a.roms
    tdir = os.path.join(TB, t['path'])
    # one display for all runs (set DISPLAY, e.g. to an Xvfb); xvfb-run -a otherwise
    cmd = ([] if os.environ.get('DISPLAY') else ['xvfb-run', '-a']) + [a.vice, '-default', '-model', 'c64c', '-VICIIfilter', '0', '-VICIIextpal', '-VICIIpalette', 'pepto-pal.vpl',
           '-VICIIsaturation', '1000', '-VICIIbrightness', '1000', '-VICIIcontrast', '1000', '-VICIIgamma', '1000', '-VICIItint', '1000', '-warp', '-debugcart', '-jamaction', '1',
           '-autostartprgmode', '1', '-drive8extend', '0', '+easyflashcrtwrite', '-sounddev', 'dummy',
           '-kernal', f'{R}/kernal-901227-03.bin', '-basic', f'{R}/basic-901226-01.bin', '-chargen', f'{R}/chargen-901225-01.bin',
           '-dos1541', f'{R}/dos1541-325302-01_901229-05.bin']
    vt, vst = t['vt'], t['vst']
    if vt == 'NTSC':
        cmd += ['-ntsc', '-power60']
    elif vt == 'NTSCOLD':
        cmd += ['-ntscold', '-power60']
    if vst != '-1':
        cmd += ['-VICIImodel', vst]
    if t['cia'] != '-1':
        cmd += ['-ciamodel', t['cia']]
    if t['sid'] != '-1':
        cmd += ['-sidenginemodel', '2048' if t['sid'] == '0' else '2049']
    for k in ('d64', 'g64', 'd81'):
        if t[k]:
            cmd += ['-8', os.path.join(tdir, t[k])]
    if t['crt']:
        cmd += ['-cartcrt', os.path.join(tdir, t['crt'])]
    if t['reu']:
        cmd += ['-reu', '-reusize', str(t['reu'])]
    if t['geo']:
        cmd += ['-georam', '-georamsize', str(t['geo'])]
    shot = None
    if t['type'] == 'screenshot':
        ref = refshot(t)
        if not ref:
            return 'noref'
        shot = os.path.join(a.out, (t['path'] + (t['prog'] or t['crt'])).replace('/', '_').replace('.', '_') + f"-{model(t)}-vice.png")
        if os.path.exists(shot):
            os.remove(shot)
        cmd += ['-exitscreenshot', shot]
    cmd += ['-limitcycles', str(t['cycles'])]
    if t['prog']:
        cmd += [os.path.join(tdir, t['prog'])]
    try:
        p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=1800)
    except subprocess.TimeoutExpired:
        return 'hang'
    rc = p.returncode
    if t['type'] == 'exitcode':
        return {0: 'ok', 255: 'error', 1: 'timeout'}.get(rc, f'crash({rc})')
    if rc not in (0, 1, 255) or not os.path.exists(shot):
        return f'crash({rc})'
    yo = '23' if vt in ('NTSC', 'NTSCOLD') else '35'
    ryo = '23' if ('ntsc' in os.path.basename(ref) or '8562' in ref or '6567' in ref) else '35'
    c = subprocess.run([cmp_bin, ref, '32', ryo, shot, '32', yo], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return 'ok' if c.returncode == 0 else 'error'

def both(t):
    r = run(t)
    if a.vice:
        t['vice'] = vice_run(t)
    return r

with cf.ThreadPoolExecutor(a.j) as ex:
    res = list(ex.map(both, tests))

rows, agree, differ, skipped = [], 0, [], 0
for t, r in zip(tests, res):
    t['vera'] = r
    rows.append(t)
    if r == 'skip':
        skipped += 1
        continue
    if r == t['vice']:
        agree += 1
    else:
        differ.append(t)
with open(os.path.join(a.out, 'results.csv'), 'w', newline='') as f:
    w = csv.writer(f)
    w.writerow(['path', 'prog', 'type', 'cycles', 'model', 'cia', 'sid', 'd64', 'g64', 'crt', 'vice', 'vera', 'skip'])
    for t in rows:
        w.writerow([t['path'], t['prog'], t['type'], t['cycles'], model(t), t['cia'], t['sid'], t['d64'], t['g64'], t['crt'], t['vice'], t['vera'], t['skip'] or ''])
for t in differ:
    print(f"{t['vice']:>8} -> {t['vera']:<8} {t['type']:<10} {model(t):<8} cia{t['cia']} sid{t['sid']} {t['path']}{t['prog']} {t['d64']}{t['g64']}{t['crt']}")
vok = sum(1 for t in rows if t['vera'] != 'skip' and t['vice'] == 'ok')
both = sum(1 for t in rows if t['vera'] == 'ok' and t['vice'] == 'ok')
print(f"\n{len(rows)} tests: {skipped} skipped; of {len(rows) - skipped} run, {agree} have the same result as x64sc, {len(differ)} differ")
print(("x64sc " + (os.path.basename(a.vice) + " (run here)" if a.vice else "(results file " + os.path.basename(a.results) + ")")) + f" passes {vok} of them; VERA64 passes {both} of those, and {sum(1 for t in rows if t['vera'] == 'ok' and t['vice'] != 'ok')} that x64sc doesn't")
