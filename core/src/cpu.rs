//! Cycle-exact MOS 6510 core.
//!
//! Every call to `Bus::read`/`Bus::write` is exactly one bus cycle, in the
//! order the real chip performs them (dummy reads and RMW double writes
//! included). The bus advances the rest of the machine by one cycle per call
//! and stalls reads while the VIC-II holds BA low, so timing falls out of the
//! access sequence itself. Behaviour follows VICE's 6510core.c.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE (6510core.c and friends), Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

pub const FLAG_C: u8 = 0x01;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_I: u8 = 0x04;
pub const FLAG_D: u8 = 0x08;
pub const FLAG_B: u8 = 0x10;
pub const FLAG_U: u8 = 0x20;
pub const FLAG_V: u8 = 0x40;
pub const FLAG_N: u8 = 0x80;

/// What the CPU needs from the machine around it.
pub trait Bus {
    /// One read cycle (stalls first if BA is low).
    fn read(&mut self, addr: u16) -> u8;
    /// One write cycle (never stalls).
    fn write(&mut self, addr: u16, val: u8);
    /// The first (unmodified) write of a read-modify-write instruction.
    fn write_dummy(&mut self, addr: u16, val: u8) {
        self.write(addr, val)
    }
    /// Read cycle for the opcode fetch (same as `read`, but lets the bus
    /// mark it as an instruction start for debugging).
    fn fetch_opcode(&mut self, addr: u16) -> u8 {
        self.read(addr)
    }
    /// x64sc's reg_pc has moved on to `pc` (INC_PC before a store, an RMW's
    /// writes, or JSR's pushes). Only the VIC-II's FLI-bug colour fetch cares.
    fn pc_moved(&mut self, _pc: u16) {}
    /// An IRQ is pending and has been seen for long enough (VICE delay
    /// rules); `extra` adds cycles (1 after a taken branch without page cross).
    fn irq_ready(&self, extra: u64) -> bool;
    /// Were cycles stolen during this CLI's dummy read? (x64sc then takes a pending
    /// IRQ straight after the CLI, without the usual one-instruction delay.) Clears the flag.
    fn take_cli_steal(&mut self) -> bool {
        false
    }
    /// An NMI edge is pending and has been seen for long enough.
    fn nmi_ready(&self, extra: u64) -> bool;
    /// An NMI is pending in time to take over the vector of a running
    /// IRQ/BRK sequence.
    fn nmi_hijack(&self) -> bool;
    /// Acknowledge the latched NMI edge.
    fn nmi_ack(&mut self);
    /// A read cycle that also says whether it waited for DMA first (x64sc's
    /// check_ba_low reads: SHA/SHX/SHY/SHS's dummy read, ANE's operand).
    fn read_stall(&mut self, addr: u16) -> (u8, bool) {
        (self.read(addr), false)
    }
    /// 1541 SO pin: the CPU looks at V (BVC/BVS/PHP). Return true to set V.
    fn so_poll(&mut self) -> bool {
        false
    }
    /// 1541 SO pin: an instruction cleared V (consumes a pending edge).
    fn so_cleared(&mut self) {}
    /// 1541: hardware set V directly (byte ready while enabling/stopping).
    fn take_overflow(&mut self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Instruction,
    Irq,
    Nmi,
    Jam,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Cpu {
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
    /// Value of the I flag as seen by the interrupt poll at the end of the
    /// last instruction (CLI/SEI/PLP change I after the poll).
    poll_i: bool,
    /// The last instruction was a taken branch without page crossing, which
    /// delays the interrupt poll by one cycle.
    branch_delay: bool,
    /// The last instruction was BRK or an interrupt: the next instruction
    /// always runs before another interrupt.
    no_poll: bool,
    pub jammed: bool,
    /// Address of the instruction now starting (for traces).
    pub last_pc: u16,
    pub last_opcode: u8,
    /// set when an instruction clears V (for the 1541 SO hook)
    v_cleared: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Cpu {
            pc: 0,
            a: 0,
            x: 0,
            y: 0,
            sp: 0,
            p: FLAG_U | FLAG_I,
            poll_i: true,
            branch_delay: false,
            no_poll: true,
            jammed: false,
            last_pc: 0,
            last_opcode: 0,
            v_cleared: false,
        }
    }
}

#[inline]
fn lo(a: u16) -> u8 {
    a as u8
}
#[inline]
fn hi(a: u16) -> u8 {
    (a >> 8) as u8
}
#[inline]
fn mk(l: u8, h: u8) -> u16 {
    l as u16 | (h as u16) << 8
}

/// Base cycle count per opcode (for disassembly/trace only; real timing comes
/// from the bus accesses).
pub const OPLEN: [u8; 256] = {
    let mut t = [1u8; 256];
    let mut i = 0;
    while i < 256 {
        let m = MODE[i];
        t[i] = match m {
            M_IMP | M_ACC => 1,
            M_IMM | M_ZP | M_ZPX | M_ZPY | M_IZX | M_IZY | M_REL => 2,
            _ => 3,
        };
        i += 1;
    }
    t
};

pub const M_IMP: u8 = 0;
pub const M_ACC: u8 = 1;
pub const M_IMM: u8 = 2;
pub const M_ZP: u8 = 3;
pub const M_ZPX: u8 = 4;
pub const M_ZPY: u8 = 5;
pub const M_ABS: u8 = 6;
pub const M_ABX: u8 = 7;
pub const M_ABY: u8 = 8;
pub const M_IND: u8 = 9;
pub const M_IZX: u8 = 10;
pub const M_IZY: u8 = 11;
pub const M_REL: u8 = 12;

#[rustfmt::skip]
pub const MNEMONIC: [&str; 256] = [
"BRK","ORA","JAM","SLO","NOOP","ORA","ASL","SLO","PHP","ORA","ASL","ANC","NOOP","ORA","ASL","SLO",
"BPL","ORA","JAM","SLO","NOOP","ORA","ASL","SLO","CLC","ORA","NOOP","SLO","NOOP","ORA","ASL","SLO",
"JSR","AND","JAM","RLA","BIT","AND","ROL","RLA","PLP","AND","ROL","ANC","BIT","AND","ROL","RLA",
"BMI","AND","JAM","RLA","NOOP","AND","ROL","RLA","SEC","AND","NOOP","RLA","NOOP","AND","ROL","RLA",
"RTI","EOR","JAM","SRE","NOOP","EOR","LSR","SRE","PHA","EOR","LSR","ASR","JMP","EOR","LSR","SRE",
"BVC","EOR","JAM","SRE","NOOP","EOR","LSR","SRE","CLI","EOR","NOOP","SRE","NOOP","EOR","LSR","SRE",
"RTS","ADC","JAM","RRA","NOOP","ADC","ROR","RRA","PLA","ADC","ROR","ARR","JMP","ADC","ROR","RRA",
"BVS","ADC","JAM","RRA","NOOP","ADC","ROR","RRA","SEI","ADC","NOOP","RRA","NOOP","ADC","ROR","RRA",
"NOOP","STA","NOOP","SAX","STY","STA","STX","SAX","DEY","NOOP","TXA","ANE","STY","STA","STX","SAX",
"BCC","STA","JAM","SHA","STY","STA","STX","SAX","TYA","STA","TXS","SHS","SHY","STA","SHX","SHA",
"LDY","LDA","LDX","LAX","LDY","LDA","LDX","LAX","TAY","LDA","TAX","LXA","LDY","LDA","LDX","LAX",
"BCS","LDA","JAM","LAX","LDY","LDA","LDX","LAX","CLV","LDA","TSX","LAS","LDY","LDA","LDX","LAX",
"CPY","CMP","NOOP","DCP","CPY","CMP","DEC","DCP","INY","CMP","DEX","SBX","CPY","CMP","DEC","DCP",
"BNE","CMP","JAM","DCP","NOOP","CMP","DEC","DCP","CLD","CMP","NOOP","DCP","NOOP","CMP","DEC","DCP",
"CPX","SBC","NOOP","ISB","CPX","SBC","INC","ISB","INX","SBC","NOP","USBC","CPX","SBC","INC","ISB",
"BEQ","SBC","JAM","ISB","NOOP","SBC","INC","ISB","SED","SBC","NOOP","ISB","NOOP","SBC","INC","ISB",
];

#[rustfmt::skip]
pub const MODE: [u8; 256] = {
    const I: u8 = M_IMP; const A: u8 = M_ACC; const H: u8 = M_IMM; const Z: u8 = M_ZP;
    const ZX: u8 = M_ZPX; const ZY: u8 = M_ZPY; const B: u8 = M_ABS; const BX: u8 = M_ABX;
    const BY: u8 = M_ABY; const N: u8 = M_IND; const IX: u8 = M_IZX; const IY: u8 = M_IZY; const R: u8 = M_REL;
    [
    I,IX,I,IX,Z,Z,Z,Z,I,H,A,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZX,ZX,I,BY,I,BY,BX,BX,BX,BX,
    B,IX,I,IX,Z,Z,Z,Z,I,H,A,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZX,ZX,I,BY,I,BY,BX,BX,BX,BX,
    I,IX,I,IX,Z,Z,Z,Z,I,H,A,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZX,ZX,I,BY,I,BY,BX,BX,BX,BX,
    I,IX,I,IX,Z,Z,Z,Z,I,H,A,H,N,B,B,B,  R,IY,I,IY,ZX,ZX,ZX,ZX,I,BY,I,BY,BX,BX,BX,BX,
    H,IX,H,IX,Z,Z,Z,Z,I,H,I,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZY,ZY,I,BY,I,BY,BX,BX,BY,BY,
    H,IX,H,IX,Z,Z,Z,Z,I,H,I,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZY,ZY,I,BY,I,BY,BX,BX,BY,BY,
    H,IX,H,IX,Z,Z,Z,Z,I,H,I,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZX,ZX,I,BY,I,BY,BX,BX,BX,BX,
    H,IX,H,IX,Z,Z,Z,Z,I,H,I,H,B,B,B,B,  R,IY,I,IY,ZX,ZX,ZX,ZX,I,BY,I,BY,BX,BX,BX,BX,
    ]
};

// Operation kinds for the generic addressing-mode executors.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
enum Rd {
    Lda, Ldx, Ldy, Lax, Ora, And, Eor, Adc, Sbc, Cmp, Cpx, Cpy, Bit, Nop, Las,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
enum Rmw {
    Asl, Lsr, Rol, Ror, Inc, Dec, Slo, Rla, Sre, Rra, Dcp, Isb,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
enum Wr {
    Sta, Stx, Sty, Sax,
}

impl Cpu {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    fn set_nz(&mut self, v: u8) {
        self.p = (self.p & !(FLAG_N | FLAG_Z)) | (v & FLAG_N) | if v == 0 { FLAG_Z } else { 0 };
    }
    #[inline]
    fn flag(&self, f: u8) -> bool {
        self.p & f != 0
    }
    #[inline]
    fn set_flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f
        } else {
            if f == FLAG_V {
                self.v_cleared = true;
            }
            self.p &= !f
        }
    }

