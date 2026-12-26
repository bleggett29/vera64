//! A runnable PRG from a machine state: LOAD and RUN it on a C64 (real or
//! emulated) and the program carries on where the snapshot was taken.
//!
//! The PRG holds a small BASIC SYS line and a stub, the colour RAM, the 64 KB
//! of RAM compressed, and the restore code. The stub puts colour RAM back,
//! moves the compressed data to the top of memory and the restore code into a
//! stretch of the snapshot's RAM that holds one repeated byte, then jumps
//! there. The restore code unpacks all of RAM (zero page and stack included;
//! it uses neither), sets the SID, VIC-II and both CIAs from the snapshot,
//! fills its own stretch back with the repeated byte except for its last few
//! instructions, sets $00/$01, and RTIs into the snapshot's PC with its A, X,
//! Y, SP and flags.
//!
//! What can't come back: the 1541 (a disk load in progress is lost), the
//! SID's envelopes and oscillators (its registers are set, so notes start
//! again), pending interrupts and sprite collisions, the exact raster
//! position, and the few bytes holding the last restore instructions plus the
//! three stack bytes below SP used for the RTI.
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use crate::c64::C64;
use std::collections::HashMap;

// ---------------------------------------------------------------- a small 6502 assembler

#[derive(Clone, Copy)]
enum Fix {
    Abs(&'static str, i32),
    Rel(&'static str),
}

struct Asm {
    base: u16,
    code: Vec<u8>,
    labels: HashMap<&'static str, u16>,
    fixups: Vec<(usize, Fix)>,
}

impl Asm {
    fn new(base: u16) -> Asm {
        Asm { base, code: Vec::new(), labels: HashMap::new(), fixups: Vec::new() }
    }
    fn pc(&self) -> u16 {
        self.base.wrapping_add(self.code.len() as u16)
    }
    fn label(&mut self, l: &'static str) {
        assert!(self.labels.insert(l, self.pc()).is_none(), "label {} twice", l);
    }
    fn b(&mut self, bytes: &[u8]) {
        self.code.extend_from_slice(bytes);
    }
    /// opcode + absolute address
    fn abs(&mut self, op: u8, a: u16) {
        self.b(&[op, a as u8, (a >> 8) as u8]);
    }
    /// opcode + label (+ offset) address
    fn absl(&mut self, op: u8, l: &'static str, off: i32) {
        self.code.push(op);
        self.fixups.push((self.code.len(), Fix::Abs(l, off)));
        self.b(&[0, 0]);
    }
    fn br(&mut self, op: u8, l: &'static str) {
        self.code.push(op);
        self.fixups.push((self.code.len(), Fix::Rel(l)));
        self.code.push(0);
    }
    fn finish(mut self) -> Result<Vec<u8>, String> {
        for (at, f) in self.fixups.clone() {
            match f {
                Fix::Abs(l, off) => {
                    let a = (*self.labels.get(l).ok_or(format!("no label {}", l))? as i32 + off) as u16;
                    self.code[at] = a as u8;
                    self.code[at + 1] = (a >> 8) as u8;
                }
                Fix::Rel(l) => {
                    let t = *self.labels.get(l).ok_or(format!("no label {}", l))? as i32;
                    let from = self.base as i32 + at as i32 + 1;
                    let d = t - from;
                    if !(-128..=127).contains(&d) {
                        return Err(format!("branch to {} out of range ({})", l, d));
                    }
                    self.code[at] = d as i8 as u8;
                }
            }
        }
        Ok(self.code)
    }
}

const LDA_I: u8 = 0xa9;
const LDX_I: u8 = 0xa2;
const LDY_I: u8 = 0xa0;
const LDA_A: u8 = 0xad;
const LDA_AX: u8 = 0xbd;
const STA_A: u8 = 0x8d;
const STA_AX: u8 = 0x9d;
const STA_Z: u8 = 0x85;
const LDA_IY: u8 = 0xb1;
const STA_IY: u8 = 0x91;
const INC_A: u8 = 0xee;
const INC_Z: u8 = 0xe6;
const DEC_Z: u8 = 0xc6;
const CMP_I: u8 = 0xc9;
const CPY_I: u8 = 0xc0;
const AND_I: u8 = 0x29;
const ADC_I: u8 = 0x69;
const JMP: u8 = 0x4c;
const BCC: u8 = 0x90;
const BEQ: u8 = 0xf0;
const BNE: u8 = 0xd0;
const BPL: u8 = 0x10;
const SEI: u8 = 0x78;
const CLC: u8 = 0x18;
const TAX: u8 = 0xaa;
const INX: u8 = 0xe8;
const INY: u8 = 0xc8;
const DEX: u8 = 0xca;
const DEY: u8 = 0x88;
const TXS: u8 = 0x9a;
const RTI: u8 = 0x40;

// ---------------------------------------------------------------- compression

/// The stream: tokens decoded in address order.
///   $00-$7F  literal: n+1 bytes follow
///   $80-$BF  run: (n&$3F)+3 copies of the next byte
///   $C0-$FE  copy: (n&$3F)+3 bytes from the absolute address that follows (lo, hi)
///   $FF $00  end;  $FF $01 lo hi  continue writing at that address
struct Packed {
    bytes: Vec<u8>,
    /// for each token: (input offset of its first byte, output address after it)
    marks: Vec<(usize, u32)>,
}

fn pack(mem: &[u8; 0x10000], segs: &[(u32, u32)]) -> Packed {
    let mut out = Vec::new();
    let mut marks = Vec::new();
    // where each 3-byte sequence was last seen (only in already-written segments)
    let mut seen: HashMap<[u8; 3], Vec<u32>> = HashMap::new();
    let mut written: Vec<(u32, u32)> = Vec::new();
    let in_written = |w: &Vec<(u32, u32)>, a: u32, n: u32| w.iter().any(|&(s, e)| a >= s && a + n <= e);
    for &(s, e) in segs {
        marks.push((out.len(), s));
        out.extend_from_slice(&[0xff, 0x01, s as u8, (s >> 8) as u8]);
        let mut a = s;
        let mut lit: Vec<u8> = Vec::new();
        let flush = |out: &mut Vec<u8>, marks: &mut Vec<(usize, u32)>, lit: &mut Vec<u8>, at: u32| {
            let mut o = at - lit.len() as u32;
            for ch in lit.chunks(128) {
                marks.push((out.len(), o + ch.len() as u32));
                out.push(ch.len() as u8 - 1);
                out.extend_from_slice(ch);
                o += ch.len() as u32;
            }
            lit.clear();
        };
        let mut cur_start = s;
        while a < e {
            let rem = e - a;
            // a run of one byte
            let mut run = 1;
            while run < 66 && run < rem && mem[(a + run) as usize] == mem[a as usize] {
                run += 1;
            }
            // a copy of earlier output
            let mut best = (0u32, 0u32);
            if rem >= 3 {
                let key = [mem[a as usize], mem[a as usize + 1], mem[a as usize + 2]];
                let cur = (cur_start, a);
                if let Some(c) = seen.get(&key) {
                    for &src in c.iter().rev().take(32) {
                        let mut n = 0;
                        while n < 65 && n < rem && src + n < a && mem[(src + n) as usize] == mem[(a + n) as usize] {
                            n += 1;
                        }
                        let ok = in_written(&written, src, n) || (src >= cur.0 && src + n <= cur.1);
                        if ok && n > best.1 {
                            best = (src, n);
                        }
                    }
                }
            }
            let (tok_len, kind) = if run >= 3 && run >= best.1 { (run, 1) } else if best.1 >= 4 { (best.1, 2) } else { (1, 0) };
            if kind == 0 {
                lit.push(mem[a as usize]);
            } else {
                flush(&mut out, &mut marks, &mut lit, a);
                marks.push((out.len(), a + tok_len));
                if kind == 1 {
                    out.push(0x80 | (tok_len - 3) as u8);
                    out.push(mem[a as usize]);
                } else {
                    out.push(0xc0 | (best.1 - 3) as u8);
                    out.push(best.0 as u8);
                    out.push((best.0 >> 8) as u8);
                }
            }
            for k in 0..tok_len {
                let p = a + k;
                if p + 2 < e {
                    seen.entry([mem[p as usize], mem[p as usize + 1], mem[p as usize + 2]]).or_default().push(p);
                }
            }
            a += tok_len;
        }
        flush(&mut out, &mut marks, &mut lit, e);
        written.push((s, e));
        cur_start = e;
        let _ = cur_start;
    }
    marks.push((out.len(), 0));
    out.extend_from_slice(&[0xff, 0x00]);
    Packed { bytes: out, marks }
}

// ---------------------------------------------------------------- the PRG

pub struct PrgInfo {
    pub prg: Vec<u8>,
    /// where the restore code ran, and how many of its last bytes stay there
    pub code_at: u16,
    pub code_left: usize,
    pub packed: usize,
    pub warnings: Vec<String>,
}

/// The restore code with a single shared byte fetch and a single byte store
/// (both self-modifying), jumped to and back through a return selector, so
/// every read and write goes through one pointer.
fn code3(m: &C64, base: u16, stream: u16, fill: (&[u8], usize), fill_len: usize, top: (u16, &[u8])) -> Result<(Vec<u8>, usize, usize), String> {
    let mut a = Asm::new(base);
    let sys = &m.sys;
    // Y = which caller to return to after GET / PUT
    // GET: A = byte at "rd", advance
    // returns: Y=0 main token, 1 literal byte, 2 run value, 3 copy lo, 4 copy hi, 5 cmd, 6 addr lo, 7 addr hi
    a.label("loop");
    a.b(&[LDY_I, 0]);
    a.absl(JMP, "get", 0);
    a.label("r0");
    a.b(&[CMP_I, 0x80]);
    a.br(BCC, "literal");
    a.b(&[CMP_I, 0xc0]);
    a.br(BCC, "run");
    a.b(&[CMP_I, 0xff]);
    a.br(BEQ, "cmd");
    a.absl(JMP, "copy", 0);
    a.label("literal");
    a.b(&[TAX, INX]);
    a.label("lit1");
    a.b(&[LDY_I, 1]);
    a.absl(JMP, "get", 0);
    a.label("r1");
    a.b(&[LDY_I, 0]);
    a.absl(JMP, "put", 0);
    a.label("p0");
    a.b(&[DEX]);
    a.br(BNE, "lit1");
    a.br(BEQ, "loop");
    a.label("run");
    a.b(&[AND_I, 0x3f, CLC, ADC_I, 3, TAX]);
    a.b(&[LDY_I, 2]);
    a.absl(JMP, "get", 0);
    a.label("r2");
    a.label("run1");
    a.b(&[LDY_I, 1]);
    a.absl(JMP, "put", 0);
    a.label("p1");
    a.b(&[DEX]);
    a.br(BNE, "run1");
    a.br(BEQ, "loop");
    a.label("cmd");
    a.b(&[LDY_I, 5]);
    a.absl(JMP, "get", 0);
    a.label("r5");
    a.br(BNE, "cmd_addr");
    a.absl(JMP, "done", 0);
    a.label("cmd_addr");
    a.b(&[LDY_I, 6]);
    a.absl(JMP, "get", 0);
    a.label("r6");
    a.absl(STA_A, "wr", 1);
    a.b(&[LDY_I, 7]);
    a.absl(JMP, "get", 0);
    a.label("r7");
    a.absl(STA_A, "wr", 2);
    a.absl(JMP, "loop", 0);
    a.label("copy");
    a.b(&[AND_I, 0x3f, CLC, ADC_I, 3, TAX]);
    a.b(&[LDY_I, 3]);
    a.absl(JMP, "get", 0);
    a.label("r3");
    a.absl(STA_A, "ms", 1);
    a.b(&[LDY_I, 4]);
    a.absl(JMP, "get", 0);
    a.label("r4");
    a.absl(STA_A, "ms", 2);
    a.label("copy1");
    a.label("ms");
    a.abs(LDA_A, 0);
    a.absl(INC_A, "ms", 1);
    a.br(BNE, "msok");
    a.absl(INC_A, "ms", 2);
    a.label("msok");
    a.b(&[LDY_I, 2]);
    a.absl(JMP, "put", 0);
    a.label("p2");
    a.b(&[DEX]);
    a.br(BNE, "copy1");
    a.absl(JMP, "loop", 0);
    // GET
    a.label("get");
    a.label("rd");
    a.abs(LDA_A, stream);
    a.absl(INC_A, "rd", 1);
    a.br(BNE, "rdok");
    a.absl(INC_A, "rd", 2);
    a.label("rdok");
    // dispatch on Y (preserving A: compare Y, not A)
    for (i, l) in ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7"].iter().enumerate() {
        let nxt: &'static str = Box::leak(format!("gd{}", i).into_boxed_str());
        a.b(&[CPY_I, i as u8]);
        a.br(BNE, nxt);
        a.b(&[CMP_I, 0x00]); // set Z/N from A again for the callers that test it (r5)
        a.absl(JMP, l, 0);
        a.label(nxt);
    }
    // PUT
    a.label("put");
    a.label("wr");
    a.abs(STA_A, 0);
    a.absl(INC_A, "wr", 1);
    a.br(BNE, "wrok");
    a.absl(INC_A, "wr", 2);
    a.label("wrok");
    for (i, l) in ["p0", "p1", "p2"].iter().enumerate() {
        let nxt: &'static str = Box::leak(format!("pd{}", i).into_boxed_str());
        a.b(&[CPY_I, i as u8]);
        a.br(BNE, nxt);
        a.absl(JMP, l, 0);
        a.label(nxt);
    }
    // ---- the top of RAM, which the stream sat in, from the table here
    a.label("done");
    let (top_at, top_bytes) = top;
    for (k, ch) in top_bytes.chunks(255).enumerate() {
        let l: &'static str = Box::leak(format!("tp{}", k).into_boxed_str());
        let t: &'static str = Box::leak(format!("toptab{}", k).into_boxed_str());
        a.b(&[LDX_I, ch.len() as u8]);
        a.label(l);
        a.absl(LDA_AX, t, -1);
        a.abs(STA_AX, top_at.wrapping_add((k * 255) as u16).wrapping_sub(1));
        a.b(&[DEX]);
        a.br(BNE, l);
    }
    // ---- the chips, with I/O in and the ROMs out
    a.b(&[LDA_I, 0x35, STA_Z, 0x01]);
    a.b(&[LDX_I, 0x18]);
    a.label("sid1");
    a.absl(LDA_AX, "sidtab", 0);
    a.abs(STA_AX, 0xd400);
    a.b(&[DEX]);
    a.br(BPL, "sid1");
    a.b(&[LDX_I, 0x2e]);
    a.label("vic1");
    a.absl(LDA_AX, "victab", 0);
    a.abs(STA_AX, 0xd000);
    a.b(&[DEX]);
    a.br(BPL, "vic1");
    for (base_io, c) in [(0xdc00u16, &sys.cia1), (0xdd00u16, &sys.cia2)] {
        let r = &c.regs;
        a.b(&[LDA_I, 0x7f]);
        a.abs(STA_A, base_io + 0x0d);
        for &(reg, v) in &[(2u16, r[2]), (3, r[3]), (0, r[0]), (1, r[1])] {
            a.b(&[LDA_I, v]);
            a.abs(STA_A, base_io + reg);
        }
        let al = c.tod_alarm();
        a.b(&[LDA_I, 0x80]);
        a.abs(STA_A, base_io + 0x0f);
        for i in (0..4).rev() {
            a.b(&[LDA_I, al[i]]);
            a.abs(STA_A, base_io + 8 + i as u16);
        }
        a.b(&[LDA_I, 0x00]);
        a.abs(STA_A, base_io + 0x0f);
        for i in (0..4).rev() {
            a.b(&[LDA_I, r[8 + i]]);
            a.abs(STA_A, base_io + 8 + i as u16);
        }
        for (lo, cr, t) in [(4u16, 0x0eu16, &c.ta), (6, 0x0f, &c.tb)] {
            a.b(&[LDA_I, t.cnt as u8]);
            a.abs(STA_A, base_io + lo);
            a.b(&[LDA_I, (t.cnt >> 8) as u8]);
            a.abs(STA_A, base_io + lo + 1);
            a.b(&[LDA_I, r[cr as usize] | 0x10]);
            a.abs(STA_A, base_io + cr);
            a.b(&[LDA_I, t.latch as u8]);
            a.abs(STA_A, base_io + lo);
            a.b(&[LDA_I, (t.latch >> 8) as u8]);
            a.abs(STA_A, base_io + lo + 1);
        }
        a.abs(LDA_A, base_io + 0x0d);
        a.b(&[LDA_I, 0x80 | (r[0x0d] & 0x1f)]);
        a.abs(STA_A, base_io + 0x0d);
    }
    // the tables (refilled with the rest; only read above)
    a.absl(JMP, "tail", 0);
    a.label("sidtab");
    a.b(&sys.sid.regs[..25]);
    a.label("victab");
    let mut vic = [0u8; 47];
    vic.copy_from_slice(&sys.vic.regs[..47]);
    vic[0x19] = 0xff; // acknowledge whatever is pending
    a.b(&vic);
    for (k, ch) in top_bytes.chunks(255).enumerate() {
        let t: &'static str = Box::leak(format!("toptab{}", k).into_boxed_str());
        a.label(t);
        a.b(ch);
    }
    // ---- the tail: refill the stretch up to here with its pattern (period k), then the CPU
    a.label("tail");
    let (seed, phase) = fill;
    let k = seed.len();
    if fill_len > 0 {
        a.b(&[LDY_I, (phase % k) as u8]);
        a.label("fl");
        a.absl(LDA_AX - 4, "seed", 0); // LDA abs,Y
        a.label("fp");
        a.abs(STA_A, base);
        a.absl(INC_A, "fp", 1);
        a.br(BNE, "fp_ok");
        a.absl(INC_A, "fp", 2);
        a.label("fp_ok");
        a.b(&[INY, CPY_I, k as u8]);
        a.br(BNE, "fy_ok");
        a.b(&[LDY_I, 0]);
        a.label("fy_ok");
        // count down fill_len (16 bits)
        a.absl(0xce, "cnt", 0); // DEC cnt
        a.br(BNE, "fl");
        a.absl(0xce, "cnt", 1); // DEC cnt+1 (counts 256-blocks; starts at hi+1)
        a.br(BNE, "fl");
        a.absl(JMP, "fdone", 0);
        a.label("cnt");
        let lo = (fill_len & 0xff) as u8;
        let hi = ((fill_len >> 8) as u8).wrapping_add(if lo == 0 { 0 } else { 1 });
        a.b(&[lo, hi]);
        a.label("seed");
        a.b(seed);
        a.label("fdone");
    }
    let c = &m.cpu;
    let sp = c.sp;
    a.b(&[LDA_I, c.p | 0x20]);
    a.abs(STA_A, 0x0100 | sp.wrapping_sub(2) as u16);
    a.b(&[LDA_I, c.pc as u8]);
    a.abs(STA_A, 0x0100 | sp.wrapping_sub(1) as u16);
    a.b(&[LDA_I, (c.pc >> 8) as u8]);
    a.abs(STA_A, 0x0100 | sp as u16);
    a.b(&[LDA_I, sys.port.dir, STA_Z, 0x00]);
    a.b(&[LDA_I, sys.port.data, STA_Z, 0x01]);
    a.b(&[LDX_I, sp.wrapping_sub(3), TXS]);
    a.b(&[LDA_I, c.a, LDX_I, c.x, LDY_I, c.y, RTI]);
    let tail_at = *a.labels.get("tail").unwrap() as usize - base as usize;
    let tail_end = a.code.len();
    let code = a.finish()?;
    Ok((code, tail_at, tail_end))
}

/// Assemble the restore code at `base`; the fill covers everything before the
/// tail, whose own size depends on the fill's length: settle it.
fn layout(m: &C64, base: u16, stream: u16, fill: (&[u8], usize), top: (u16, &[u8])) -> Result<(Vec<u8>, usize), String> {
    let mut fill_len = 0;
    for _ in 0..6 {
        let (_, ta, _) = code3(m, base, stream, fill, fill_len, top)?;
        if ta == fill_len {
            break;
        }
        fill_len = ta;
    }
    let (code, ta, _) = code3(m, base, stream, fill, fill_len, top)?;
    if ta != fill_len {
        return Err("restore code layout didn't settle".into());
    }
    Ok((code, ta))
}

/// The SYS stub at $0801: colour RAM, moves, jump.
fn stub(color: &[u8; 0x400], moves: &[(u16, u16, u32)], entry: u16, color_at: u16, pad_to: usize) -> Result<Vec<u8>, String> {
    let mut a = Asm::new(0x0801);
    // 10 SYS2061
    a.b(&[0x0b, 0x08, 0x0a, 0x00, 0x9e, b'2', b'0', b'6', b'1', 0x00, 0x00, 0x00]);
    a.b(&[SEI, LDA_I, 0x7f]);
    a.abs(STA_A, 0xdc0d);
    a.abs(STA_A, 0xdd0d);
    a.abs(LDA_A, 0xdc0d);
    a.abs(LDA_A, 0xdd0d);
    a.b(&[LDA_I, 0x0b]);
    a.abs(STA_A, 0xd011); // screen off while restoring
    // colour RAM (I/O is in at RUN)
    a.b(&[LDX_I, 0]);
    a.label("col");
    for p in 0..4u16 {
        a.abs(LDA_AX, color_at + p * 256);
        a.abs(STA_AX, 0xd800 + p * 256);
    }
    a.b(&[INX]);
    a.br(BNE, "col");
    let _ = color;
    // all RAM
    a.b(&[LDA_I, 0x34, STA_Z, 0x01]);
    // moves: (src, dst, len); backward copy when dst > src
    for (k, &(src, dst, len)) in moves.iter().enumerate() {
        if len == 0 {
            continue;
        }
        let pages = (len >> 8) as u16;
        let rem = (len & 0xff) as u16;
        let l1: &'static str = Box::leak(format!("mv{}a", k).into_boxed_str());
        let l2: &'static str = Box::leak(format!("mv{}b", k).into_boxed_str());
        let l3: &'static str = Box::leak(format!("mv{}c", k).into_boxed_str());
        let l4: &'static str = Box::leak(format!("mv{}d", k).into_boxed_str());
        let set = |a: &mut Asm, s: u16, d: u16| {
            a.b(&[LDA_I, s as u8, STA_Z, 0xfb, LDA_I, (s >> 8) as u8, STA_Z, 0xfc]);
            a.b(&[LDA_I, d as u8, STA_Z, 0xfd, LDA_I, (d >> 8) as u8, STA_Z, 0xfe]);
        };
        if dst > src {
            // the top part first, then whole pages downwards
            set(&mut a, src.wrapping_add(pages * 256), dst.wrapping_add(pages * 256));
            if rem > 0 {
                a.b(&[LDY_I, (rem - 1) as u8]);
                a.label(l1);
                a.b(&[LDA_IY, 0xfb, STA_IY, 0xfd, DEY, CPY_I, 0xff]);
                a.br(BNE, l1);
            }
            if pages > 0 {
                a.b(&[LDX_I, pages as u8]);
                a.label(l2);
                a.b(&[DEC_Z, 0xfc, DEC_Z, 0xfe, LDY_I, 0xff]);
                a.label(l3);
                a.b(&[LDA_IY, 0xfb, STA_IY, 0xfd, DEY, CPY_I, 0xff]);
                a.br(BNE, l3);
                a.b(&[DEX]);
                a.br(BNE, l2);
            }
        } else {
            // forwards: whole pages, then the rest
            set(&mut a, src, dst);
            if pages > 0 {
                a.b(&[LDX_I, pages as u8, LDY_I, 0]);
                a.label(l1);
                a.b(&[LDA_IY, 0xfb, STA_IY, 0xfd, INY]);
                a.br(BNE, l1);
                a.b(&[INC_Z, 0xfc, INC_Z, 0xfe, DEX]);
                a.br(BNE, l1);
            }
            if rem > 0 {
                a.b(&[LDY_I, 0]);
                a.label(l4);
                a.b(&[LDA_IY, 0xfb, STA_IY, 0xfd, INY, CPY_I, rem as u8]);
                a.br(BNE, l4);
            }
        }
        let _ = l4;
    }
    while a.code.len() + 3 < pad_to {
        a.b(&[0xea]);
    }
    a.abs(JMP, entry);
    a.finish()
}

/// Make the PRG. Fails if the snapshot's RAM has no stretch of one repeated
/// byte big enough for the restore code, or if it doesn't compress enough to
/// load below $D000.
pub fn build(m: &C64) -> Result<PrgInfo, String> {
    let mut warnings = Vec::new();
    if let Some(d) = m.sys.drive.as_ref() {
        if d.hw.motor {
            warnings.push("the drive was busy (motor on): a load in progress won't carry on".to_string());
        }
    }
    if crate::openroms::is_open("kernal", &m.sys.kernal[..]) {
        warnings.push("taken on the built-in Open ROMs: if the program was in the KERNAL or BASIC, or returns there, it carries on only on a machine with the same ROMs; to hand it out, take it on Commodore's".to_string());
    }
    if m.sys.cart.is_some() {
        warnings.push("a cartridge is attached: the PRG holds RAM and chips only, not the cartridge".to_string());
    }
    let mut mem = [0u8; 0x10000];
    mem.copy_from_slice(&m.sys.ram[..]);
    let debug = std::env::var("VERA64_DEBUG").is_ok();
    // The stream ends at $FFFF; unpacking writes upwards from $0002 and must stay
    // below what it hasn't read yet, so the last `margin` bytes of RAM are kept
    // in the restore code instead and copied up at the end.
    let base_need = layout(m, 0x1000, 0x1000, (&[0u8; 128], 0), (0xff00, &[]))?.0.len();
    let mut margin: u32 = 64;
    let mut last_err = String::from("couldn't lay the compressed RAM out safely");
    for _ in 0..12 {
        let e = 0x10000 - margin;
        let need = base_need + margin as usize + 16 * (margin as usize / 255 + 1);
        // stretches that repeat with a short period (one byte, or a pattern like
        // the power-on $00/$FF blocks) in always-RAM areas: the code runs there
        // and the stretch is regenerated afterwards
        let mut runs: Vec<(u32, u32, usize)> = Vec::new();
        for k in [1usize, 2, 4, 8, 16, 32, 64, 128] {
            for (lo, hi) in [(0x0a00u32, 0xa000u32), (0xc000, 0xd000)] {
                let mut a = lo;
                while a + (k as u32) < hi {
                    let mut b = a + k as u32;
                    while b < hi && mem[b as usize] == mem[(b - k as u32) as usize] {
                        b += 1;
                    }
                    if b - a >= (need + k) as u32 + 8 {
                        runs.push((a, b, k));
                    }
                    a = if b > a + k as u32 { b } else { a + 1 };
                }
            }
            if !runs.is_empty() {
                break; // the shortest period that works leaves the fewest bytes behind
            }
        }
        runs.sort_by_key(|r| std::cmp::Reverse(r.1 - r.0));
        if runs.is_empty() {
            return Err(format!("no stretch of {} bytes of a repeating pattern in RAM ($0A00-$9FFF, $C000-$CFFF) for the restore code", need + 8));
        }
        let mut retry = false;
        for &(rs, re, k) in runs.iter().take(6) {
            let top: Vec<u8> = mem[e as usize..].to_vec();
            let seed: Vec<u8> = mem[rs as usize..rs as usize + k].to_vec();
            let probe = layout(m, 0x1000, 0x1000, (&seed, 0), (e as u16, &top))?.0.len();
            let code_at = (re - probe as u32) as u16;
            let phase = (code_at as u32 - rs) as usize % k;
            let fill = (&seed[..], phase);
            let code_end = re;
            let mut segs = vec![(0x0002u32, 0x0800u32)];
            if code_at as u32 > 0x0800 {
                segs.push((0x0800u32, code_at as u32));
            }
            segs.push((code_end, e));
            let p = pack(&mem, &segs);
            let len = p.bytes.len() as u32;
            let s = 0x10000 - len;
            let mut worst: i64 = i64::MIN;
            for &(off, out_end) in &p.marks {
                if out_end > 0x0800 {
                    worst = worst.max(out_end as i64 - (s as i64 + off as i64));
                }
            }
            if debug {
                eprintln!("code ${:04X}-${:04X} period {} margin {} packed {} stream ${:04X} worst {}", code_at, code_end, k, margin, len, s, worst);
            }
            if worst > 0 {
                margin += worst as u32 + 8;
                retry = true;
                break;
            }
            if code_end > s {
                last_err = format!("the restore code's stretch ${:04X} overlaps the compressed RAM at ${:04X}", code_at, s);
                continue;
            }
            let (code, tail_at) = layout(m, code_at, s as u16, fill, (e as u16, &top))?;
            let mut color = [0u8; 0x400];
            color.copy_from_slice(&m.sys.color[..]);
            let dummy = stub(&color, &[(1, 2, 300), (1, 2, 300)], 0, 0, 0)?;
            let st = 0x0801 + dummy.len() as u32;
            let code_src = st;
            let color_src = code_src + code.len() as u32;
            let stream_src = color_src + 0x400;
            let prg_end = stream_src + len;
            if prg_end > 0xd000 {
                return Err(format!("the PRG would end at ${:04X}, past $CFFF: RAM doesn't compress enough", prg_end));
            }
            if (code_at as u32) < st {
                last_err = "the free stretch overlaps the loader stub".into();
                continue;
            }
            if s < color_src + 0x400 {
                last_err = "the compressed RAM would land on the colour RAM copy".into();
                continue;
            }
            // the stream moves up first (its new place is above everything), then the code
            let moves = [(stream_src as u16, s as u16, len), (code_src as u16, code_at, code.len() as u32)];
            // the code's destination must not cover the stream's source before that moved: it moves after, fine;
            // but it must not cover its own source in a way the copy direction can't handle: memmove handles it
            let st_code = stub(&color, &moves, code_at, color_src as u16, dummy.len())?;
            if st_code.len() != dummy.len() {
                return Err("loader stub size changed".into());
            }
            let mut prg = vec![0x01, 0x08];
            prg.extend_from_slice(&st_code);
            prg.extend_from_slice(&code);
            prg.extend_from_slice(&color);
            prg.extend_from_slice(&p.bytes);
            return Ok(PrgInfo { prg, code_at: code_at.wrapping_add(tail_at as u16), code_left: code.len() - tail_at, packed: len as usize, warnings });
        }
        if !retry {
            break;
        }
    }
    Err(last_err)
}
