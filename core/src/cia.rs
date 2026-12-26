//! MOS 6526 CIA, stepped once per cycle.
//!
//! The timer state machine and the interrupt (IFR) pipeline are ports of
//! VICE's ciatimer.h / ciacore.c. VICE evaluates them lazily with alarms;
//! here they are simply run every cycle, which gives the same results.
//!
//! Clock convention: `tick()` is called once per system cycle *after* the CPU
//! access of that cycle. It advances the timers to the next clock and runs
//! the IFR cycle for it, so a register access at clock `c` sees exactly the
//! state VICE computes for `rclk = c`.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE (ciacore.c, ciatimer.h), Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

// --- timer state bits (ciatimer.h) -----------------------------------------
const T_CR_START: u16 = 0x001;
const T_STEP: u16 = 0x004;
const T_CR_ONESHOT: u16 = 0x008;
const T_CR_FLOAD: u16 = 0x010;
const T_PHI2IN: u16 = 0x020;
const T_CR_MASK: u16 = 0x039;
const T_COUNT2: u16 = 0x002;
const T_COUNT3: u16 = 0x040;
const T_COUNT: u16 = 0x800;
const T_LOAD1: u16 = 0x080;
const T_ONESHOT0: u16 = 0x100;
const T_ONESHOT: u16 = 0x1000;
const T_LOAD: u16 = 0x200;
const T_OUT: u16 = 0x400;