    /// Skip the interrupt poll before the next instruction (after reset).
    pub fn set_no_poll(&mut self) {
        self.no_poll = true;
    }

    /// Power-on/reset sequence: 7 cycles ending with the reset vector load.
    pub fn reset<B: Bus>(&mut self, bus: &mut B) {
        // Six bus cycles before the first opcode fetch, as in VICE: a PC
        // read, three stack reads, then the vector. (VICE leaves S alone.)
        bus.read(self.pc);
        bus.read(0x100 | self.sp as u16);
        bus.read(0x100 | self.sp.wrapping_sub(1) as u16);
        bus.read(0x100 | self.sp.wrapping_sub(2) as u16);
        self.p |= FLAG_I;
        let l = bus.read(0xfffc);
        let h = bus.read(0xfffd);
        self.pc = mk(l, h);
        self.poll_i = true;
        self.no_poll = true;
        self.branch_delay = false;
        self.jammed = false;
    }

    /// Run one instruction, or one interrupt entry sequence.
    pub fn step<B: Bus>(&mut self, bus: &mut B) -> Event {
        if self.jammed {
            // A jammed 6510 keeps the bus busy with $FF reads.
            bus.read(0xffff);
            return Event::Jam;
        }
        // Interrupt poll: the sample taken in the penultimate cycle of the
        // previous instruction (one cycle earlier after a taken branch that
        // did not cross a page).
        if !self.no_poll {
            let extra = self.branch_delay as u64;
            if bus.nmi_ready(extra) {
                self.interrupt(bus, true);
                return Event::Nmi;
            }
            if !self.poll_i && bus.irq_ready(extra) {
                self.interrupt(bus, false);
                return Event::Irq;
            }
        }
        self.no_poll = false;
        self.branch_delay = false;
        self.last_pc = self.pc;
        let op = bus.fetch_opcode(self.pc);
        self.last_opcode = op;
        self.pc = self.pc.wrapping_add(1);
        self.v_cleared = false;
        self.execute(bus, op);
        // VICE's drive core rotates the disk on every LOCAL_SET_OVERFLOW(0):
        // ADC, SBC, ARR, BIT and CLV (not PLP/RTI)
        if self.v_cleared {
            bus.so_cleared();
        }
        if bus.take_overflow() {
            self.p |= FLAG_V;
        }
        if !matches!(op, 0x58 | 0x78 | 0x28) {
            self.poll_i = self.flag(FLAG_I);
        }
        if self.jammed {
            Event::Jam
        } else {
            Event::Instruction
        }
    }

