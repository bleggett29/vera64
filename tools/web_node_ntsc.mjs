// Boot a disk in the .wasm build under Node and print a frame hash every 500 frames (compare: cargo run -p vera64-web --example diskboot). (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
import fs from 'fs';
const e = (await WebAssembly.instantiate(fs.readFileSync('web/www/vera64.wasm'), {})).instance.exports;
const put = (b) => { const p = e.v64_alloc(b.length); new Uint8Array(e.memory.buffer, p, b.length).set(b); return [p, b.length]; };
const R = (process.env.VERA64_ROMS || 'roms') + '/';
e.v64_init(...['basic-901226-01.bin','kernal-901227-03.bin','chargen-901225-01.bin','dos1541-325302-01_901229-05.bin'].map(f=>put(fs.readFileSync(R+f))).flat());
if (process.argv[3]) e.v64_reset(+process.argv[3], 1);
console.log('model', e.v64_model(), 'h', e.v64_screen_h(), 'fps', e.v64_fps_milli());
for (let i=0;i<150;i++) e.v64_frame();
e.v64_attach(...put(fs.readFileSync(process.argv[2]))); e.v64_paste(...put(Buffer.from('LOAD"*",8,1\r')));
let h=1469598103934665603n; const M=(1n<<64n)-1n;
for (let i=0;i<3000;i++){ if(i==400) e.v64_paste(...put(Buffer.from('RUN\r'))); e.v64_frame();
  const f=new Uint8Array(e.memory.buffer,e.v64_frame_ptr(),384*e.v64_screen_h()); for(const x of f){h=((h^BigInt(x))*1099511628211n)&M;}
  if(i%500==499) console.log(i+1, h.toString(16).padStart(16,'0'), 'pc='+e.v64_pc().toString(16).padStart(4,'0'), 'clk='+e.v64_clk_lo()); }

const H=e.v64_screen_h(); const f=new Uint8Array(e.memory.buffer,e.v64_frame_ptr(),384*H); fs.writeFileSync('/tmp/wnb.pgm', Buffer.concat([Buffer.from('P5 384 '+H+' 15\n'), Buffer.from(f.map(x=>x&15))]));