fn timer_next_state(i: u16) -> u16 {
    let mut t = i & (T_CR_START | T_CR_ONESHOT | T_PHI2IN);
    if i & T_CR_START != 0 && i & T_PHI2IN != 0 {
        t |= T_COUNT2;
    }
    if i & T_COUNT2 != 0 || (i & T_STEP != 0 && i & T_CR_START != 0) {
        t |= T_COUNT3;
    }
    if i & T_COUNT3 != 0 {
        t |= T_COUNT;
    }
    if i & T_CR_FLOAD != 0 {
        t |= T_LOAD1;
    }
    if i & T_LOAD1 != 0 {
        t |= T_LOAD;
    }
    if i & T_CR_ONESHOT != 0 {
        t |= T_ONESHOT0;
    }
    if i & T_ONESHOT0 != 0 {
        t |= T_ONESHOT;
    }
    t
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Timer {
    pub cnt: u16,
    pub latch: u16,
    pub state: u16,
}

impl Timer {
    fn reset(&mut self) {
        self.cnt = 0xffff;
        self.latch = 0xffff;
        self.state = 0;
    }
    /// One clock step (the "inc" branch of ciat_update). Returns true on underflow.
    fn step(&mut self) -> bool {
        let mut t = self.state;
        if self.cnt != 0 && t & T_COUNT3 != 0 {
            self.cnt -= 1;
        }
        t = timer_next_state(t);
        let mut under = false;
        if self.cnt == 0 && t & T_COUNT3 != 0 {
            t |= T_LOAD | T_OUT;
            under = true;
        }
        if t & T_LOAD != 0 {
            self.cnt = self.latch;
            t &= !T_COUNT3;
        }
        if t & T_OUT != 0 && t & (T_ONESHOT | T_ONESHOT0) != 0 {
            t &= !(T_CR_START | T_COUNT2);
        }
        self.state = t;
        under
    }
    fn set_latch_hi(&mut self, b: u8) {
        self.latch = (self.latch & 0xff) | (b as u16) << 8;
        if self.state & T_LOAD != 0 || self.state & T_CR_START == 0 {
            self.cnt = self.latch;
        }
    }
    fn set_latch_lo(&mut self, b: u8) {
        self.latch = (self.latch & 0xff00) | b as u16;
        if self.state & T_LOAD != 0 {
            self.cnt = (self.cnt & 0xff00) | b as u16;
        }
    }
    fn set_ctrl(&mut self, b: u8) {
        self.state &= !T_CR_MASK;
        self.state |= (b as u16 & T_CR_MASK) ^ T_PHI2IN;
    }
    fn single_step(&mut self) {
        if self.state & T_CR_START != 0 {
            self.state |= T_STEP;
        }
    }
    fn running(&self) -> bool {
        self.state & T_CR_START != 0
    }
    fn underflow_now(&self) -> bool {
        self.state & T_OUT != 0
    }
}

// --- IFR pipeline bits (ciacore.c) -------------------------------------------
const IRQ_ACK1: u32 = 0x0001;
const IRQ_ACK0: u32 = 0x0002;
const IRQ_ACK_1: u32 = 0x0004;
const IRQ_ACK_2: u32 = 0x0008;
const IRQ_D7SET1: u32 = 0x0010;
const IRQ_D7SET0: u32 = 0x0020;
const IRQ_D7SET_1: u32 = 0x0040;
const IRQ_RAISE1: u32 = 0x0100;
const IRQ_RAISE0: u32 = 0x0200;
const IRQ_RAISE_1: u32 = 0x0400;
const IRQ_READ0: u32 = 0x1000;
const IRQ_READ1: u32 = 0x2000;
const IRQ_READ2: u32 = 0x4000;
const IRQ_CLEAR: u32 = IRQ_ACK_2 | IRQ_D7SET_1 | IRQ_RAISE_1 | IRQ_READ2;

const IM_TA: u8 = 0x01;
const IM_TB: u8 = 0x02;
const IM_TOD: u8 = 0x04;
#[allow(dead_code)]
const IM_SDR: u8 = 0x08;
const IM_FLG: u8 = 0x10;
const IM_SET: u8 = 0x80;
/// Internal-only flag for the 6526 timer B bug.
const IM_TBB: u16 = 0x100;

const PRA: usize = 0;
const PRB: usize = 1;
const DDRA: usize = 2;
const DDRB: usize = 3;
const TOD_TEN: usize = 8;
const TOD_SEC: usize = 9;
const TOD_MIN: usize = 10;
const TOD_HR: usize = 11;
const SDR: usize = 12;
const ICR: usize = 13;
const CRA: usize = 14;
const CRB: usize = 15;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CiaModel {
    /// Old 6526 (early C64s).
    Mos6526,
    /// 6526A / 8521 (VICE's default for both CIAs).
    Mos6526A,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Cia {
    #[serde(skip)]
    pub name: &'static str,
    pub model: CiaModel,
    pub regs: [u8; 16],
    pub ta: Timer,
    pub tb: Timer,
    /// IRQ flags (bit 7 = interrupt occurred); bit 8 = TB bug flag.
    irqflags: u16,
    new_irqflags: u16,
    ack_irqflags: u16,
    ifr_delay: u32,
    /// Clock of the last ICR read.
    rdi: u64,
    /// Current output state of the /IRQ pin (true = asserting).
    pub irq_out: bool,
    /// Clock at which irq_out last changed.
    pub irq_changed_clk: u64,
    tat: bool,
    tbt: bool,
    // TOD
    todlatch: [u8; 4],
    todalarm: [u8; 4],
    todlatched: bool,
    todstopped: bool,
    todtickcounter: u32,
    tod_cycles: u64,
    /// Power-line ticks: CPU cycles per 1/50 s, as a fixed fraction.
    tod_period_num: u64,
    tod_period_den: u64,
    last_read: u8,
    // serial shift register (ciacore.c): bits left to shift (counts two per
    // bit, one per timer A underflow), the shifter, a byte waiting in SDR,
    // "SDROFF", and when the SDR interrupt flag gets set
    sr_bits: u8,
    shifter: u16,
    sdr_valid: bool,
    sdr_off: bool,
    sdr_at: Option<u64>,
    // inputs from the outside world
    pub pa_in: u8,
    pub pb_in: u8,
    pub old_pa: u8,
    pub old_pb: u8,
}

impl Cia {
    pub fn new(name: &'static str) -> Self {
        let mut c = Cia {
            name,
            model: CiaModel::Mos6526A,
            regs: [0; 16],
            ta: Timer::default(),
            tb: Timer::default(),
            irqflags: 0,
            new_irqflags: 0,
            ack_irqflags: 0,
            ifr_delay: 0,
            rdi: 0,
            irq_out: false,
            irq_changed_clk: 0,
            tat: false,
            tbt: false,
            todlatch: [0; 4],
            todalarm: [0; 4],
            todlatched: false,
            todstopped: true,
            todtickcounter: 0,
            tod_cycles: 0,
            tod_period_num: 985248,
            tod_period_den: 50,
            last_read: 0,
            sr_bits: 0,
            shifter: 0,
            sdr_valid: false,
            sdr_off: false,
            sdr_at: None,
            pa_in: 0xff,
            pb_in: 0xff,
            old_pa: 0xff,
            old_pb: 0xff,
        };
        c.reset();
        c
    }

    pub fn reset(&mut self) {
        self.regs = [0; 16];
        self.ta.reset();
        self.tb.reset();
        self.regs[4] = 0xff;
        self.regs[5] = 0xff;
        self.regs[6] = 0xff;
        self.regs[7] = 0xff;
        self.irqflags = 0;
        self.new_irqflags = 0;
        self.ack_irqflags = 0;
        self.ifr_delay = 0;
        self.irq_out = false;
        self.tat = false;
        self.tbt = false;
        // VICE: TOD starts at 1:00:00.0 AM and stopped.
        self.regs[TOD_HR] = 1;
        self.todalarm = [0; 4];
        self.todlatched = false;
        self.todstopped = true;
        self.todtickcounter = 0;
        self.old_pa = 0xff;
        self.old_pb = 0xff;
        self.sr_bits = 0;
        self.sdr_valid = false;
        self.sdr_off = false;
        self.sdr_at = None;
    }

    /// Output value of port A as seen on the pins (driven bits; inputs high).
    pub fn pa_out(&self) -> u8 {
        self.regs[PRA] | !self.regs[DDRA]
    }
    pub fn pb_out(&self) -> u8 {
        self.regs[PRB] | !self.regs[DDRB]
    }

    fn set_int(&mut self, on: bool, clk: u64) {
        if self.irq_out != on {
            self.irq_out = on;
            self.irq_changed_clk = clk;
        }
    }

    fn set_irq_flag(&mut self, bits: u8) {
        self.irqflags |= bits as u16;
        self.new_irqflags |= bits as u16;
        self.ack_irqflags &= !(bits as u16);
    }

    /// cia_run_ifr_cycle for clock `clk`.
    fn ifr_cycle(&mut self, clk: u64) {
        let mut delay = self.ifr_delay;
        if delay & IRQ_ACK0 != 0 {
            self.irqflags &= !self.ack_irqflags;
            if self.model == CiaModel::Mos6526 {
                self.irqflags &= !(IM_SET as u16);
            }
            self.ack_irqflags = 0;
        }
        if self.new_irqflags & self.regs[ICR] as u16 & 0x1f != 0 {
            if self.model != CiaModel::Mos6526 {
                if self.rdi + 1 == clk {
                    delay |= IRQ_RAISE1 | IRQ_D7SET1;
                } else {
                    delay |= IRQ_RAISE0 | IRQ_D7SET0;
                }
            } else {
                delay |= IRQ_RAISE1 | IRQ_D7SET1;
            }
        }
        if delay & IRQ_D7SET0 != 0 {
            self.irqflags |= IM_SET as u16;
        }
        if delay & IRQ_RAISE0 != 0 {
            self.set_int(true, clk);
        }
        self.new_irqflags = 0;
        delay <<= 1;
        delay &= !IRQ_CLEAR;
        self.ifr_delay = delay;
    }

    /// Timer A underflow with the serial port in output mode (ciacore_intta):
    /// one shift-register half-bit per underflow; when the last bit of a byte
    /// leaves, the SDR interrupt flag follows 4 cycles later.
    fn sdr_on_ta_underflow(&mut self, clk: u64) {
        if self.regs[CRA] & 0x40 == 0 {
            return;
        }
        self.sdr_off = false;
        if self.sr_bits != 0 || self.sdr_valid {
            // sr_bits was decremented to 0 in the last underflow
            self.sdr_off = self.sr_bits == 1;
            let odd = if self.sr_bits != 0 {
                self.sr_bits -= 1;
                self.sr_bits & 1 != 0
            } else {
                false
            };
            if !odd {
                // sr_bits was 0, or is even after decrementing: shift
                self.shifter <<= 1;
                if self.sr_bits <= 2 {
                    if self.sr_bits == 2 {
                        // the byte is out (on a C64 nothing is on the user port's SP/CNT)
                        // VICE schedules this at rclk + 3 from its timer A alarm, which runs one
                        // clock before this tick sees the underflow: + 4 here (checked against
                        // x64sc 3.7.1 on all of VICE's shift-register test programs)
                        self.sdr_at = Some(clk + 4);
                    }
                    if self.sdr_valid {
                        self.shifter |= self.regs[SDR] as u16;
                        self.sdr_valid = false;
                        self.sr_bits = 16;
                    }
                }
            }
        }
    }

    /// strange_extra_sdr_flags (ciacore.c, found by William McCabe): starting
    /// timer A in the middle of a shift can set the SDR flag, 4 cycles later.
    fn strange_extra_sdr_flags(&mut self, clk: u64, byte: u8, continuous: bool) {
        let timer = self.ta.cnt as i32;
        let latch = self.ta.latch as i32;
        let sr_bits = self.sr_bits as i32;
        let sdr_off = self.sdr_off;
        let mut set_flag = byte & 0x40 != 0 && latch == 0;
        if (sr_bits != 0 || sdr_off) && continuous {
            if latch == 0 {
                // handled above
            } else if latch == 1 {
                set_flag = true;
            } else if latch == 2 {
                match timer {
                    0 => set_flag = sr_bits != 2 && !sdr_off,
                    1 => set_flag = true,
                    2 => set_flag = sr_bits & 1 == 0,
                    _ => {}
                }
            } else if sr_bits & 1 != 0 {
                set_flag = timer > latch - 5 && (timer != latch || latch == 3);
            } else if sr_bits != 0 {
                set_flag = timer != latch - 1 && timer != latch - 3 && !(sr_bits == 2 && timer == latch - 2);
            }
        }
        if set_flag {
            // VICE: rclk + 4 (no test program exercises this path)
            self.sdr_at = Some(clk + 4);
        }
    }

    /// Advance from clock `clk-1` to `clk`. `clk` is the clock being entered.
    pub fn tick(&mut self, clk: u64) {
        // the SDR interrupt flag, delayed (ciacore_intsdr)
        if self.sdr_at == Some(clk) {
            self.sdr_at = None;
            self.set_irq_flag(IM_SDR);
        }
        // timer A
        if self.ta.step() {
            self.set_irq_flag(IM_TA);
            self.tat = !self.tat;
            self.sdr_on_ta_underflow(clk);
            // timer B counting timer A underflows
            let tb_on_ta = self.regs[CRB] & 0x41 == 0x41;
            if self.tb.step() {
                self.tb_underflow(clk);
            }
            if tb_on_ta {
                self.tb.single_step();
            }
        } else if self.tb.step() {
            self.tb_underflow(clk);
        }
        // TOD: 50/60 Hz power line
        self.tod_cycles += self.tod_period_den;
        if self.tod_cycles >= self.tod_period_num {
            self.tod_cycles -= self.tod_period_num;
            self.tod_tick(clk);
        }
        self.ifr_cycle(clk);
    }

    /// CPU clock and mains frequency (the TOD input: 50 Hz PAL, 60 Hz NTSC).
    pub fn set_timing(&mut self, clock: u32, power_freq: u32) {
        if self.tod_period_num != clock as u64 || self.tod_period_den != power_freq as u64 {
            self.tod_period_num = clock as u64;
            self.tod_period_den = power_freq as u64;
            self.tod_cycles = 0;
        }
    }

    fn tb_underflow(&mut self, clk: u64) {
        self.set_irq_flag(IM_TB);
        if self.model == CiaModel::Mos6526 && self.rdi + 1 == clk {
            self.irqflags |= IM_TBB;
        } else {
            self.irqflags &= !IM_TBB;
        }
        self.tbt = !self.tbt;
    }

    /// A 50/60 Hz power tick (ciacore_inttod): a 3-bit tick counter, and the
    /// clock advanced digit by digit, each a 4-bit counter, so invalid values a
    /// program wrote count on the way the chip does.
    fn tod_tick(&mut self, clk: u64) {
        if self.todstopped {
            return;
        }
        self.todtickcounter = (self.todtickcounter + 1) & 7;
        let ticks = if self.regs[CRA] & 0x80 != 0 { 5 } else { 6 };
        if self.todtickcounter != ticks {
            return;
        }
        self.todtickcounter = 0;
        let r = &self.regs;
        let mut t0 = r[TOD_TEN] & 0x0f;
        let mut t1 = r[TOD_SEC] & 0x0f;
        let mut t2 = (r[TOD_SEC] >> 4) & 0x0f;
        let mut t3 = r[TOD_MIN] & 0x0f;
        let mut t4 = (r[TOD_MIN] >> 4) & 0x0f;
        let mut t5 = r[TOD_HR] & 0x0f;
        let mut t6 = (r[TOD_HR] >> 4) & 0x01;
        let mut pm = r[TOD_HR] & 0x80;
        t0 = (t0 + 1) & 0x0f;
        if t0 == 10 {
            t0 = 0;
            t1 = (t1 + 1) & 0x0f;
            if t1 == 10 {
                t1 = 0;
                t2 = (t2 + 1) & 0x07;
                if t2 == 6 {
                    t2 = 0;
                    t3 = (t3 + 1) & 0x0f;
                    if t3 == 10 {
                        t3 = 0;
                        t4 = (t4 + 1) & 0x07;
                        if t4 == 6 {
                            t4 = 0;
                            t5 = (t5 + 1) & 0x0f;
                            if t6 != 0 {
                                // AM/PM flips going from 11 to 12
                                if t5 == 2 {
                                    pm ^= 0x80;
                                }
                                // 12 -> 1
                                if t5 == 3 {
                                    t5 = 1;
                                    t6 = 0;
                                }
                            } else if t5 == 10 {
                                t5 = 0;
                                t6 = 1;
                            }
                        }
                    }
                }
            }
        }
        self.regs[TOD_TEN] = t0;
        self.regs[TOD_SEC] = t1 | t2 << 4;
        self.regs[TOD_MIN] = t3 | t4 << 4;
        self.regs[TOD_HR] = t5 | t6 << 4 | pm;
        self.check_tod_alarm(clk);
    }

    /// check_ciatodalarm: the flag, and the interrupt at once (VICE sets the
    /// line directly here, not through the timer interrupt pipeline).
    fn check_tod_alarm(&mut self, clk: u64) {
        if self.todalarm == [self.regs[8], self.regs[9], self.regs[10], self.regs[11]] {
            self.irqflags |= IM_TOD as u16;
            if self.regs[ICR] & IM_TOD != 0 {
                self.irqflags |= IM_SET as u16;
                self.set_int(true, clk);
            }
        }
    }

    /// CPU read at clock `clk`.
    pub fn read(&mut self, addr: u16, clk: u64) -> u8 {
        let a = (addr & 0xf) as usize;
        let v = match a {
            PRA => (self.regs[PRA] | !self.regs[DDRA]) & self.pa_in,
            PRB => {
                let mut b = (self.regs[PRB] | !self.regs[DDRB]) & self.pb_in;
                if (self.regs[CRA] | self.regs[CRB]) & 0x02 != 0 {
                    if self.regs[CRA] & 0x02 != 0 {
                        b &= 0xbf;
                        let on = if self.regs[CRA] & 0x04 != 0 { self.tat } else { self.ta.underflow_now() };
                        if on {
                            b |= 0x40;
                        }
                    }
                    if self.regs[CRB] & 0x02 != 0 {
                        b &= 0x7f;
                        let on = if self.regs[CRB] & 0x04 != 0 { self.tbt } else { self.tb.underflow_now() };
                        if on {
                            b |= 0x80;
                        }
                    }
                }
                b
            }
            4 => self.ta.cnt as u8,
            5 => (self.ta.cnt >> 8) as u8,
            6 => self.tb.cnt as u8,
            7 => (self.tb.cnt >> 8) as u8,
            TOD_TEN | TOD_SEC | TOD_MIN | TOD_HR => {
                if !self.todlatched {
                    self.todlatch.copy_from_slice(&self.regs[8..12]);
                }
                if a == TOD_TEN {
                    self.todlatched = false;
                }
                if a == TOD_HR {
                    self.todlatched = true;
                }
                self.todlatch[a - TOD_TEN]
            }
            ICR => {
                self.rdi = clk;
                if self.irqflags & IM_TBB != 0 {
                    self.irqflags &= !(IM_TBB | IM_TB as u16);
                }
                let result;
                if self.model != CiaModel::Mos6526 {
                    if self.ifr_delay & IRQ_RAISE0 != 0 && self.irqflags & 0x1f != 0 {
                        self.irqflags |= IM_SET as u16;
                    }
                    if self.irqflags & 0x9f != 0 {
                        self.ack_irqflags |= (self.irqflags & 0x9f) | 0x80;
                    }
                    self.ifr_delay |= IRQ_ACK1;
                    self.ifr_delay &= !(IRQ_RAISE0 | IRQ_D7SET0);
                    result = self.irqflags as u8;
                } else {
                    self.ifr_delay |= IRQ_ACK1;
                    self.ifr_delay &= !IRQ_RAISE0;
                    result = self.irqflags as u8;
                    self.irqflags &= IM_SET as u16;
                    self.new_irqflags = 0;
                }
                self.ifr_delay |= IRQ_READ0;
                self.set_int(false, clk);
                result
            }
            CRA => (self.regs[CRA] & !1) | self.ta.running() as u8,
            CRB => (self.regs[CRB] & !1) | self.tb.running() as u8,
            _ => self.regs[a],
        };
        self.last_read = v;
        v
    }

    /// Read without side effects (for debuggers).
    pub fn peek(&self, addr: u16) -> u8 {
        let a = (addr & 0xf) as usize;
        match a {
            PRA => (self.regs[PRA] | !self.regs[DDRA]) & self.pa_in,
            PRB => (self.regs[PRB] | !self.regs[DDRB]) & self.pb_in,
            4 => self.ta.cnt as u8,
            5 => (self.ta.cnt >> 8) as u8,
            6 => self.tb.cnt as u8,
            7 => (self.tb.cnt >> 8) as u8,
            ICR => self.irqflags as u8,
            CRA => (self.regs[CRA] & !1) | self.ta.running() as u8,
            CRB => (self.regs[CRB] & !1) | self.tb.running() as u8,
            _ => self.regs[a],
        }
    }

    /// CPU write at clock `clk`.
    /// The TOD alarm as last written (tenths, seconds, minutes, hours).
    pub fn tod_alarm(&self) -> [u8; 4] {
        self.todalarm
    }

    pub fn write(&mut self, addr: u16, v: u8, clk: u64) {
        let a = (addr & 0xf) as usize;
        match a {
            PRA | DDRA | PRB | DDRB => self.regs[a] = v,
            4 => self.ta.set_latch_lo(v),
            5 => self.ta.set_latch_hi(v),
            6 => self.tb.set_latch_lo(v),
            7 => self.tb.set_latch_hi(v),
            TOD_TEN | TOD_SEC | TOD_MIN | TOD_HR => {
                let mut b = v;
                match a {
                    TOD_HR => {
                        b &= 0x9f;
                        if b & 0x1f == 0x12 && self.regs[CRB] & 0x80 == 0 {
                            b ^= 0x80;
                        }
                    }
                    TOD_MIN | TOD_SEC => b &= 0x7f,
                    _ => b &= 0x0f,
                }
                let changed;
                if self.regs[CRB] & 0x80 != 0 {
                    changed = self.todalarm[a - TOD_TEN] != b;
                    self.todalarm[a - TOD_TEN] = b;
                } else {
                    if a == TOD_TEN && self.todstopped {
                        self.todtickcounter = 0;
                        self.todstopped = false;
                    }
                    if a == TOD_HR {
                        self.todstopped = true;
                    }
                    changed = self.regs[a] != b;
                    self.regs[a] = b;
                }
                if changed {
                    self.check_tod_alarm(clk);
                }
            }
            SDR => {
                // output: start shifting if idle (17: the first half-bit is a
                // wait), or chain the byte onto one finishing; else it waits
                if self.regs[CRA] & 0x41 == 0x41 {
                    if self.sr_bits == 0 {
                        self.sr_bits = 17;
                        self.shifter = v as u16;
                    } else if self.sr_bits == 2 {
                        self.shifter |= self.regs[SDR] as u16;
                        self.sr_bits = 18;
                    } else {
                        self.sdr_valid = true;
                    }
                } else {
                    self.sdr_valid = true;
                }
                self.regs[SDR] = v;
            }
            ICR => {
                if v & IM_SET != 0 {
                    self.regs[ICR] |= v & 0x7f;
                } else {
                    self.regs[ICR] &= !(v & 0x7f);
                }
                if self.irqflags as u8 & self.regs[ICR] & 0x7f != 0 {
                    if !self.irq_out {
                        if self.model != CiaModel::Mos6526 {
                            if self.ifr_delay & IRQ_READ1 == 0 {
                                self.ifr_delay |= IRQ_RAISE0 | IRQ_D7SET0;
                            }
                        } else {
                            self.ifr_delay |= IRQ_RAISE1 | IRQ_D7SET1;
                        }
                    }
                } else if self.model == CiaModel::Mos6526 && self.ifr_delay & IRQ_ACK_1 != 0 {
                    self.ifr_delay &= !(IRQ_RAISE0 | IRQ_D7SET0);
                }
            }
            CRA => {
                if v & 1 != 0 && self.regs[CRA] & 1 == 0 {
                    self.tat = true;
                    let continuous = v & 0x09 == 0x01;
                    self.strange_extra_sdr_flags(clk, v, continuous);
                    if self.sr_bits != 0 && continuous {
                        self.sr_bits = 0;
                    }
                }
                self.ta.set_ctrl(v);
                self.regs[CRA] = v & 0xef;
            }
            CRB => {
                if v & 1 != 0 && self.regs[CRB] & 1 == 0 {
                    self.tbt = true;
                }
                if v & 0x40 != 0 {
                    self.tb.set_ctrl(v | 0x20);
                } else {
                    self.tb.set_ctrl(v);
                }
                self.regs[CRB] = v & 0xef;
            }
            _ => self.regs[a] = v,
        }
        let _ = clk;
    }

    /// Pulse the FLAG input (e.g. from the cassette or serial bus). VICE
    /// ciacore_set_flag raises the line at once, like the TOD alarm.
    pub fn set_flag(&mut self, clk: u64) {
        self.irqflags |= IM_FLG as u16;
        if self.regs[ICR] & IM_FLG != 0 {
            self.irqflags |= IM_SET as u16;
            self.set_int(true, clk);
        }
    }

    pub fn icr_mask(&self) -> u8 {
        self.regs[ICR]
    }
    pub fn icr_flags(&self) -> u8 {
        self.irqflags as u8
    }
}


#[allow(dead_code)]
const _UNUSED: [u32; 1] = [IRQ_READ2];
