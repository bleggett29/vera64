// Load a .tap in the .wasm build under Node (PLAY, LOAD, RUN) and print the datasette state and a frame hash. (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
import fs from 'fs';
const e = (await WebAssembly.instantiate(fs.readFileSync('web/www/vera64.wasm'), {})).instance.exports;
const put = (b) => { const p = e.v64_alloc(b.length); new Uint8Array(e.memory.buffer, p, b.length).set(b); return [p, b.length]; };
const R = (process.env.VERA64_ROMS || 'roms') + '/';
e.v64_init(...['basic-901226-01.bin','kernal-901227-03.bin','chargen-901225-01.bin','dos1541-325302-01_901229-05.bin'].map(f=>put(fs.readFileSync(R+f))).flat());
for (let i=0;i<150;i++) e.v64_frame();
if (e.v64_tape_insert(...put(fs.readFileSync(process.argv[2])))) throw 'tape';
e.v64_tape_key(1); e.v64_paste(...put(Buffer.from('LOAD\rRUN\r')));
let h=1469598103934665603n; const M=(1n<<64n)-1n;
const n = +(process.argv[3] || 3000);
for (let i=0;i<n;i++){ e.v64_frame();
  if(i%500==499) { const st=e.v64_tape_state(); console.log(i+1, 'key', st&7, 'motor', (st>>3)&1, 'counter', (st>>>8)/10); } }
const f=new Uint8Array(e.memory.buffer,e.v64_frame_ptr(),384*272); for(const x of f){h=((h^BigInt(x))*1099511628211n)&M;}
console.log('frame', h.toString(16).padStart(16,'0'), 'clk', e.v64_clk_lo());
const tp = e.v64_screen_text(); const tx = Buffer.from(new Uint8Array(e.memory.buffer, tp, 1000)).toString('latin1');
for (let r = 0; r < 25; r++) { const l = tx.slice(r * 40, r * 40 + 40).trimEnd(); if (l) console.log('  |', l); }