    fn interrupt<B: Bus>(&mut self, bus: &mut B, nmi: bool) {
        self.last_pc = self.pc;
        bus.read(self.pc);
        bus.read(self.pc);
        bus.write(0x100 | self.sp as u16, hi(self.pc));
        self.sp = self.sp.wrapping_sub(1);
        bus.write(0x100 | self.sp as u16, lo(self.pc));
        self.sp = self.sp.wrapping_sub(1);
        bus.write(0x100 | self.sp as u16, (self.p & !FLAG_B) | FLAG_U);
        self.sp = self.sp.wrapping_sub(1);
        self.p |= FLAG_I;
        // An NMI arriving during the IRQ sequence takes over the vector.
        let vec = if nmi || bus.nmi_hijack() {
            bus.nmi_ack();
            0xfffa
        } else {
            0xfffe
        };
        let l = bus.read(vec);
        let h = bus.read(vec + 1);
        self.pc = mk(l, h);
        self.poll_i = true;
        self.no_poll = true;
    }

    // --- operand fetch helpers -------------------------------------------

    #[inline]
    fn fetch<B: Bus>(&mut self, bus: &mut B) -> u8 {
        let v = bus.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    #[inline]
    fn push<B: Bus>(&mut self, bus: &mut B, v: u8) {
        bus.write(0x100 | self.sp as u16, v);
        self.sp = self.sp.wrapping_sub(1);
    }
    #[inline]
    fn pull<B: Bus>(&mut self, bus: &mut B) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        bus.read(0x100 | self.sp as u16)
    }

    /// Effective address for read-type ops; does the page-cross dummy read
    /// only when needed. Returns address (for Imm: none).
    fn ea_read<B: Bus>(&mut self, bus: &mut B, mode: u8) -> u16 {
        match mode {
            M_ZP => self.fetch(bus) as u16,
            M_ZPX | M_ZPY => {
                let z = self.fetch(bus);
                bus.read(z as u16);
                let r = if mode == M_ZPX { self.x } else { self.y };
                z.wrapping_add(r) as u16
            }
            M_ABS => {
                let l = self.fetch(bus);
                let h = self.fetch(bus);
                mk(l, h)
            }
            M_ABX | M_ABY => {
                let l = self.fetch(bus);
                let h = self.fetch(bus);
                let r = if mode == M_ABX { self.x } else { self.y };
                let (nl, c) = l.overflowing_add(r);
                if c {
                    bus.read(mk(nl, h));
                    mk(nl, h.wrapping_add(1))
                } else {
                    mk(nl, h)
                }
            }
            M_IZX => {
                let z = self.fetch(bus);
                bus.read(z as u16);
                let z = z.wrapping_add(self.x);
                let l = bus.read(z as u16);
                let h = bus.read(z.wrapping_add(1) as u16);
                mk(l, h)
            }
            M_IZY => {
                let z = self.fetch(bus);
                let l = bus.read(z as u16);
                let h = bus.read(z.wrapping_add(1) as u16);
                let (nl, c) = l.overflowing_add(self.y);
                if c {
                    bus.read(mk(nl, h));
                    mk(nl, h.wrapping_add(1))
                } else {
                    mk(nl, h)
                }
            }
            _ => unreachable!(),
        }
    }

