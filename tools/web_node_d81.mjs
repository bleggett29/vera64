// The .wasm build under Node: put a .d81 in (device 8 becomes a 1581), LOAD"$",8 and LIST it, then a .d64 (a 1541 again).
// node tools/web_node_d81.mjs DISK.d81 [ROMDIR]   (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
import fs from 'fs';
const e = (await WebAssembly.instantiate(fs.readFileSync('web/www/vera64.wasm'), {})).instance.exports;
const put = (b) => { const p = e.v64_alloc(b.length); new Uint8Array(e.memory.buffer, p, b.length).set(b); return [p, b.length]; };
const R = (process.argv[3] || process.env.VERA64_ROMS || 'roms') + '/';
const text = () => { const b = new Uint8Array(e.memory.buffer, e.v64_screen_text(), 1000); let s = []; for (let r = 0; r < 25; r++) s.push(String.fromCharCode(...b.subarray(r * 40, r * 40 + 40)).trimEnd()); return s; };
const run = (n) => { for (let i = 0; i < n; i++) e.v64_frame(); };
const ok = (c, m) => { console.log((c ? 'ok    ' : 'FAIL  ') + m); if (!c) process.exitCode = 1; };
e.v64_init(...['basic-901226-01.bin','kernal-901227-03.bin','chargen-901225-01.bin','dos1541-325302-01_901229-05.bin'].map(f => put(fs.readFileSync(R + f))).flat());
run(150);
const d81 = fs.readFileSync(process.argv[2]);
ok(e.v64_attach(...put(d81)) === 2, 'a .d81 without the 1581 ROM is refused (2)');
ok(e.v64_dos1581(...put(fs.readFileSync(R + 'dos1581-318045-02.bin'))) === 0, '1581 ROM taken');
ok(e.v64_attach(...put(d81)) === 0 && e.v64_drive_type() === 1581, 'device 8 is a 1581');
run(100); e.v64_paste(...put(Buffer.from('LOAD"$",8\r'))); run(300); e.v64_paste(...put(Buffer.from('LIST\r'))); run(100);
const t = text(); console.log(t.filter(x => x).join('\n'));
ok(t.some(l => l.includes('BLOCKS FREE')), 'the directory lists');
const n = e.v64_disk_save();
ok(n === d81.length && Buffer.from(new Uint8Array(e.memory.buffer, e.v64_out_ptr(), n)).equals(d81), 'Save disk gives the image back unchanged');
const s = e.v64_snapshot_file(); const snap = Buffer.from(new Uint8Array(e.memory.buffer, e.v64_out_ptr(), s));
ok(e.v64_attach(...put(fs.readFileSync('tests/scripts/data/blank.d64'))) === 0 && e.v64_drive_type() === 1541, 'a .d64 makes it a 1541 again');
ok(e.v64_snapshot_file_load(...put(snap)) === 0 && e.v64_drive_type() === 1581, 'the snapshot brings the 1581 back');
