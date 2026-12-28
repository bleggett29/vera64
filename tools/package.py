#!/usr/bin/env python3
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
# Pack the built programs for a release. Run from the repository's root after `cargo build --release`:
#   python3 tools/package.py VERSION PLATFORM [BINDIR]     -> dist/vera64-VERSION-PLATFORM.tar.gz (.zip for win64)
import json, os, shutil, subprocess, sys, tarfile, zipfile
from pathlib import Path

version, plat = sys.argv[1], sys.argv[2]
bindir = Path(sys.argv[3] if len(sys.argv) > 3 else 'target/release')
win = plat.startswith('win')
mac = plat.startswith('macos')
exe = '.exe' if win else ''
eol = '\r\n' if win else '\n'
name = f'vera64-{version}-{plat}'
out = Path('dist') / name
if out.exists():
    shutil.rmtree(out)
out.mkdir(parents=True)

def text(path, s):
    p = out / path
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(s.replace('\n', eol).encode('utf-8'))

def copy(src, dst):
    p = out / dst
    p.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, p)
    return p

for b in ('vera64', 'vera64-gui'):
    os.chmod(copy(bindir / (b + exe), b + exe), 0o755)

run = '' if win else './'
text('README.txt', f'''VERA64 {version} ({plat})
A cycle-exact Commodore 64 for developers and their AI agents. No installation: unpack and run.

  {run}vera64-gui{exe}                    the emulator with its debugger, in a window
  {run}vera64{exe} serve --port 6510      the debug server
  {run}vera64{exe} mcp                    MCP server over stdio
  {run}vera64{exe} test SCRIPT.v64t       run a test script

docs/vera64-guide.html is the guide (open it in a browser), docs/REFERENCE.md has every command.
AGENTS.md is for an AI agent that is to use VERA64.
examples/ has a small program to open in the window, as a PRG and as a tape.

The C64's and the 1541's ROMs are built in. The 1581's ROM (for .d81 disks) and Commodore's own
1541 DOS (many fast loaders need it) are not supplied; if you have them, put them in roms/.
''' + ('''
The programs are not signed, so Windows SmartScreen may warn the first time.
''' if win else '''
The programs are not notarized, so macOS blocks them after a download. To allow them,
run this in Terminal, in this folder:
  xattr -dr com.apple.quarantine .
''' if mac else '''
Needs glibc 2.35 or later (Ubuntu 22.04, Debian 12, Raspberry Pi OS 12). The window also needs
ALSA (libasound2) and OpenGL; the command-line program needs neither.
''') + f'''
(C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team. GNU GPL v3 or later: see
COPYING, and licenses/ for the parts by others. Source code for this version:
https://github.com/bleggett29/vera64/tree/{version}
''')
text('roms/PUT-ROMS-HERE.txt', '''Optional. VERA64 runs without any files here.

  dos1541-325302-01_901229-05.bin    Commodore's 1541 DOS, for fast loaders; then select it
                                     (Machine > ROMs in the window, --roms open:roms on the command line)
  dos1581-318045-02.bin              the 1581's ROM, needed for .d81 disks
''')
copy('COPYING', 'COPYING')
copy('AGENTS.md', 'AGENTS.md')
copy('docs/REFERENCE.md', 'docs/REFERENCE.md')
copy('docs/vera64-guide.html', 'docs/vera64-guide.html')
for f in ('vera64-logo.png', 'vera64-logo.svg', 'vera64-logo-transparent.png', 'vera64-logo-transparent.svg', 'vera64.ico'):
    copy('assets/' + f, 'assets/' + f)
for f in ('hello.prg', 'hello.tap'):
    copy('tests/scripts/data/tape/' + f, 'examples/' + f)
for f in ('LICENSE', 'COPYING', 'COPYING.LESSER', 'CREDITS.md'):
    copy('open-roms/' + f, 'licenses/open-roms/' + f)
copy('dos1541/LICENSE', 'licenses/dos1541/LICENSE')

# the licence texts of the Rust crates linked in, for this platform
host = [l.split()[1] for l in subprocess.check_output(['rustc', '-vV'], text=True).splitlines() if l.startswith('host:')][0]
target = os.environ.get('VERA64_TARGET', host)
meta = json.loads(subprocess.check_output(
    ['cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', target], encoding='utf-8'))
pk = {p['id']: p for p in meta['packages']}
nodes = {n['id']: n for n in meta['resolve']['nodes']}
todo = [i for i, p in pk.items() if p['name'] in ('vera64-gui', 'vera64-dbg')]
seen = set()
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
crates = sorted((pk[i] for i in seen if pk[i]['source']), key=lambda p: (p['name'], p['version']))
texts, body, bare = {}, [], []
for p in crates:
    d = Path(p['manifest_path']).parent
    files = sorted(f for f in d.iterdir() if f.is_file() and f.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'UNLICENSE')))
    body.append(f"{p['name']} {p['version']}  {p['license'] or 'see its files'}  {p['repository'] or ''}")
    if not files:
        bare.append(p['name'])
    for f in files:
        texts.setdefault(f.read_text(encoding='utf-8', errors='replace').replace('\r\n', '\n').strip(), []).append(f"{p['name']} {p['version']}")
    for f in sorted(d.glob('fonts/*.txt')) + sorted(d.glob('fonts/*LICENSE*')):     # egui's built-in fonts
        texts.setdefault(f.read_text(encoding='utf-8', errors='replace').strip(), []).append(f"{p['name']} {f.name}")
# a crate under the Boost license only, without its text: the same text comes with another crate (clipboard-win
# has it from error-code, which it needs and which is by the same author)
boost = next((t for t in texts if t.startswith('Boost Software License - Version 1.0')), None)
for p in crates:
    if p['name'] in bare and p['license'] == 'BSL-1.0' and boost:
        texts[boost].append(f"{p['name']} {p['version']}")
        bare.remove(p['name'])

s = 'Rust crates in these programs, and their licences.\n\n' + '\n'.join(body) + '\n'
for t, who in texts.items():
    s += '\n' + '=' * 78 + '\n' + ', '.join(dict.fromkeys(who)) + '\n' + '-' * 78 + '\n' + t + '\n'
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
if bare:       # published without the text; all of them offer the MIT license
    no = [p for p in crates if p['name'] in bare]
    odd = [p['name'] for p in no if 'MIT' not in (p['license'] or '')]
    if odd:
        sys.exit('no licence text for: ' + ', '.join(odd))
    s += '\n' + '=' * 78 + '\nUsed under the MIT license; their packages come without its text:\n'
    s += ''.join(f"  {p['name']} {p['version']}, (c) {', '.join(p['authors']) or 'its authors'}, {p['repository'] or ''}\n" for p in no)
    s += '-' * 78 + '\n' + MIT + '\n'
text('licenses/THIRD-PARTY-RUST.txt', s)
print(f'{len(crates)} crates, no licence file of their own: {", ".join(bare) or "none"}')

if win:
    arc = Path('dist') / (name + '.zip')
    with zipfile.ZipFile(arc, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in sorted(out.rglob('*')):
            if f.is_file():
                z.write(f, f.relative_to('dist').as_posix())
else:
    arc = Path('dist') / (name + '.tar.gz')
    def own(t):
        t.uid = t.gid = 0; t.uname = t.gname = 'root'
        t.mode = 0o755 if t.isdir() or t.name.endswith(('/vera64', '/vera64-gui')) else 0o644
        return t
    with tarfile.open(arc, 'w:gz') as t:
        t.add(out, name, filter=own)
print(arc, arc.stat().st_size)