    /// Effective address for write/RMW ops: indexed modes always do the
    /// dummy read at the uncorrected address. Also returns the base high
    /// byte (needed by SHA/SHX/SHY/SHS) and whether a page was crossed.
    fn ea_write<B: Bus>(&mut self, bus: &mut B, mode: u8) -> (u16, u8, bool) {
        match mode {
            M_ZP | M_ZPX | M_ZPY | M_IZX | M_ABS => {
                let a = self.ea_read(bus, mode);
                (a, hi(a), false)
            }
            M_ABX | M_ABY => {
                let l = self.fetch(bus);
                let h = self.fetch(bus);
                let r = if mode == M_ABX { self.x } else { self.y };
                let (nl, c) = l.overflowing_add(r);
                bus.read(mk(nl, h));
                (mk(nl, if c { h.wrapping_add(1) } else { h }), h, c)
            }
            M_IZY => {
                let z = self.fetch(bus);
                let l = bus.read(z as u16);
                let h = bus.read(z.wrapping_add(1) as u16);
                let (nl, c) = l.overflowing_add(self.y);
                bus.read(mk(nl, h));
                (mk(nl, if c { h.wrapping_add(1) } else { h }), h, c)
            }
            _ => unreachable!(),
        }
    }

    /// ea_write for SHA/SHX/SHY/SHS: also whether the dummy read before the
    /// write waited for DMA (x64sc LOAD_CHECK_BA_LOW).
    fn ea_sh<B: Bus>(&mut self, bus: &mut B, mode: u8) -> (u16, u8, bool, bool) {
        let (l, h, r) = match mode {
            M_ABX | M_ABY => {
                let l = self.fetch(bus);
                let h = self.fetch(bus);
                (l, h, if mode == M_ABX { self.x } else { self.y })
            }
            M_IZY => {
                let z = self.fetch(bus);
                let l = bus.read(z as u16);
                let h = bus.read(z.wrapping_add(1) as u16);
                (l, h, self.y)
            }
            _ => unreachable!(),
        };
        let (nl, c) = l.overflowing_add(r);
        let (_, stolen) = bus.read_stall(mk(nl, h));
        (mk(nl, if c { h.wrapping_add(1) } else { h }), h, c, stolen)
    }

    // --- ALU ---------------------------------------------------------------

    fn adc(&mut self, v: u8) {
        let a = self.a as u32;
        let s = v as u32;
        let c = (self.p & FLAG_C) as u32;
        if self.flag(FLAG_D) {
            let mut t = (a & 0xf) + (s & 0xf) + c;
            if t > 0x9 {
                t += 6;
            }
            if t <= 0x0f {
                t = (t & 0xf) + (a & 0xf0) + (s & 0xf0);
            } else {
                t = (t & 0xf) + (a & 0xf0) + (s & 0xf0) + 0x10;
            }
            self.set_flag(FLAG_Z, (a + s + c) & 0xff == 0);
            self.set_flag(FLAG_N, t & 0x80 != 0);
            self.set_flag(FLAG_V, ((a ^ t) & 0x80) != 0 && ((a ^ s) & 0x80) == 0);
            if (t & 0x1f0) > 0x90 {
                t += 0x60;
            }
            self.set_flag(FLAG_C, (t & 0xff0) > 0xf0);
            self.a = t as u8;
        } else {
            let t = a + s + c;
            self.set_flag(FLAG_C, t > 0xff);
            self.set_flag(FLAG_V, ((a ^ s) & 0x80) == 0 && ((a ^ t) & 0x80) != 0);
            self.a = t as u8;
            self.set_nz(self.a);
        }
    }

    fn sbc(&mut self, v: u8) {
        let a = self.a as u32;
        let s = v as u32;
        let borrow = if self.flag(FLAG_C) { 0 } else { 1 };
        let t = a.wrapping_sub(s).wrapping_sub(borrow);
        if self.flag(FLAG_D) {
            let mut ta = (a & 0xf).wrapping_sub(s & 0xf).wrapping_sub(borrow);
            if ta & 0x10 != 0 {
                ta = (ta.wrapping_sub(6) & 0xf) | ((a & 0xf0).wrapping_sub(s & 0xf0).wrapping_sub(0x10));
            } else {
                ta = (ta & 0xf) | ((a & 0xf0).wrapping_sub(s & 0xf0));
            }
            if ta & 0x100 != 0 {
                ta = ta.wrapping_sub(0x60);
            }
            self.set_flag(FLAG_C, t < 0x100);
            self.set_nz(t as u8);
            self.set_flag(FLAG_V, ((a ^ t) & 0x80) != 0 && ((a ^ s) & 0x80) != 0);
            self.a = ta as u8;
        } else {
            self.set_nz(t as u8);
            self.set_flag(FLAG_C, t < 0x100);
            self.set_flag(FLAG_V, ((a ^ t) & 0x80) != 0 && ((a ^ s) & 0x80) != 0);
            self.a = t as u8;
        }
    }

    fn compare(&mut self, r: u8, v: u8) {
        let t = r.wrapping_sub(v);
        self.set_flag(FLAG_C, r >= v);
        self.set_nz(t);
    }

    fn do_read(&mut self, op: Rd, v: u8) {
        match op {
            Rd::Lda => {
                self.a = v;
                self.set_nz(v)
            }
            Rd::Ldx => {
                self.x = v;
                self.set_nz(v)
            }
            Rd::Ldy => {
                self.y = v;
                self.set_nz(v)
            }
            Rd::Lax => {
                self.a = v;
                self.x = v;
                self.set_nz(v)
            }
            Rd::Ora => {
                self.a |= v;
                self.set_nz(self.a)
            }
            Rd::And => {
                self.a &= v;
                self.set_nz(self.a)
            }
            Rd::Eor => {
                self.a ^= v;
                self.set_nz(self.a)
            }
            Rd::Adc => self.adc(v),
            Rd::Sbc => self.sbc(v),
            Rd::Cmp => self.compare(self.a, v),
            Rd::Cpx => self.compare(self.x, v),
            Rd::Cpy => self.compare(self.y, v),
            Rd::Bit => {
                self.p = (self.p & !(FLAG_N | FLAG_V | FLAG_Z))
                    | (v & (FLAG_N | FLAG_V))
                    | if v & self.a == 0 { FLAG_Z } else { 0 };
                if v & FLAG_V == 0 {
                    self.v_cleared = true;
                }
            }
            Rd::Nop => {}
            Rd::Las => {
                let t = v & self.sp;
                self.a = t;
                self.x = t;
                self.sp = t;
                self.set_nz(t);
            }
        }
    }

    fn do_rmw(&mut self, op: Rmw, v: u8) -> u8 {
        match op {
            Rmw::Asl => {
                self.set_flag(FLAG_C, v & 0x80 != 0);
                let r = v << 1;
                self.set_nz(r);
                r
            }
            Rmw::Lsr => {
                self.set_flag(FLAG_C, v & 1 != 0);
                let r = v >> 1;
                self.set_nz(r);
                r
            }
            Rmw::Rol => {
                let c = self.p & FLAG_C;
                self.set_flag(FLAG_C, v & 0x80 != 0);
                let r = (v << 1) | c;
                self.set_nz(r);
                r
            }
            Rmw::Ror => {
                let c = (self.p & FLAG_C) << 7;
                self.set_flag(FLAG_C, v & 1 != 0);
                let r = (v >> 1) | c;
                self.set_nz(r);
                r
            }
            Rmw::Inc => {
                let r = v.wrapping_add(1);
                self.set_nz(r);
                r
            }
            Rmw::Dec => {
                let r = v.wrapping_sub(1);
                self.set_nz(r);
                r
            }
            Rmw::Slo => {
                self.set_flag(FLAG_C, v & 0x80 != 0);
                let r = v << 1;
                self.a |= r;
                self.set_nz(self.a);
                r
            }
            Rmw::Rla => {
                let c = self.p & FLAG_C;
                self.set_flag(FLAG_C, v & 0x80 != 0);
                let r = (v << 1) | c;
                self.a &= r;
                self.set_nz(self.a);
                r
            }
            Rmw::Sre => {
                self.set_flag(FLAG_C, v & 1 != 0);
                let r = v >> 1;
                self.a ^= r;
                self.set_nz(self.a);
                r
            }
            Rmw::Rra => {
                let c = (self.p & FLAG_C) << 7;
                self.set_flag(FLAG_C, v & 1 != 0);
                let r = (v >> 1) | c;
                self.adc(r);
                r
            }
            Rmw::Dcp => {
                let r = v.wrapping_sub(1);
                self.compare(self.a, r);
                r
            }
            Rmw::Isb => {
                let r = v.wrapping_add(1);
                self.sbc(r);
                r
            }
        }
    }

    // --- generic executors ---------------------------------------------------

    fn op_read<B: Bus>(&mut self, bus: &mut B, mode: u8, op: Rd) {
        let v = if mode == M_IMM {
            self.fetch(bus)
        } else {
            let a = self.ea_read(bus, mode);
            bus.read(a)
        };
        self.do_read(op, v);
    }

    fn op_rmw<B: Bus>(&mut self, bus: &mut B, mode: u8, op: Rmw) {
        if mode == M_ACC {
            bus.read(self.pc);
            let a = self.a;
            self.a = self.do_rmw(op, a);
            if matches!(op, Rmw::Slo | Rmw::Rla | Rmw::Sre | Rmw::Rra | Rmw::Dcp | Rmw::Isb) {
                unreachable!()
            }
            return;
        }
        let (a, _, _) = self.ea_write(bus, mode);
        let v = bus.read(a);
        bus.pc_moved(self.pc);
        bus.write_dummy(a, v);
        let r = self.do_rmw(op, v);
        bus.write(a, r);
    }

    fn op_write<B: Bus>(&mut self, bus: &mut B, mode: u8, op: Wr) {
        let (a, _, _) = self.ea_write(bus, mode);
        let v = match op {
            Wr::Sta => self.a,
            Wr::Stx => self.x,
            Wr::Sty => self.y,
            Wr::Sax => self.a & self.x,
        };
        bus.pc_moved(self.pc);
        bus.write(a, v);
    }

    /// SHA/SHX/SHY/SHS: store reg & (H+1); on page cross the high byte of the
    /// address becomes the stored value. If BA went low during the cycles
    /// before the write, the &(H+1) term drops out (VICE behaviour).
    fn op_sh<B: Bus>(&mut self, bus: &mut B, mode: u8, reg: u8) {
        let (a, h, crossed, stolen) = self.ea_sh(bus, mode);
        // x64sc SET_ABS_SH_I: a steal on the dummy read drops the &(H+1) from
        // the value, but a page cross still takes reg&(H+1) as the high byte.
        let t = reg & h.wrapping_add(1);
        let v = if stolen { reg } else { t };
        let addr = if crossed { mk(lo(a), t) } else { a };
        bus.pc_moved(self.pc);
        bus.write(addr, v);
    }

    fn branch<B: Bus>(&mut self, bus: &mut B, cond: bool) {
        let off = self.fetch(bus) as i8;
        if !cond {
            return;
        }
        bus.read(self.pc);
        let target = self.pc.wrapping_add(off as i16 as u16);
        if hi(target) != hi(self.pc) {
            bus.read(mk(lo(target), hi(self.pc)));
        } else {
            self.branch_delay = true;
        }
        self.pc = target;
    }

    fn implied<B: Bus>(&mut self, bus: &mut B) {
        bus.read(self.pc);
    }

    fn execute<B: Bus>(&mut self, bus: &mut B, op: u8) {
        let mode = MODE[op as usize];
        match op {
            // --- loads / ALU reads
            0xa9 | 0xa5 | 0xb5 | 0xad | 0xbd | 0xb9 | 0xa1 | 0xb1 => self.op_read(bus, mode, Rd::Lda),
            0xa2 | 0xa6 | 0xb6 | 0xae | 0xbe => self.op_read(bus, mode, Rd::Ldx),
            0xa0 | 0xa4 | 0xb4 | 0xac | 0xbc => self.op_read(bus, mode, Rd::Ldy),
            0xa7 | 0xb7 | 0xaf | 0xbf | 0xa3 | 0xb3 => self.op_read(bus, mode, Rd::Lax),
            0x09 | 0x05 | 0x15 | 0x0d | 0x1d | 0x19 | 0x01 | 0x11 => self.op_read(bus, mode, Rd::Ora),
            0x29 | 0x25 | 0x35 | 0x2d | 0x3d | 0x39 | 0x21 | 0x31 => self.op_read(bus, mode, Rd::And),
            0x49 | 0x45 | 0x55 | 0x4d | 0x5d | 0x59 | 0x41 | 0x51 => self.op_read(bus, mode, Rd::Eor),
            0x69 | 0x65 | 0x75 | 0x6d | 0x7d | 0x79 | 0x61 | 0x71 => self.op_read(bus, mode, Rd::Adc),
            0xe9 | 0xe5 | 0xf5 | 0xed | 0xfd | 0xf9 | 0xe1 | 0xf1 | 0xeb => self.op_read(bus, mode, Rd::Sbc),
            0xc9 | 0xc5 | 0xd5 | 0xcd | 0xdd | 0xd9 | 0xc1 | 0xd1 => self.op_read(bus, mode, Rd::Cmp),
            0xe0 | 0xe4 | 0xec => self.op_read(bus, mode, Rd::Cpx),
            0xc0 | 0xc4 | 0xcc => self.op_read(bus, mode, Rd::Cpy),
            0x24 | 0x2c => self.op_read(bus, mode, Rd::Bit),
            0xbb => self.op_read(bus, mode, Rd::Las),
            // undocumented NOPs that read
            0x80 | 0x82 | 0x89 | 0xc2 | 0xe2 | 0x04 | 0x44 | 0x64 | 0x14 | 0x34 | 0x54 | 0x74 | 0xd4
            | 0xf4 | 0x0c | 0x1c | 0x3c | 0x5c | 0x7c | 0xdc | 0xfc => self.op_read(bus, mode, Rd::Nop),

            // --- stores
            0x85 | 0x95 | 0x8d | 0x9d | 0x99 | 0x81 | 0x91 => self.op_write(bus, mode, Wr::Sta),
            0x86 | 0x96 | 0x8e => self.op_write(bus, mode, Wr::Stx),
            0x84 | 0x94 | 0x8c => self.op_write(bus, mode, Wr::Sty),
            0x87 | 0x97 | 0x8f | 0x83 => self.op_write(bus, mode, Wr::Sax),

            // --- read-modify-write
            0x0a | 0x06 | 0x16 | 0x0e | 0x1e => self.op_rmw(bus, mode, Rmw::Asl),
            0x4a | 0x46 | 0x56 | 0x4e | 0x5e => self.op_rmw(bus, mode, Rmw::Lsr),
            0x2a | 0x26 | 0x36 | 0x2e | 0x3e => self.op_rmw(bus, mode, Rmw::Rol),
            0x6a | 0x66 | 0x76 | 0x6e | 0x7e => self.op_rmw(bus, mode, Rmw::Ror),
            0xe6 | 0xf6 | 0xee | 0xfe => self.op_rmw(bus, mode, Rmw::Inc),
            0xc6 | 0xd6 | 0xce | 0xde => self.op_rmw(bus, mode, Rmw::Dec),
            0x07 | 0x17 | 0x0f | 0x1f | 0x1b | 0x03 | 0x13 => self.op_rmw(bus, mode, Rmw::Slo),
            0x27 | 0x37 | 0x2f | 0x3f | 0x3b | 0x23 | 0x33 => self.op_rmw(bus, mode, Rmw::Rla),
            0x47 | 0x57 | 0x4f | 0x5f | 0x5b | 0x43 | 0x53 => self.op_rmw(bus, mode, Rmw::Sre),
            0x67 | 0x77 | 0x6f | 0x7f | 0x7b | 0x63 | 0x73 => self.op_rmw(bus, mode, Rmw::Rra),
            0xc7 | 0xd7 | 0xcf | 0xdf | 0xdb | 0xc3 | 0xd3 => self.op_rmw(bus, mode, Rmw::Dcp),
            0xe7 | 0xf7 | 0xef | 0xff | 0xfb | 0xe3 | 0xf3 => self.op_rmw(bus, mode, Rmw::Isb),

            // --- branches
            0x10 => self.branch(bus, !self.flag(FLAG_N)),
            0x30 => self.branch(bus, self.flag(FLAG_N)),
            0x50 => {
                if bus.so_poll() {
                    self.p |= FLAG_V;
                }
                self.branch(bus, !self.flag(FLAG_V))
            }
            0x70 => {
                if bus.so_poll() {
                    self.p |= FLAG_V;
                }
                self.branch(bus, self.flag(FLAG_V))
            }
            0x90 => self.branch(bus, !self.flag(FLAG_C)),
            0xb0 => self.branch(bus, self.flag(FLAG_C)),
            0xd0 => self.branch(bus, !self.flag(FLAG_Z)),
            0xf0 => self.branch(bus, self.flag(FLAG_Z)),

            // --- implied
            0x18 => { self.implied(bus); self.p &= !FLAG_C }
            0x38 => { self.implied(bus); self.p |= FLAG_C }
            0x58 => {
                self.implied(bus);
                // x64sc: cycles stolen during CLI's second read remove its usual delay
                self.poll_i = self.flag(FLAG_I) && !bus.take_cli_steal();
                self.p &= !FLAG_I
            }
            0x78 => { self.implied(bus); self.poll_i = self.flag(FLAG_I); self.p |= FLAG_I }
            0xb8 => { self.implied(bus); self.p &= !FLAG_V; self.v_cleared = true }
            0xd8 => { self.implied(bus); self.p &= !FLAG_D }
            0xf8 => { self.implied(bus); self.p |= FLAG_D }
            0xaa => { self.implied(bus); self.x = self.a; self.set_nz(self.x) }
            0xa8 => { self.implied(bus); self.y = self.a; self.set_nz(self.y) }
            0x8a => { self.implied(bus); self.a = self.x; self.set_nz(self.a) }
            0x98 => { self.implied(bus); self.a = self.y; self.set_nz(self.a) }
            0xba => { self.implied(bus); self.x = self.sp; self.set_nz(self.x) }
            0x9a => { self.implied(bus); self.sp = self.x }
            0xe8 => { self.implied(bus); self.x = self.x.wrapping_add(1); self.set_nz(self.x) }
            0xc8 => { self.implied(bus); self.y = self.y.wrapping_add(1); self.set_nz(self.y) }
            0xca => { self.implied(bus); self.x = self.x.wrapping_sub(1); self.set_nz(self.x) }
            0x88 => { self.implied(bus); self.y = self.y.wrapping_sub(1); self.set_nz(self.y) }
            0xea | 0x1a | 0x3a | 0x5a | 0x7a | 0xda | 0xfa => self.implied(bus),

            // --- stack
            0x48 => { self.implied(bus); let a = self.a; self.push(bus, a) }
            0x08 => {
                self.implied(bus);
                if bus.so_poll() {
                    self.p |= FLAG_V;
                }
                let p = self.p | FLAG_B | FLAG_U;
                self.push(bus, p)
            }
            0x68 => {
                self.implied(bus);
                bus.read(0x100 | self.sp as u16);
                self.a = self.pull(bus);
                self.set_nz(self.a)
            }
            0x28 => {
                self.implied(bus);
                bus.read(0x100 | self.sp as u16);
                self.poll_i = self.flag(FLAG_I);
                let v = self.pull(bus);
                self.p = v | FLAG_U | FLAG_B;
            }

            // --- jumps
            0x4c => {
                let l = self.fetch(bus);
                let h = bus.read(self.pc);
                self.pc = mk(l, h);
            }
            0x6c => {
                let l = self.fetch(bus);
                let h = self.fetch(bus);
                let pl = bus.read(mk(l, h));
                let ph = bus.read(mk(l.wrapping_add(1), h));
                self.pc = mk(pl, ph);
            }
            0x20 => {
                let l = self.fetch(bus);
                bus.read(0x100 | self.sp as u16);
                let pc = self.pc;
                bus.pc_moved(pc);
                self.push(bus, hi(pc));
                self.push(bus, lo(pc));
                let h = bus.read(self.pc);
                self.pc = mk(l, h);
            }
            0x60 => {
                self.implied(bus);
                bus.read(0x100 | self.sp as u16);
                let l = self.pull(bus);
                let h = self.pull(bus);
                self.pc = mk(l, h);
                bus.read(self.pc);
                self.pc = self.pc.wrapping_add(1);
            }
            0x40 => {
                self.implied(bus);
                bus.read(0x100 | self.sp as u16);
                let p = self.pull(bus);
                self.p = p | FLAG_U | FLAG_B;
                let l = self.pull(bus);
                let h = self.pull(bus);
                self.pc = mk(l, h);
            }
            0x00 => {
                self.fetch(bus);
                let pc = self.pc;
                bus.pc_moved(pc);
                self.push(bus, hi(pc));
                self.push(bus, lo(pc));
                let p = self.p | FLAG_B | FLAG_U;
                self.push(bus, p);
                self.p |= FLAG_I;
                let vec = if bus.nmi_hijack() { bus.nmi_ack(); 0xfffa } else { 0xfffe };
                let l = bus.read(vec);
                let h = bus.read(vec + 1);
                self.pc = mk(l, h);
                self.no_poll = true;
            }

            // --- undocumented immediates
            0x0b | 0x2b => {
                let v = self.fetch(bus);
                self.a &= v;
                self.set_nz(self.a);
                self.set_flag(FLAG_C, self.a & 0x80 != 0);
            }
            0x4b => {
                // ASR/ALR
                let v = self.fetch(bus);
                let t = self.a & v;
                self.set_flag(FLAG_C, t & 1 != 0);
                self.a = t >> 1;
                self.set_nz(self.a);
            }
            0x6b => {
                let v = self.fetch(bus);
                self.arr(v);
            }
            0x8b => {
                // ANE/XAA: x64sc's magic $EF, or $EE when the operand fetch
                // waited for DMA (the RDY cycle).
                let (v, stolen) = bus.read_stall(self.pc);
                self.pc = self.pc.wrapping_add(1);
                let magic = if stolen { 0xee } else { 0xef };
                self.a = (self.a | magic) & self.x & v;
                self.set_nz(self.a);
            }
            0xab => {
                // LXA
                let v = self.fetch(bus);
                let t = (self.a | 0xee) & v;
                self.a = t;
                self.x = t;
                self.set_nz(t);
            }
            0xcb => {
                // SBX/AXS
                let v = self.fetch(bus);
                let t = (self.a & self.x) as u16;
                let r = t.wrapping_sub(v as u16);
                self.set_flag(FLAG_C, r < 0x100);
                self.x = r as u8;
                self.set_nz(self.x);
            }

            // --- unstable stores
            0x93 | 0x9f => {
                let r = self.a & self.x;
                self.op_sh(bus, mode, r)
            }
            0x9e => {
                let r = self.x;
                self.op_sh(bus, M_ABY, r)
            }
            0x9c => {
                let r = self.y;
                self.op_sh(bus, M_ABX, r)
            }
            0x9b => {
                self.sp = self.a & self.x;
                let r = self.sp;
                self.op_sh(bus, M_ABY, r)
            }

            // --- JAM
            0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xb2 | 0xd2 | 0xf2 => {
                bus.read(self.pc);
                self.pc = self.pc.wrapping_sub(1);
                self.jammed = true;
            }
        }
    }

    fn arr(&mut self, v: u8) {
        let t = self.a & v;
        let c = self.flag(FLAG_C);
        if self.flag(FLAG_D) {
            let mut r = (t >> 1) | if c { 0x80 } else { 0 };
            self.set_flag(FLAG_N, c);
            self.set_flag(FLAG_Z, r == 0);
            self.set_flag(FLAG_V, (t ^ r) & 0x40 != 0);
            if (t & 0xf) as u16 + (t & 0x1) as u16 > 5 {
                r = (r & 0xf0) | (r.wrapping_add(6) & 0xf);
            }
            let cc = ((t as u16 + (t & 0x10) as u16) & 0x1f0) > 0x50;
            self.set_flag(FLAG_C, cc);
            if cc {
                r = r.wrapping_add(0x60);
            }
            self.a = r;
        } else {
            self.a = (t >> 1) | if c { 0x80 } else { 0 };
            self.set_nz(self.a);
            self.set_flag(FLAG_C, self.a & 0x40 != 0);
            self.set_flag(FLAG_V, ((self.a & 0x40) ^ ((self.a & 0x20) << 1)) != 0);
        }
    }
}

/// One-line disassembly of the instruction at `pc`, VICE monitor style.
pub fn disasm(peek: impl Fn(u16) -> u8, pc: u16) -> (String, String) {
    let op = peek(pc);
    let m = MODE[op as usize];
    let b1 = peek(pc.wrapping_add(1));
    let b2 = peek(pc.wrapping_add(2));
    let w = mk(b1, b2);
    let n = OPLEN[op as usize];
    let bytes = match n {
        1 => format!("{:02X}", op),
        2 => format!("{:02X} {:02X}", op, b1),
        _ => format!("{:02X} {:02X} {:02X}", op, b1, b2),
    };
    let mn = MNEMONIC[op as usize];
    let arg = match m {
        M_IMP => String::new(),
        M_ACC => String::new(),
        M_IMM => format!(" #${:02X}", b1),
        M_ZP => format!(" ${:02X}", b1),
        M_ZPX => format!(" ${:02X},X", b1),
        M_ZPY => format!(" ${:02X},Y", b1),
        M_ABS => format!(" ${:04X}", w),
        M_ABX => format!(" ${:04X},X", w),
        M_ABY => format!(" ${:04X},Y", w),
        M_IND => format!(" (${:04X})", w),
        M_IZX => format!(" (${:02X},X)", b1),
        M_IZY => format!(" (${:02X}),Y", b1),
        M_REL => format!(" ${:04X}", pc.wrapping_add(2).wrapping_add(b1 as i8 as i16 as u16)),
        _ => String::new(),
    };
    (bytes, format!("{}{}", mn, arg))
}
