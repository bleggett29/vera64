//! Commodore 1541: drive CPU, 2 KB RAM, DOS ROM, VIA1 (serial bus), VIA2
//! (disk controller), GCR disk with rotation, and the IEC bus.
//!
//! Ported from VICE: viacore.c (clock-based 6522), via1d1541.c, via2d.c,
//! rotation.c (3.7.1: the "simple" and flux-level GCR paths), gcr.c,
//! fsimage-dxx.c, fsimage-gcr.c, drive.c,
//! drivecpu.c (catch-up scheduling with the 1 MHz / C64-clock sync factor)
//! and iecbus.c / c64iec.c.
//!
//! The same drive CPU and bus also run a 1581, whose own hardware is in
//! drive1581.rs.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE, Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use crate::cpu::{Bus, Cpu, Event};
use crate::drive1581::{Hw1581, D81_SIZE, D81_SIZE_ERR};

// ---------------------------------------------------------------- IEC bus

/// The serial bus as VICE models it (iecbus_t, one drive at unit 8).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Iec {
    pub cpu_bus: u8,
    pub cpu_port: u8,
    pub drv_port: u8,
    pub drv_bus8: u8,
    pub drv_data8: u8,
    old_atn: u8,
    /// The unit is a 1581: it answers ATN on DATA the other way round.
    is1581: bool,
}

impl Default for Iec {
    fn default() -> Self {
        Iec { cpu_bus: 0xff, cpu_port: 0xff, drv_port: 0x85, drv_bus8: 0xff, drv_data8: 0xff, old_atn: 0x10, is1581: false }
    }
}

impl Iec {
    fn update_ports(&mut self) {
        // units 4-11 other than 8 are absent (0xff)
        self.cpu_port = self.cpu_bus & self.drv_bus8;
        self.drv_port = ((self.cpu_port >> 4) & 0x4) | (self.cpu_port >> 7) | ((self.cpu_bus << 3) & 0x80);
    }
    fn update_drv_bus(&mut self) {
        let d = self.drv_data8 as u32;
        let atn = if self.is1581 { d | self.cpu_bus as u32 } else { !d ^ self.cpu_bus as u32 };
        self.drv_bus8 = (((d << 3) & 0x40) | ((d << 6) & (atn << 3) & 0x80)) as u8;
    }
    /// What the C64 sees on CIA2 PA bits 6/7.
    pub fn cpu_read(&self) -> u8 {
        self.cpu_port
    }
}

// ---------------------------------------------------------------- VIA

const VIA_PRB: usize = 0;
const VIA_PRA: usize = 1;
const VIA_DDRB: usize = 2;
const VIA_DDRA: usize = 3;
const VIA_T1CL: usize = 4;
const VIA_T1CH: usize = 5;
const VIA_T1LL: usize = 6;
const VIA_T1LH: usize = 7;
const VIA_T2CL: usize = 8;
const VIA_T2CH: usize = 9;
const VIA_SR: usize = 10;
const VIA_ACR: usize = 11;
const VIA_PCR: usize = 12;
const VIA_IFR: usize = 13;
const VIA_IER: usize = 14;
const VIA_PRA_NHS: usize = 15;
const VIA_T2LL: usize = 8;
const VIA_T2LH: usize = 9;

const IM_CA2: u8 = 0x01;
const IM_CA1: u8 = 0x02;
const IM_SR: u8 = 0x04;
const IM_CB2: u8 = 0x08;
const IM_CB1: u8 = 0x10;
const IM_T2: u8 = 0x20;
const IM_T1: u8 = 0x40;

const FULL_CYCLE_2: u64 = 2;

/// Port-side effects the drive must apply after a VIA register access.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy)]
struct ViaEffects {
    pra_written: Option<(u8, u8)>, // (new, old)
    prb_written: Option<(u8, u8)>,
    pcr_written: bool,
    ca2: Option<bool>,
    cb2: Option<bool>,
}

/// MOS 6522, clock-based as in VICE viacore.c. The shift register is not
/// used by the 1541 DOS and is only stored.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Via {
    pub regs: [u8; 16],
    pub ifr: u8,
    pub ier: u8,
    tal: u64,
    t1reload: u64,
    t1zero: u64,
    t1_pb7: u8,
    t2cl: u8,
    t2ch: u8,
    t2zero: u64,
    t2xx00: bool,
    t2_irq_allowed: bool,
    t1_zero_alarm: Option<u64>,
    t2_zero_alarm: Option<u64>,
    t2_underflow_alarm: Option<u64>,
    pub ca2_out_state: bool,
    pub cb2_out_state: bool,
    oldpa: u8,
    oldpb: u8,
    last_read: u8,
    /// IRQ output and the clock it last changed at.
    pub irq: bool,
    pub irq_clk: u64,
}

impl Via {
    fn new() -> Self {
        // VICE viacore_setup_context: timers and latches are not 0 at power-up
        let mut regs = [0u8; 16];
        regs[4] = 0xff;
        regs[6] = 0xff;
        regs[5] = 223;
        regs[7] = 223;
        regs[8] = 0xff;
        regs[9] = 0xff;
        Via {
            regs,
            ifr: 0,
            ier: 0,
            tal: 0xffff,
            t1reload: 0,
            t1zero: 0,
            t1_pb7: 0x80,
            t2cl: 0xff,
            t2ch: 0xff,
            t2zero: 0,
            t2xx00: false,
            t2_irq_allowed: false,
            t1_zero_alarm: None,
            t2_zero_alarm: None,
            t2_underflow_alarm: None,
            ca2_out_state: true,
            cb2_out_state: true,
            oldpa: 0,
            oldpb: 0,
            last_read: 0,
            irq: false,
            irq_clk: 0,
        }
    }

    fn reset(&mut self, clk: u64, fx: &mut ViaEffects) {
        for i in 0..4 {
            self.regs[i] = 0;
        }
        for i in 11..16 {
            self.regs[i] = 0;
        }
        self.tal = 0xffff;
        self.t2cl = 0xff;
        self.t2ch = 0xff;
        self.t1reload = clk;
        self.t2zero = clk;
        self.ier = 0;
        self.ifr = 0;
        self.t1_pb7 = 0x80;
        self.t2_irq_allowed = false;
        self.t1zero = 0;
        self.t2xx00 = false;
        self.t1_zero_alarm = None;
        self.t2_zero_alarm = None;
        self.t2_underflow_alarm = None;
        self.update_irq(clk);
        self.oldpa = 0;
        self.oldpb = 0;
        self.ca2_out_state = true;
        self.cb2_out_state = true;
        fx.ca2 = Some(true);
        fx.cb2 = Some(true);
    }

    fn update_irq(&mut self, rclk: u64) {
        let on = self.ifr & self.ier & 0x7f != 0;
        if on != self.irq {
            self.irq = on;
            self.irq_clk = rclk;
        }
    }

    fn t1(&self, rclk: u64) -> u16 {
        if rclk < self.t1reload {
            (self.t1reload - rclk - FULL_CYCLE_2) as u16
        } else {
            let full = self.tal + FULL_CYCLE_2;
            let past = rclk - self.t1reload;
            let partial = past % full;
            (self.tal.wrapping_sub(partial)) as u16
        }
    }

    fn t2(&self, rclk: u64) -> u16 {
        if self.regs[VIA_ACR] & 0x20 != 0 {
            (self.t2ch as u16) << 8 | self.t2cl as u16
        } else {
            let mut t2 = self.t2zero.wrapping_sub(rclk) as u16;
            if self.t2xx00 {
                t2 = (self.t2ch as u16) << 8 | (t2 & 0xff);
            }
            t2
        }
    }

    fn update_t1_latch(&mut self, rclk: u64) {
        if rclk >= self.t1reload {
            let full = self.tal + FULL_CYCLE_2;
            let past = rclk - self.t1reload;
            let nuf = 1 + past / full;
            self.t1reload += nuf * full;
        }
        self.tal = self.regs[VIA_T1LL] as u64 | (self.regs[VIA_T1LH] as u64) << 8;
    }

    fn schedule_t2_zero(&mut self, rclk: u64) {
        self.t2zero = rclk + self.t2cl as u64;
        self.t2xx00 = true;
        self.t2_underflow_alarm = None;
        self.t2_zero_alarm = Some(self.t2zero);
    }

    /// Run alarms due strictly before `clk` (VICE: alarms for clock N run
    /// after the CPU accesses of clock N).
    fn run_alarms(&mut self, clk: u64) {
        loop {
            let mut next: Option<(u64, u8)> = None;
            for (t, k) in [(self.t1_zero_alarm, 1u8), (self.t2_zero_alarm, 2), (self.t2_underflow_alarm, 3)] {
                if let Some(t) = t {
                    if t < clk && next.map_or(true, |(n, _)| t < n) {
                        next = Some((t, k));
                    }
                }
            }
            let Some((t, k)) = next else { break };
            match k {
                1 => self.t1_zero_alarm_fire(t),
                2 => self.t2_zero_alarm_fire(t),
                _ => self.t2_underflow_alarm_fire(t),
            }
        }
    }

    fn t1_zero_alarm_fire(&mut self, rclk: u64) {
        if self.regs[VIA_ACR] & 0x40 == 0 {
            self.t1_zero_alarm = None;
            self.t1zero = 0;
        } else {
            let full = self.tal + FULL_CYCLE_2;
            self.t1zero += full;
            self.t1_zero_alarm = Some(self.t1zero);
        }
        self.t1_pb7 ^= 0x80;
        self.ifr |= IM_T1;
        self.update_irq(rclk + 1);
    }

    fn t2_zero_alarm_fire(&mut self, rclk: u64) {
        self.t2ch = self.t2ch.wrapping_sub(1);
        if self.t2ch == 0xff && self.t2_irq_allowed {
            self.ifr |= IM_T2;
            self.update_irq(rclk);
            self.t2_irq_allowed = false;
        }
        self.t2_zero_alarm = None;
        self.t2_underflow_alarm = Some(rclk + 1);
    }

    fn t2_underflow_alarm_fire(&mut self, _rclk: u64) {
        let next;
        if self.regs[VIA_ACR] & 0x0c == 0x04 {
            self.t2cl = self.regs[VIA_T2LL];
            next = self.regs[VIA_T2LL] as u64 + FULL_CYCLE_2;
        } else {
            self.t2cl = 0xff;
            next = if self.t2ch != 0xff { 256 } else { 0 };
        }
        if next != 0 {
            self.t2zero += next;
            self.t2xx00 = true;
            self.t2_zero_alarm = Some(self.t2zero);
        } else {
            self.t2_zero_alarm = None;
            self.t2xx00 = false;
        }
        self.t2_underflow_alarm = None;
    }

    fn ca2_handshake(&self) -> bool {
        self.regs[VIA_PCR] & 0x0c == 0x08
    }
    fn ca2_pulse(&self) -> bool {
        self.regs[VIA_PCR] & 0x0e == 0x0a
    }

    fn store(&mut self, addr: usize, byte: u8, rclk: u64, fx: &mut ViaEffects) {
        if addr == VIA_PRB || (VIA_T1CL..=VIA_IER).contains(&addr) {
            self.run_alarms(rclk);
        }
        match addr {
            VIA_PRA | VIA_PRA_NHS | VIA_DDRA => {
                if addr == VIA_PRA {
                    self.ifr &= !IM_CA1;
                    if self.regs[VIA_PCR] & 0x0a != 0x02 {
                        self.ifr &= !IM_CA2;
                    }
                    if self.ca2_handshake() {
                        self.ca2_out_state = false;
                        fx.ca2 = Some(false);
                        if self.ca2_pulse() {
                            self.ca2_out_state = true;
                            fx.ca2 = Some(true);
                        }
                    }
                    if self.ier & (IM_CA1 | IM_CA2) != 0 {
                        self.update_irq(rclk);
                    }
                }
                let a = if addr == VIA_DDRA { VIA_DDRA } else { VIA_PRA };
                if addr == VIA_PRA_NHS || addr == VIA_PRA {
                    self.regs[VIA_PRA_NHS] = byte;
                }
                self.regs[a] = byte;
                let b = self.regs[VIA_PRA] | !self.regs[VIA_DDRA];
                fx.pra_written = Some((b, self.oldpa));
                self.oldpa = b;
            }
            VIA_PRB | VIA_DDRB => {
                if addr == VIA_PRB {
                    self.ifr &= !IM_CB1;
                    if self.regs[VIA_PCR] & 0xa0 != 0x20 {
                        self.ifr &= !IM_CB2;
                    }
                    if self.regs[VIA_PCR] & 0xc0 == 0x80 {
                        // CB2 handshake output
                        self.cb2_out_state = false;
                        fx.cb2 = Some(false);
                        if self.regs[VIA_PCR] & 0xe0 == 0xa0 {
                            self.cb2_out_state = true;
                            fx.cb2 = Some(true);
                        }
                    }
                    if self.ier & (IM_CB1 | IM_CB2) != 0 {
                        self.update_irq(rclk);
                    }
                }
                self.regs[addr] = byte;
                let mut b = self.regs[VIA_PRB] | !self.regs[VIA_DDRB];
                if self.regs[VIA_ACR] & 0x80 != 0 {
                    b = (b & 0x7f) | self.t1_pb7;
                }
                fx.prb_written = Some((b, self.oldpb));
                self.oldpb = b;
            }
            VIA_SR => {
                self.regs[VIA_SR] = byte;
                if self.ifr & IM_SR != 0 {
                    self.ifr &= !IM_SR;
                    self.update_irq(rclk);
                }
            }
            VIA_T1CL | VIA_T1LL => {
                self.regs[VIA_T1LL] = byte;
                self.update_t1_latch(rclk);
            }
            VIA_T1CH => {
                self.regs[VIA_T1LH] = byte;
                self.update_t1_latch(rclk);
                self.t1reload = rclk + 1 + self.tal + FULL_CYCLE_2;
                self.t1zero = rclk + 1 + self.tal;
                self.t1_zero_alarm = Some(self.t1zero);
                self.t1_pb7 = 0;
                self.ifr &= !IM_T1;
                self.update_irq(rclk);
            }
            VIA_T1LH => {
                self.regs[VIA_T1LH] = byte;
                self.update_t1_latch(rclk);
                self.ifr &= !IM_T1;
                self.update_irq(rclk);
            }
            VIA_T2CL => {
                self.regs[VIA_T2LL] = byte;
            }
            VIA_T2CH => {
                self.regs[VIA_T2LH] = byte;
                self.t2cl = self.regs[VIA_T2LL];
                self.t2ch = byte;
                if self.regs[VIA_ACR] & 0x20 == 0 {
                    self.schedule_t2_zero(rclk + 1);
                }
                self.ifr &= !IM_T2;
                self.update_irq(rclk);
                self.t2_irq_allowed = true;
            }
            VIA_IFR => {
                self.ifr &= !byte;
                self.update_irq(rclk);
            }
            VIA_IER => {
                if byte & 0x80 != 0 {
                    self.ier |= byte & 0x7f;
                } else {
                    self.ier &= !byte;
                }
                self.update_irq(rclk);
            }
            VIA_ACR => {
                if (self.regs[VIA_ACR] ^ byte) & 0x80 != 0 && byte & 0x80 != 0 {
                    self.t1_pb7 = 0x80;
                }
                let mut startup = 0;
                let mut restart = false;
                if (self.regs[VIA_ACR] ^ byte) & 0x20 != 0 {
                    if byte & 0x20 != 0 {
                        let stop = self.t2(rclk).wrapping_sub(1);
                        self.t2cl = stop as u8;
                        self.t2ch = (stop >> 8) as u8;
                        self.t2_zero_alarm = None;
                        self.t2xx00 = false;
                    } else {
                        restart = true;
                        startup = 1;
                    }
                }
                let sr_t2 = |acr: u8| matches!(acr & 0x1c, 0x04 | 0x10 | 0x14);
                if sr_t2(byte) {
                    restart = restart || (!sr_t2(self.regs[VIA_ACR]) && byte & 0x20 == 0);
                }
                if byte & 0x1c == 0 && self.ifr & IM_SR != 0 {
                    self.ifr &= !IM_SR;
                    self.update_irq(rclk);
                }
                if restart && self.t2_zero_alarm.is_none() && self.t2_underflow_alarm.is_none() {
                    let cur = self.t2(rclk);
                    self.t2cl = cur as u8;
                    self.t2ch = (cur >> 8) as u8;
                    self.schedule_t2_zero(rclk + startup);
                }
                self.regs[VIA_ACR] = byte;
            }
            VIA_PCR => {
                let ca2 = match byte & 0x0e {
                    0x0c => false,
                    0x0e => true,
                    _ => true,
                };
                self.ca2_out_state = ca2;
                fx.ca2 = Some(ca2);
                if self.regs[VIA_ACR] & 0x1c == 0 {
                    let cb2 = match byte & 0xe0 {
                        0xc0 => false,
                        m if m & 0x80 == 0 => true, // input: output a 1
                        _ => true,
                    };
                    self.cb2_out_state = cb2;
                    fx.cb2 = Some(cb2);
                }
                fx.pcr_written = true;
                self.regs[VIA_PCR] = byte;
            }
            _ => self.regs[addr] = byte,
        }
    }

    /// Register read. Port reads take the raw input through `pin`.
    fn read(&mut self, addr: usize, rclk: u64, fx: &mut ViaEffects, pin_a: impl FnOnce() -> u8, pin_b: impl FnOnce() -> u8) -> u8 {
        if addr == VIA_PRB || (VIA_T1CL..=VIA_IER).contains(&addr) {
            self.run_alarms(rclk);
        }
        let v = match addr {
            VIA_PRA | VIA_PRA_NHS => {
                if addr == VIA_PRA {
                    self.ifr &= !IM_CA1;
                    if self.regs[VIA_PCR] & 0x0a != 0x02 {
                        self.ifr &= !IM_CA2;
                    }
                    if self.ca2_handshake() {
                        self.ca2_out_state = false;
                        fx.ca2 = Some(false);
                        if self.ca2_pulse() {
                            self.ca2_out_state = true;
                            fx.ca2 = Some(true);
                        }
                    }
                    if self.ier & (IM_CA1 | IM_CA2) != 0 {
                        self.update_irq(rclk);
                    }
                }
                pin_a()
            }
            VIA_PRB => {
                self.ifr &= !IM_CB1;
                if self.regs[VIA_PCR] & 0xa0 != 0x20 {
                    self.ifr &= !IM_CB2;
                }
                if self.ier & (IM_CB1 | IM_CB2) != 0 {
                    self.update_irq(rclk);
                }
                let mut b = (pin_b() & !self.regs[VIA_DDRB]) | (self.regs[VIA_PRB] & self.regs[VIA_DDRB]);
                if self.regs[VIA_ACR] & 0x80 != 0 {
                    b = (b & 0x7f) | self.t1_pb7;
                }
                b
            }
            VIA_T1CL => {
                self.ifr &= !IM_T1;
                self.update_irq(rclk);
                self.t1(rclk) as u8
            }
            VIA_T1CH => (self.t1(rclk) >> 8) as u8,
            VIA_T2CL => {
                self.ifr &= !IM_T2;
                self.update_irq(rclk);
                self.t2(rclk) as u8
            }
            VIA_T2CH => (self.t2(rclk) >> 8) as u8,
            VIA_SR => {
                if self.ifr & IM_SR != 0 {
                    self.ifr &= !IM_SR;
                    self.update_irq(rclk);
                }
                self.regs[VIA_SR]
            }
            VIA_IFR => {
                let mut t = self.ifr;
                if self.ifr & self.ier != 0 {
                    t |= 0x80;
                }
                t
            }
            VIA_IER => self.ier | 0x80,
            _ => self.regs[addr],
        };
        self.last_read = v;
        v
    }

    fn peek(&self, addr: usize, rclk: u64) -> u8 {
        match addr {
            VIA_T1CL => self.t1(rclk) as u8,
            VIA_T1CH => (self.t1(rclk) >> 8) as u8,
            VIA_T2CL => self.t2(rclk) as u8,
            VIA_T2CH => (self.t2(rclk) >> 8) as u8,
            VIA_IFR => self.ifr | if self.ifr & self.ier != 0 { 0x80 } else { 0 },
            VIA_IER => self.ier | 0x80,
            _ => self.regs[addr],
        }
    }

    /// CA1 input edge (`rise` = positive edge).
    fn signal_ca1(&mut self, rise: bool, clk: u64, fx: &mut ViaEffects) {
        if rise as u8 == self.regs[VIA_PCR] & 0x01 {
            if self.regs[VIA_PCR] & 0x0e == 0x08 && !self.ca2_out_state {
                // CA2 handshake mode: CA1 edge sets CA2
                self.ca2_out_state = true;
                fx.ca2 = Some(true);
            }
            self.ifr |= IM_CA1;
            self.update_irq(clk);
        }
    }
}

// ---------------------------------------------------------------- GCR

const GCR_CONV: [u8; 16] = [0x0a, 0x0b, 0x12, 0x13, 0x0e, 0x0f, 0x16, 0x17, 0x09, 0x19, 0x1a, 0x1b, 0x0d, 0x1d, 0x1e, 0x15];

fn gcr_4bytes(src: &[u8], dest: &mut [u8]) {
    let mut t: u32 = 0;
    for (k, i) in (2..10).step_by(2).enumerate() {
        t <<= 5;
        t |= GCR_CONV[(src[k] >> 4) as usize] as u32;
        t <<= 5;
        t |= GCR_CONV[(src[k] & 0x0f) as usize] as u32;
        dest[k] = (t >> i) as u8;
    }
    dest[4] = t as u8;
}

fn speed_zone(track: usize) -> usize {
    match track {
        1..=17 => 3,
        18..=24 => 2,
        25..=30 => 1,
        _ => 0,
    }
}
const RAW_TRACK_SIZE: [usize; 4] = [6250, 6666, 7142, 7692];
const GAP_SIZE: [usize; 4] = [9, 12, 17, 8];
const SECTORS: [usize; 4] = [17, 18, 19, 21];
const HEADER_GAP: usize = 9;
const SYNC_LEN: usize = 5;
const SECTOR_GCR_SIZE_WITH_HEADER: usize = 335;
pub const MAX_HALF_TRACKS: usize = 84;

fn sector_to_gcr(buf: &[u8], out: &mut [u8], track: u8, sector: u8, id1: u8, id2: u8) {
    let mut p = 0;
    out[p..p + 5].fill(0xff);
    p += 5;
    let chk = sector ^ track ^ id2 ^ id1;
    gcr_4bytes(&[0x08, chk, sector, track], &mut out[p..p + 5]);
    p += 5;
    gcr_4bytes(&[id2, id1, 0x0f, 0x0f], &mut out[p..p + 5]);
    p += 5;
    p += HEADER_GAP;
    out[p..p + SYNC_LEN].fill(0xff);
    p += SYNC_LEN;
    let mut chk = buf[0] ^ buf[1] ^ buf[2];
    gcr_4bytes(&[0x07, buf[0], buf[1], buf[2]], &mut out[p..p + 5]);
    p += 5;
    let mut b = 3;
    for _ in 0..63 {
        chk ^= buf[b] ^ buf[b + 1] ^ buf[b + 2] ^ buf[b + 3];
        gcr_4bytes(&buf[b..b + 4], &mut out[p..p + 5]);
        b += 4;
        p += 5;
    }
    gcr_4bytes(&[buf[b], chk ^ buf[b], 0, 0], &mut out[p..p + 5]);
}

/// D64 (35 or 40 tracks, optional error bytes ignored) to GCR half-tracks
/// exactly as VICE builds them, including its track-to-track skew.
pub fn d64_to_gcr(d64: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let tracks = match d64.len() {
        174848 | 175531 => 35,
        196608 | 197376 => 40,
        n => return Err(format!("not a D64 image ({} bytes)", n)),
    };
    let offset_of = |t: usize, s: usize| -> usize {
        let mut o = 0;
        for tt in 1..t {
            o += SECTORS[speed_zone(tt)];
        }
        (o + s) * 256
    };
    let bam = offset_of(18, 0);
    let (id1, id2) = (d64[bam + 0xa2], d64[bam + 0xa3]);
    let mut half = vec![Vec::new(); MAX_HALF_TRACKS];
    let mut trackoffset: usize = 0;
    for track in 1..=MAX_HALF_TRACKS / 2 {
        let zone = speed_zone(track);
        let size = RAW_TRACK_SIZE[zone];
        let ht = track * 2 - 2;
        if track <= tracks {
            let mut temp = vec![0x55u8; size];
            let gap = GAP_SIZE[zone];
            let mut p = 0;
            for sector in 0..SECTORS[zone] {
                let o = offset_of(track, sector);
                sector_to_gcr(&d64[o..o + 256], &mut temp[p..], track as u8, sector as u8, id1, id2);
                p += SECTOR_GCR_SIZE_WITH_HEADER + HEADER_GAP + gap + SYNC_LEN * 2;
            }
            trackoffset += p - gap;
            trackoffset += (size * 100) / 270;
            trackoffset %= size;
            let mut t = vec![0x55u8; size];
            t[trackoffset..].copy_from_slice(&temp[..size - trackoffset]);
            t[..trackoffset].copy_from_slice(&temp[size - trackoffset..]);
            half[ht] = t;
        } else {
            half[ht] = vec![0x55u8; size];
        }
        // odd half track: VICE allocates it at the same size, all zero bits
        half[ht + 1] = vec![0u8; size];
    }
    Ok(half)
}

// ---------------------------------------------------------------- images

const FROM_GCR: [u8; 32] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 0, 1, 0, 12, 4, 5,
    0, 0, 2, 3, 0, 15, 6, 7, 0, 9, 10, 11, 0, 13, 14, 0,
];

/// Byte offset of a sector in a D64.
fn d64_offset(t: usize, s: usize) -> usize {
    let mut o = 0;
    for tt in 1..t {
        o += SECTORS[speed_zone(tt)];
    }
    (o + s) * 256
}

/// A disk image as it sits in its file, so writes can be saved back.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum ImageKind {
    D64 { tracks: usize },
    G64,
    D81,
}

/// The drives VERA64 has for device 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    C1541,
    C1581,
}

impl DriveKind {
    pub fn name(self) -> &'static str {
        match self {
            DriveKind::C1541 => "1541",
            DriveKind::C1581 => "1581",
        }
    }
    /// Its DOS ROM, as `C64::rom_candidates` calls it.
    pub fn rom_chip(self) -> &'static str {
        match self {
            DriveKind::C1541 => "dos1541",
            DriveKind::C1581 => "dos1581",
        }
    }
    pub fn parse(s: &str) -> Option<DriveKind> {
        match s {
            "1541" => Some(DriveKind::C1541),
            "1581" => Some(DriveKind::C1581),
            _ => None,
        }
    }
    /// The drive a disk image needs, from its contents.
    pub fn for_image(data: &[u8]) -> Result<DriveKind, String> {
        match data.len() {
            D81_SIZE | D81_SIZE_ERR => Ok(DriveKind::C1581),
            349_696 | 351_062 => Err("a .d71 needs a 1571, which VERA64 doesn't have".into()),
            _ => DiskImage::parse(data).map(|_| DriveKind::C1541),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct DiskImage {
    pub kind: ImageKind,
    pub data: Vec<u8>,
    /// The file bytes changed since attach / the last save.
    pub dirty: bool,
}

impl DiskImage {
    pub fn parse(data: &[u8]) -> Result<(DiskImage, Vec<Vec<u8>>), String> {
        if data.len() >= 12 && (&data[..8] == b"GCR-1541" || &data[..8] == b"GCR-1571") {
            let g = g64_to_gcr(data)?;
            Ok((DiskImage { kind: ImageKind::G64, data: data.to_vec(), dirty: false }, g))
        } else {
            let tracks = match data.len() {
                174848 | 175531 => 35,
                196608 | 197376 => 40,
                n => return Err(format!("not a D64, G64 or D81 image ({} bytes)", n)),
            };
            let g = d64_to_gcr(data)?;
            Ok((DiskImage { kind: ImageKind::D64 { tracks }, data: data.to_vec(), dirty: false }, g))
        }
    }

    /// disk_image_write_half_track: store a GCR half track back into the file.
    fn write_half_track(&mut self, half_track: usize, raw: &[u8]) {
        match self.kind {
            ImageKind::G64 => {
                if g64_write_half_track(&mut self.data, half_track, raw) {
                    self.dirty = true;
                }
            }
            ImageKind::D64 { tracks } => {
                // fsimage_dxx_write_half_track (no extending, no error map)
                let track = half_track / 2;
                if track < 1 || track > tracks {
                    return;
                }
                let n = SECTORS[speed_zone(track)];
                let base = d64_offset(track, 0);
                for sector in 0..n {
                    let mut buf = [0u8; 256];
                    let _ = gcr_read_sector(raw, &mut buf, sector as u8);
                    self.data[base + sector * 256..base + sector * 256 + 256].copy_from_slice(&buf);
                }
                self.dirty = true;
            }
            ImageKind::D81 => {} // drive1581.rs writes sectors
        }
    }
}

/// G64 to GCR half tracks (fsimage_read_gcr_image).
pub fn g64_to_gcr(g: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let num = g[9] as usize;
    if num > MAX_HALF_TRACKS {
        return Err("G64: too many half tracks".into());
    }
    let maxlen = u16::from_le_bytes([g[10], g[11]]) as usize;
    let le32 = |o: usize| -> usize { if o + 4 <= g.len() { u32::from_le_bytes([g[o], g[o + 1], g[o + 2], g[o + 3]]) as usize } else { 0 } };
    let mut half = vec![Vec::new(); MAX_HALF_TRACKS];
    for ht in 0..MAX_HALF_TRACKS {
        let raw_size = RAW_TRACK_SIZE[speed_zone((ht + 2) / 2)];
        if ht < num {
            let off = le32(12 + ht * 4);
            if off != 0 {
                if off + 2 > g.len() {
                    return Err("G64: track offset past end".into());
                }
                let len = u16::from_le_bytes([g[off], g[off + 1]]) as usize;
                if len < 1 || len > maxlen || off + 2 + len > g.len() {
                    return Err(format!("G64: track length {} not supported", len));
                }
                half[ht] = g[off + 2..off + 2 + len].to_vec();
            } else {
                half[ht] = vec![0x55; raw_size];
            }
        } else {
            half[ht] = vec![0; raw_size];
        }
    }
    Ok(half)
}

/// fsimage_gcr_write_half_track. Returns true if the file changed.
fn g64_write_half_track(g: &mut Vec<u8>, half_track: usize, raw: &[u8]) -> bool {
    let num = g[9] as usize;
    let maxlen = u16::from_le_bytes([g[10], g[11]]) as usize;
    if half_track < 2 || half_track - 2 >= num || raw.len() > maxlen {
        return false;
    }
    let slot = 12 + (half_track - 2) * 4;
    let mut off = u32::from_le_bytes([g[slot], g[slot + 1], g[slot + 2], g[slot + 3]]) as usize;
    let extend = off == 0;
    if extend {
        off = g.len();
    }
    let end = off + 2 + maxlen;
    if g.len() < end {
        g.resize(end, 0);
    }
    g[off..off + 2].copy_from_slice(&(raw.len() as u16).to_le_bytes());
    g[off + 2..off + 2 + raw.len()].copy_from_slice(raw);
    for b in &mut g[off + 2 + raw.len()..end] {
        *b = 0;
    }
    if extend {
        g[slot..slot + 4].copy_from_slice(&(off as u32).to_le_bytes());
        let sp = 12 + (half_track - 2 + num) * 4;
        let zone = speed_zone(half_track / 2) as u32;
        g[sp..sp + 4].copy_from_slice(&zone.to_le_bytes());
    }
    true
}

/// gcr_find_sync: bit position just after a sync mark, scanning `s` bits from `p`.
fn gcr_find_sync(raw: &[u8], mut p: usize, mut s: usize) -> Option<usize> {
    if raw.is_empty() {
        return None;
    }
    let mut w: u32 = 0;
    let mut b: u32 = (raw[p >> 3] as u32) << (p & 7);
    while s > 0 {
        s -= 1;
        if b & 0x80 != 0 {
            w = (w << 1) | 1;
        } else if !w & 0x3ff != 0 {
            w <<= 1;
        } else {
            return Some(p);
        }
        if !p & 7 != 0 {
            p += 1;
            b <<= 1;
        } else {
            p += 1;
            if p >= raw.len() * 8 {
                p = 0;
            }
            b = raw[p >> 3] as u32;
        }
    }
    None
}

fn gcr_5_to_4(src: &[u8; 5], dest: &mut [u8]) {
    let mut t: u32 = src[0] as u32;
    t <<= 13;
    let mut i = 5;
    for k in 0..4 {
        t |= (src[1 + k] as u32) << i;
        let mut d = FROM_GCR[((t >> 16) & 0x1f) as usize] << 4;
        t <<= 5;
        d |= FROM_GCR[((t >> 16) & 0x1f) as usize];
        t <<= 5;
        dest[k] = d;
        i += 2;
    }
}

fn gcr_decode_block(raw: &[u8], p: usize, buf: &mut [u8], num: usize) {
    let shift = p & 7;
    let mut o = p >> 3;
    let mut b: u8 = ((raw[o] as u32) << shift) as u8;
    for i in 0..num {
        let mut g = [0u8; 5];
        for j in 0..5 {
            o += 1;
            if o >= raw.len() {
                o = 0;
            }
            if shift != 0 {
                g[j] = b | ((((raw[o] as u32) << shift) >> 8) as u8);
                b = ((raw[o] as u32) << shift) as u8;
            } else {
                g[j] = b;
                b = raw[o];
            }
        }
        gcr_5_to_4(&g, &mut buf[i * 4..i * 4 + 4]);
    }
}

fn gcr_find_sector_header(raw: &[u8], sector: u8) -> Option<usize> {
    let mut p = Some(0usize);
    let mut p2: Option<usize> = None;
    loop {
        p = gcr_find_sync(raw, p?, raw.len() * 8);
        let pp = p?;
        if p2 == Some(pp) {
            return None;
        }
        if p2.is_none() {
            p2 = Some(pp);
        }
        let mut h = [0u8; 4];
        gcr_decode_block(raw, pp, &mut h, 1);
        if h[0] == 0x08 && h[2] == sector {
            return Some(pp);
        }
    }
}

/// gcr_read_sector. Returns false when the sector could not be read cleanly
/// (the buffer then holds whatever was decoded, as in VICE).
pub fn gcr_read_sector(raw: &[u8], data: &mut [u8; 256], sector: u8) -> bool {
    let Some(p) = gcr_find_sector_header(raw, sector) else { return false };
    let Some(p) = gcr_find_sync(raw, p, 500 * 8) else { return false };
    let mut buf = [0u8; 260];
    gcr_decode_block(raw, p, &mut buf, 65);
    let mut b = buf[257];
    for i in 0..256 {
        data[i] = buf[i + 1];
        b ^= data[i];
    }
    buf[0] == 0x07 && b == 0
}

// ---------------------------------------------------------------- drive

const BRA_BYTE_READY: u8 = 0x02;
const BRA_MOTOR_ON: u8 = 0x04;
const WOBBLE_FREQ: u64 = 5000;
const WOBBLE_AMP: i32 = 2000;
const ROT_SPEED_BPS: [u64; 4] = [250000, 266667, 285714, 307692];

// glibc's sinf, as VICE uses it (the drive's speed wobble is integrated in
// float, so the exact sinf matters for matching VICE bit for bit on Linux)
#[cfg(not(target_arch = "wasm32"))]
extern "C" {
    fn sinf(x: f32) -> f32;
}
#[cfg(target_arch = "wasm32")]
unsafe fn sinf(x: f32) -> f32 {
    x.sin()
}

/// Everything in the drive except its CPU registers. The VIA, GCR and
/// rotation parts are the 1541's; a 1581 has `c1581` instead.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct DriveHw {
    #[serde(with = "crate::snap::boxbytes")]
    pub ram: Box<[u8; 0x800]>,
    #[serde(skip, default = "crate::snap::zeros")]
    pub rom: Box<[u8; 0x4000]>,
    pub via1: Via,
    pub via2: Via,
    pub clk: u64,
    cpu_last_data: u8,
    // interrupt bookkeeping
    irq_line: bool,
    irq_clk: u64,
    irq_released_clk: u64,
    // disk
    pub gcr: Vec<Vec<u8>>,
    pub image_loaded: bool,
    /// Drive event log (motor, head steps, zone, ATN); None = off.
    pub log: Option<std::collections::VecDeque<(u64, String)>>,
    pub read_only: bool,
    pub current_half_track: usize,
    pub head_offset: usize,
    track_size: usize,
    rot_accum: u32,
    // rotation_1541_gcr state (the "complicated" path: G64, or after a write)
    pub complicated: bool,
    ue7_dcba: u32,
    ue7_counter: u32,
    uf4_counter: u32,
    fr_randcount: u32,
    filter_counter: i64,
    filter_state: u32,
    filter_last_state: u32,
    write_flux: u8,
    so_delay: i64,
    cycle_index: u32,
    ref_advance: u64,
    xor_shift32: u32,
    req_ref_cycles: u64,
    dirty_track: bool,
    /// The attached image file (for saving writes back).
    pub image: Option<DiskImage>,
    rot_last_clk: u64,
    last_read_data: u32,
    last_write_data: u8,
    bit_counter: u32,
    speed_zone: usize,
    pub byte_ready_active: u8,
    pub byte_ready_edge: bool,
    byte_ready_level: bool,
    read_write_mode: u8,
    pub gcr_read: u8,
    gcr_write_value: u8,
    wobble_sin_count: f32,
    wobble_factor: i32,
    rpm: u64,
    set_overflow: bool,
    pub led: bool,
    pub motor: bool,
    /// Set if the disk was written to (GCR data changed).
    pub dirty: bool,
    /// The 1581's hardware, when the unit is one.
    pub c1581: Option<Box<Hw1581>>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Drive {
    pub cpu: Cpu,
    pub hw: DriveHw,
    stop_clk: u64,
    accum: u64,
    last_clk: u64,
    sync_factor: u64,
    pub reset_pending: bool,
    /// Optional instruction trace: (pc, a, x, y, sp, p, drive clk at fetch).
    pub trace: Option<Vec<(u16, u8, u8, u8, u8, u8, u64)>>,
    /// Drive breakpoints (PCs). Checked before each drive instruction.
    pub breaks: Vec<u16>,
    /// Set when a drive breakpoint was reached: (pc, drive clk).
    pub break_hit: Option<(u16, u64)>,
    resume_skip: bool,
}

struct DriveBus<'a> {
    hw: &'a mut DriveHw,
    iec: &'a mut Iec,
}

impl DriveHw {
    fn rotate(&mut self) {
        if self.byte_ready_active & BRA_MOTOR_ON == 0 {
            self.req_ref_cycles = 0;
            return;
        }
        // wobble: rotation_do_wobble as in VICE 3.7.1 (the reference build):
        // freq 5000, amplitude 2000, all in float
        let cycles = self.clk.wrapping_sub(self.rot_last_clk);
        let add = (cycles.wrapping_mul(WOBBLE_FREQ) as f32) / 10000000000.0f32;
        self.wobble_sin_count += add;
        if self.wobble_sin_count as f64 > 2.0 * std::f64::consts::PI {
            self.wobble_sin_count = (self.wobble_sin_count as f64 - 2.0 * std::f64::consts::PI) as f32;
        }
        let s = unsafe { sinf(self.wobble_sin_count) };
        self.wobble_factor = (WOBBLE_AMP as f32 * s) as i32;
        if self.complicated {
            self.rotate_gcr_cycle();
        } else {
            self.rotate_simple();
        }
    }

    // ---- rotation_1541_gcr_cycle / rotation_1541_gcr (VICE 3.7.1) ----------

    fn read_next_bit(&mut self) -> bool {
        if !self.image_loaded {
            return false;
        }
        let off = self.head_offset;
        let mut n = off + 1;
        if n >= self.track_size << 3 {
            n = 0;
        }
        self.head_offset = n;
        let t = &self.gcr[self.current_half_track - 2];
        if t.is_empty() {
            return false;
        }
        (t[off >> 3] >> ((!off) & 7)) & 1 != 0
    }

    fn random_next_uint(&mut self) -> u32 {
        self.xor_shift32 ^= self.xor_shift32 << 13;
        self.xor_shift32 ^= self.xor_shift32 >> 17;
        self.xor_shift32 ^= self.xor_shift32 << 5;
        self.xor_shift32
    }

    fn rotate_gcr_cycle(&mut self) {
        let one_rotation: u64 = 200000;
        let mut cpu_cycles = self.clk.wrapping_sub(self.rot_last_clk);
        self.rot_last_clk = self.clk;
        while cpu_cycles > one_rotation * 2 {
            cpu_cycles -= one_rotation;
        }
        let mut ref_cycles = cpu_cycles << 4;
        let mut ref_advance_cycles = self.req_ref_cycles;
        self.req_ref_cycles = 0;
        ref_advance_cycles &= 15;
        ref_cycles += ref_advance_cycles;
        if ref_cycles > 0 {
            if ref_cycles > self.ref_advance {
                ref_cycles -= self.ref_advance;
                self.ref_advance = ref_advance_cycles;
                self.rotate_gcr(ref_cycles);
            } else {
                self.ref_advance -= ref_cycles;
            }
        }
    }

    fn rotate_gcr(&mut self, mut ref_cycles: u64) {
        let mut tmp: u64 = 30000;
        let clk_ref_per_rev: i64 = 16000000 / (300 / 60);
        tmp *= clk_ref_per_rev as u64;
        tmp /= self.rpm;
        let clk_ref_per_rev = (tmp as i64 + self.wobble_factor as i64) as i32;
        let count_new_bitcell: u32 = clk_ref_per_rev as u32; // cyc_act_frv = 1
        let mut cyc_sum_frv: u32 = 8 * self.track_size as u32;
        if cyc_sum_frv == 0 {
            cyc_sum_frv = 1;
        }
        let reading = self.read_write_mode != 0;
        while ref_cycles > 0 {
            let mut todo: u64 = 1;
            let delta = count_new_bitcell.wrapping_sub(self.rot_accum) as i32;
            if delta > 0 && (cyc_sum_frv << 1) <= delta as u32 {
                todo = (delta as u32 / cyc_sum_frv) as u64;
                if ref_cycles < todo {
                    todo = ref_cycles;
                }
                if self.ue7_counter < 16 && ((16 - self.ue7_counter) as u64) < todo {
                    todo = (16 - self.ue7_counter) as u64;
                }
                if reading {
                    if self.filter_counter < 40 && ((40 - self.filter_counter) as u64) < todo {
                        todo = (40 - self.filter_counter) as u64;
                    }
                    if self.fr_randcount > 0 && (self.fr_randcount as u64) < todo {
                        todo = self.fr_randcount as u64;
                    }
                }
                if self.so_delay > 0 && (self.so_delay as u64) < todo {
                    todo = self.so_delay as u64;
                }
            }
            if self.so_delay != 0 {
                self.so_delay -= todo as i64;
                if self.so_delay == 0 {
                    self.byte_ready_edge = true;
                    self.byte_ready_level = true;
                }
            }
            if reading {
                // 2.5 us flux filter
                self.filter_counter += todo as i64;
                if self.filter_counter >= 40 && self.filter_last_state != self.filter_state {
                    self.filter_last_state = self.filter_state;
                    self.ue7_counter = self.ue7_dcba;
                    self.uf4_counter = 0;
                    self.fr_randcount = ((self.random_next_uint() >> 16) % 31) + 289;
                } else {
                    self.fr_randcount = self.fr_randcount.wrapping_sub(todo as u32);
                    if self.fr_randcount == 0 {
                        self.ue7_counter = self.ue7_dcba;
                        self.uf4_counter = 0;
                        self.fr_randcount = ((self.random_next_uint() >> 16) % 367) + 33;
                    }
                }
                self.ue7_counter += todo as u32;
                if self.ue7_counter == 16 {
                    self.ue7_counter = self.ue7_dcba;
                    self.uf4_counter = (self.uf4_counter + 1) & 0xf;
                    if self.uf4_counter & 3 == 2 {
                        self.last_read_data = ((self.last_read_data << 1) & 0x3fe) | (((self.uf4_counter + 0x1c) >> 4) & 1);
                        self.write_flux = self.last_write_data & 0x80;
                        self.last_write_data <<= 1;
                        if self.last_read_data == 0x3ff {
                            self.bit_counter = 0;
                        } else {
                            self.bit_counter += 1;
                            if self.bit_counter == 8 {
                                self.bit_counter = 0;
                                self.gcr_read = self.last_read_data as u8;
                                self.last_write_data = self.gcr_read;
                                if self.byte_ready_active & BRA_BYTE_READY != 0 {
                                    self.so_delay = 16 - (self.cycle_index.wrapping_add(todo as u32 - 1) & 15) as i64;
                                    if self.so_delay < 10 {
                                        self.so_delay += 16;
                                    }
                                }
                            }
                        }
                    }
                }
                self.rot_accum = (self.rot_accum as u64 + cyc_sum_frv as u64 * todo) as u32;
                if self.rot_accum >= count_new_bitcell {
                    self.rot_accum -= count_new_bitcell;
                    if self.read_next_bit() {
                        self.filter_counter = 39;
                        self.filter_state ^= 1;
                    }
                }
            } else {
                self.rot_accum = (self.rot_accum as u64 + cyc_sum_frv as u64 * todo) as u32;
                if self.rot_accum >= count_new_bitcell {
                    self.rot_accum -= count_new_bitcell;
                }
                self.ue7_counter += todo as u32;
                if self.ue7_counter == 16 {
                    self.ue7_counter = self.ue7_dcba;
                    self.uf4_counter = (self.uf4_counter + 1) & 0xf;
                    if self.uf4_counter & 3 == 2 {
                        self.last_read_data = ((self.last_read_data << 1) & 0x3fe) | (((self.uf4_counter + 0x1c) >> 4) & 1);
                        let v = self.last_write_data & 0x80 != 0;
                        self.write_next_bit(v);
                        self.last_write_data <<= 1;
                        self.rot_accum = cyc_sum_frv * 2;
                        self.bit_counter += 1;
                        if self.bit_counter == 8 {
                            self.bit_counter = 0;
                            self.last_write_data = self.gcr_write_value;
                            if self.byte_ready_active & BRA_BYTE_READY != 0 {
                                self.so_delay = 16 - (self.cycle_index.wrapping_add(todo as u32 - 1) & 15) as i64;
                                if self.so_delay < 10 {
                                    self.so_delay += 16;
                                }
                            }
                        }
                    }
                }
            }
            self.cycle_index = self.cycle_index.wrapping_add(todo as u32);
            ref_cycles -= todo;
        }
    }

    /// drive_gcr_data_writeback: save a written track into the image file bytes.
    pub fn writeback(&mut self) {
        if !self.dirty_track {
            return;
        }
        self.dirty_track = false;
        let ht = self.current_half_track;
        if let Some(img) = self.image.as_mut() {
            if let ImageKind::D64 { tracks } = img.kind {
                if ht > tracks * 2 + 1 || ht / 2 > tracks {
                    return;
                }
            }
            let raw = self.gcr[ht - 2].clone();
            img.write_half_track(ht, &raw);
        }
    }

    fn rotate_simple(&mut self) {
        let clk = self.clk;
        let mut delta = clk.wrapping_sub(self.rot_last_clk);
        self.rot_last_clk = clk;
        let mut tmp: i64 = 1_000_000;
        tmp += (self.wobble_factor as i64 * 1_000_000) / 3_200_000;
        let tmp = (tmp as u64 * 30000) / self.rpm;
        let rpmscale = tmp;
        let mut bits_moved: u64 = 0;
        while delta > 0 {
            let td = delta.min(1000);
            delta -= td;
            let acc = self.rot_accum as u64 + ROT_SPEED_BPS[self.speed_zone] * td;
            bits_moved += acc / rpmscale;
            self.rot_accum = (acc % rpmscale) as u32;
        }
        if self.read_write_mode != 0 {
            let mut off = self.head_offset;
            let mut lrd: u32 = self.last_read_data << 7;
            let mut bc = self.bit_counter;
            let track = &self.gcr[self.current_half_track - 2];
            let have = self.image_loaded && !track.is_empty();
            let mut byte: u32 = if have { (track[off >> 3] as u32) << (off & 7) } else { 0 };
            while bits_moved != 0 {
                bits_moved -= 1;
                byte <<= 1;
                off += 1;
                if off & 7 == 0 {
                    if off >> 3 >= self.track_size {
                        off = 0;
                    }
                    byte = if have { track[off >> 3] as u32 } else { 0 };
                }
                lrd <<= 1;
                lrd |= byte & 0x80;
                self.last_write_data <<= 1;
                if !lrd & 0x1ff80 != 0 {
                    bc += 1;
                    if bc == 8 {
                        bc = 0;
                        self.gcr_read = (lrd >> 7) as u8;
                        self.last_write_data = self.gcr_read;
                        if self.byte_ready_active & BRA_BYTE_READY != 0 {
                            self.byte_ready_edge = true;
                            self.byte_ready_level = true;
                        }
                    }
                } else {
                    bc = 0;
                }
            }
            self.last_read_data = (lrd >> 7) & 0x3ff;
            self.bit_counter = bc;
            self.head_offset = off;
            if self.gcr_read == 0 {
                self.gcr_read = 0x11;
            }
        } else {
            // writing
            while bits_moved != 0 {
                bits_moved -= 1;
                self.last_read_data = (self.last_read_data << 1) & 0x3fe;
                if self.last_read_data & 0xf == 0 {
                    self.last_read_data |= 1;
                }
                let bit = self.last_write_data & 0x80 != 0;
                self.write_next_bit(bit);
                self.last_write_data <<= 1;
                self.bit_counter += 1;
                if self.bit_counter == 8 {
                    self.bit_counter = 0;
                    self.last_write_data = self.gcr_write_value;
                    if self.byte_ready_active & BRA_BYTE_READY != 0 {
                        self.byte_ready_edge = true;
                        self.byte_ready_level = true;
                    }
                }
            }
            // VICE: from now on the slow, exact GCR path is used
            self.complicated = true;
        }
    }

    fn write_next_bit(&mut self, v: bool) {
        if !self.image_loaded {
            return;
        }
        let off = self.head_offset;
        let byte = off >> 3;
        let bit = (!off) & 7;
        let mut n = off + 1;
        if n >= self.track_size << 3 {
            n = 0;
        }
        self.head_offset = n;
        let t = &mut self.gcr[self.current_half_track - 2];
        if t.is_empty() {
            return;
        }
        self.dirty = true;
        self.dirty_track = true;
        if v {
            t[byte] |= 1 << bit;
        } else {
            t[byte] &= !(1 << bit);
        }
    }

    fn sync_found(&self) -> u8 {
        if self.read_write_mode == 0 {
            return 0x80;
        }
        if self.last_read_data == 0x3ff {
            0
        } else {
            0x80
        }
    }

    pub fn set_half_track(&mut self, num: usize) {
        let num = num.clamp(2, MAX_HALF_TRACKS);
        self.current_half_track = num;
        let new_size = self.gcr[num - 2].len();
        if self.track_size != 0 {
            self.head_offset = (self.head_offset * new_size) / self.track_size;
        } else {
            self.head_offset = 0;
        }
        self.track_size = new_size;
    }

    /// Add an entry to the drive event log (when enabled).
    pub fn note(&mut self, what: String) {
        let clk = self.clk;
        if let Some(l) = self.log.as_mut() {
            if l.len() >= 4096 {
                l.pop_front();
            }
            l.push_back((clk, what));
        }
    }

    fn move_head(&mut self, step: i32) {
        self.writeback();
        let n = (self.current_half_track as i32 + step).max(0) as usize;
        self.set_half_track(n);
        if self.log.is_some() {
            let h = self.current_half_track;
            self.note(format!("head {}{}", h / 2, if h & 1 != 0 { ".5" } else { "" }));
        }
    }

    // --- VIA glue -----------------------------------------------------------

    fn apply_via2(&mut self, fx: ViaEffects) {
        if let Some(state) = fx.ca2 {
            // byte ready enable
            let cur = (self.byte_ready_active >> 1) & 1 != 0;
            if state != cur {
                self.rotate();
                self.byte_ready_active &= !BRA_BYTE_READY;
                if state {
                    self.byte_ready_active |= BRA_BYTE_READY;
                }
                if self.byte_ready_edge {
                    self.set_overflow = true;
                    self.byte_ready_edge = false;
                }
            }
        }
        if let Some(state) = fx.cb2 {
            let cur = (self.read_write_mode >> 5) & 1 != 0;
            if state != cur {
                self.rotate();
                self.read_write_mode = if state { 0x20 } else { 0 };
            }
        }
        if fx.pcr_written {
            self.rotate();
        }
        if let Some((byte, _)) = fx.pra_written {
            self.rotate();
            self.gcr_write_value = byte;
            self.byte_ready_level = false;
        }
        if let Some((byte, old)) = fx.prb_written {
            self.rotate();
            self.led = byte & 8 != 0;
            let track_number = self.current_half_track as i32 - 2;
            let new_pos = (byte & 3) as i32;
            let old_pos = track_number & 3;
            let mut step = (new_pos - old_pos) & 3;
            if step == 3 {
                step = -1;
            }
            if byte & 4 != 0 && (step == 1 || step == -1) {
                self.move_head(step);
            }
            if (old ^ byte) & 0x60 != 0 {
                self.speed_zone = ((byte >> 5) & 3) as usize;
                self.ue7_dcba = self.speed_zone as u32 & 3;
                if self.log.is_some() {
                    self.note(format!("zone {}", self.speed_zone));
                }
            }
            if (old ^ byte) & BRA_MOTOR_ON != 0 {
                self.byte_ready_active = (self.byte_ready_active & !BRA_MOTOR_ON) | (byte & BRA_MOTOR_ON);
                self.motor = byte & BRA_MOTOR_ON != 0;
                if self.log.is_some() {
                    self.note(if self.motor { "motor on".into() } else { "motor off".into() });
                }
                if byte & BRA_MOTOR_ON != 0 {
                    self.rot_last_clk = self.clk;
                    self.cycle_index = 0;
                } else if self.byte_ready_edge {
                    self.set_overflow = true;
                    self.byte_ready_edge = false;
                }
                if new_pos != old_pos && byte & 4 != 0 {
                    self.move_head(step);
                }
            }
            self.byte_ready_level = false;
        }
    }

    fn apply_via1(&mut self, fx: ViaEffects, iec: &mut Iec) {
        if let Some((byte, old)) = fx.prb_written {
            if byte != old {
                iec.drv_data8 = !byte;
                iec.update_drv_bus();
                iec.update_ports();
            }
        }
    }

    fn update_irq(&mut self) {
        if let Some(u) = self.c1581.as_ref() {
            let on = u.cia.irq_out;
            if on && !self.irq_line {
                self.irq_clk = u.cia.irq_changed_clk;
            } else if !on && self.irq_line {
                self.irq_released_clk = self.clk;
            }
            self.irq_line = on;
            return;
        }
        let on = self.via1.irq || self.via2.irq;
        if on && !self.irq_line {
            // first source: the line goes active at that source's clock
            let c = match (self.via1.irq, self.via2.irq) {
                (true, true) => self.via1.irq_clk.min(self.via2.irq_clk),
                (true, false) => self.via1.irq_clk,
                _ => self.via2.irq_clk,
            };
            self.irq_clk = c;
        } else if !on && self.irq_line {
            self.irq_released_clk = self.clk;
        }
        self.irq_line = on;
    }

    fn read_1581(&mut self, addr: u16, iec: &Iec) -> u8 {
        let u = self.c1581.as_mut().unwrap();
        match addr >> 13 {
            0 => u.ram[addr as usize],
            2 => match addr & 0xf {
                0 => u.pa(),
                1 => u.pb(iec.drv_port, self.read_only),
                _ => u.cia.read(addr, self.clk),
            },
            3 => {
                let t0 = u.wd.fdd.track;
                let v = u.wd.load(addr, self.clk, &mut self.image);
                let t = u.wd.fdd.track;
                self.after_wd(t0, t);
                v
            }
            4.. => u.rom[addr as usize & 0x7fff],
            _ => (addr >> 8) as u8,
        }
    }

    /// What the rest of VERA64 watches: the head position and unsaved writes.
    fn after_wd(&mut self, t0: usize, t: usize) {
        self.dirty |= self.c1581.as_ref().unwrap().wd.fdd.dirty();
        self.current_half_track = (t + 1) * 2;
        if t0 != t && self.log.is_some() {
            self.note(format!("track {}", t + 1));
        }
    }

    fn write_1581(&mut self, addr: u16, v: u8, iec: &mut Iec) {
        let u = self.c1581.as_mut().unwrap();
        match addr >> 13 {
            0 => u.ram[addr as usize] = v,
            2 => {
                u.cia.write(addr, v, self.clk);
                let (pa, pb) = (u.cia.pa_out(), u.cia.pb_out());
                if pa != u.cia.old_pa {
                    u.cia.old_pa = pa;
                    u.wd.fdd.head = (pa & 1 == 0) as usize;
                    let motor = pa & 4 == 0;
                    u.wd.fdd.motor = motor;
                    self.led = pa & 0x40 != 0;
                    if motor != self.motor {
                        self.motor = motor;
                        if self.log.is_some() {
                            self.note(if motor { "motor on".into() } else { "motor off".into() });
                        }
                    }
                }
                let u = self.c1581.as_mut().unwrap();
                if pb != u.cia.old_pb {
                    u.cia.old_pb = pb;
                    iec.drv_data8 = !pb;
                    iec.update_drv_bus();
                    iec.update_ports();
                }
            }
            3 => {
                // VICE: a store lands after CLK has moved on
                let t0 = u.wd.fdd.track;
                u.wd.store(addr, v, self.clk + 1, &mut self.image);
                let t = u.wd.fdd.track;
                let cmd = (addr & 3 == 0 && self.log.is_some()).then(|| format!("{:?} track {} sector {} side {}", u.wd.command, u.wd.track, u.wd.sector, u.wd.fdd.head ^ 1));
                self.after_wd(t0, t);
                if let Some(c) = cmd {
                    self.note(c);
                }
            }
            _ => {}
        }
        self.update_irq();
    }

    fn read(&mut self, addr: u16, iec: &mut Iec) -> u8 {
        if self.c1581.is_some() {
            return self.read_1581(addr, iec);
        }
        let a = addr as usize;
        let v = if a & 0x8000 != 0 {
            self.rom[a & 0x3fff]
        } else {
            match a & 0x1fff {
                0x0000..=0x07ff => self.ram[a & 0x7ff],
                0x1800..=0x1bff => {
                    let clk = self.clk;
                    let mut fx = ViaEffects::default();
                    let drv_port = iec.drv_port;
                    let (pra, ddra) = (self.via1.regs[VIA_PRA], self.via1.regs[VIA_DDRA]);
                    let v = self.via1.read(a & 0xf, clk, &mut fx, || (pra & ddra) | !ddra, || (drv_port ^ 0x85) | 0x1a);
                    self.apply_via1(fx, iec);
                    v
                }
                0x1c00..=0x1fff => {
                    let clk = self.clk;
                    let mut fx = ViaEffects::default();
                    let r = a & 0xf;
                    // port reads bring the disk up to date first
                    if r == VIA_PRA || r == VIA_PRA_NHS || r == VIA_PRB {
                        // IF: add bus read delay (BUS_READ_DELAY)
                        self.req_ref_cycles = 14;
                        self.rotate();
                        self.req_ref_cycles = 0;
                        self.byte_ready_level = false;
                    }
                    let gcr_read = self.gcr_read;
                    let ddra = self.via2.regs[VIA_DDRA];
                    let pra = self.via2.regs[VIA_PRA];
                    let wp = if !self.image_loaded || !self.read_only { 0x10 } else { 0 };
                    let sync = self.sync_found();
                    let v = self.via2.read(r, clk, &mut fx, || (gcr_read & !ddra) | (pra & ddra), || sync | wp | 0x6f);
                    self.apply_via2(fx);
                    v
                }
                _ => self.cpu_last_data,
            }
        };
        self.cpu_last_data = v;
        v
    }

    fn write(&mut self, addr: u16, v: u8, iec: &mut Iec) {
        if self.c1581.is_some() {
            return self.write_1581(addr, v, iec);
        }
        let a = addr as usize;
        self.cpu_last_data = v;
        if a & 0x8000 != 0 {
            return;
        }
        match a & 0x1fff {
            0x0000..=0x07ff => self.ram[a & 0x7ff] = v,
            0x1800..=0x1bff => {
                let clk = self.clk;
                let mut fx = ViaEffects::default();
                self.via1.store(a & 0xf, v, clk, &mut fx);
                self.apply_via1(fx, iec);
            }
            0x1c00..=0x1fff => {
                let clk = self.clk;
                let mut fx = ViaEffects::default();
                self.via2.store(a & 0xf, v, clk, &mut fx);
                // VICE calls the port callbacks after CLK_ADD, so the disk
                // is rotated (and rotation_begins stamped) one cycle later
                self.clk += 1;
                self.apply_via2(fx);
                self.clk -= 1;
            }
            _ => {}
        }
        self.update_irq();
    }

    pub fn peek(&self, addr: u16) -> u8 {
        let a = addr as usize;
        if let Some(u) = self.c1581.as_ref() {
            return match addr >> 13 {
                0 => u.ram[a],
                2 if a & 0xf == 0 => u.pa(),
                2 => u.cia.peek(addr),
                3 => u.wd.peek(addr),
                4.. => u.rom[a & 0x7fff],
                _ => (addr >> 8) as u8,
            };
        }
        if a & 0x8000 != 0 {
            return self.rom[a & 0x3fff];
        }
        match a & 0x1fff {
            0x0000..=0x07ff => self.ram[a & 0x7ff],
            0x1800..=0x1bff => self.via1.peek(a & 0xf, self.clk),
            0x1c00..=0x1fff => self.via2.peek(a & 0xf, self.clk),
            _ => self.cpu_last_data,
        }
    }

    #[inline]
    fn tick(&mut self) {
        self.clk += 1;
        let c = self.clk;
        if let Some(u) = self.c1581.as_mut() {
            u.cia.tick(c);
            self.update_irq();
            return;
        }
        self.via1.run_alarms(c);
        self.via2.run_alarms(c);
        self.update_irq();
    }
}

impl Bus for DriveBus<'_> {
    #[inline]
    fn read(&mut self, addr: u16) -> u8 {
        let v = self.hw.read(addr, self.iec);
        self.hw.update_irq();
        self.hw.tick();
        v
    }
    #[inline]
    fn write(&mut self, addr: u16, val: u8) {
        self.hw.write(addr, val, self.iec);
        self.hw.tick();
    }
    fn irq_ready(&self, extra: u64) -> bool {
        let pending = self.hw.irq_line || self.hw.clk < self.hw.irq_released_clk + 3;
        pending && self.hw.clk >= self.hw.irq_clk + 2 + extra
    }
    fn nmi_ready(&self, _extra: u64) -> bool {
        false
    }
    fn nmi_hijack(&self) -> bool {
        false
    }
    fn nmi_ack(&mut self) {}
    fn so_poll(&mut self) -> bool {
        self.hw.rotate();
        if self.hw.byte_ready_edge {
            self.hw.byte_ready_edge = false;
            true
        } else {
            false
        }
    }
    fn so_cleared(&mut self) {
        self.hw.rotate();
        self.hw.byte_ready_edge = false;
    }
    fn take_overflow(&mut self) -> bool {
        std::mem::take(&mut self.hw.set_overflow)
    }
}

impl Drive {
    fn sync_factor_for(clock: u32) -> u64 {
        (65536.0f64 * (1_000_000.0 / clock as f64)).floor() as u64
    }

    /// drive_set_machine_parameter: the C64's clock rate (PAL or NTSC).
    pub fn set_machine_clock(&mut self, clock: u32) {
        // a 1581 runs at 2 MHz
        let mhz = if self.hw.c1581.is_some() { 2 } else { 1 };
        self.sync_factor = Self::sync_factor_for(clock) * mhz;
    }

    /// The drive its DOS ROM belongs to: 16 KB is a 1541, 32 KB a 1581.
    pub fn new(rom: &[u8]) -> Result<Self, String> {
        let mut r = Box::new([0u8; 0x4000]);
        let c1581 = match rom.len() {
            0x4000 => {
                r.copy_from_slice(rom);
                None
            }
            0x8000 => Some(Box::new(Hw1581::new(rom))),
            n => return Err(format!("a drive ROM is 16384 bytes (1541) or 32768 (1581), got {}", n)),
        };
        // no disk: no track data at all (VICE: an empty GCR image)
        let gcr = vec![Vec::new(); MAX_HALF_TRACKS];
        let hw = DriveHw {
            ram: Box::new([0; 0x800]),
            rom: r,
            via1: Via::new(),
            via2: Via::new(),
            clk: 0,
            cpu_last_data: 0,
            irq_line: false,
            irq_clk: 0,
            irq_released_clk: 0,
            gcr,
            image_loaded: false,
            log: None,
            read_only: false,
            current_half_track: 36,
            head_offset: 0,
            track_size: 0,
            rot_accum: 0,
            complicated: false,
            ue7_dcba: 0,
            ue7_counter: 0,
            uf4_counter: 0,
            fr_randcount: 0,
            filter_counter: 0,
            filter_state: 0,
            filter_last_state: 0,
            write_flux: 0,
            so_delay: 0,
            cycle_index: 0,
            ref_advance: 0,
            xor_shift32: 0x1234abcd,
            req_ref_cycles: 0,
            dirty_track: false,
            image: None,
            rot_last_clk: 0,
            last_read_data: 0,
            last_write_data: 0,
            bit_counter: 0,
            speed_zone: 0,
            byte_ready_active: 0,
            byte_ready_edge: true,
            byte_ready_level: true,
            read_write_mode: 1,
            gcr_read: 0,
            gcr_write_value: 0x55,
            wobble_sin_count: 0.0f32,
            wobble_factor: 0,
            rpm: 30000,
            set_overflow: false,
            led: false,
            motor: false,
            dirty: false,
            c1581,
        };
        // sync factor: floor(65536 * 1 MHz / CPU clock); PAL until set_machine_clock
        let sync_factor = Self::sync_factor_for(985_248);
        let mut cpu = Cpu::new();
        cpu.p = crate::cpu::FLAG_U | crate::cpu::FLAG_I | crate::cpu::FLAG_Z;
        let mut d = Drive { cpu, hw, stop_clk: 0, accum: 0, last_clk: 0, sync_factor, reset_pending: true, trace: None,
            breaks: Vec::new(), break_hit: None, resume_skip: false };
        if d.hw.c1581.is_some() {
            d.hw.current_half_track = 2;
            d.set_machine_clock(985_248);
        } else {
            d.hw.set_half_track(36);
        }
        Ok(d)
    }

    pub fn kind(&self) -> DriveKind {
        if self.hw.c1581.is_some() {
            DriveKind::C1581
        } else {
            DriveKind::C1541
        }
    }

    /// The DOS ROM this drive runs.
    pub fn rom(&self) -> &[u8] {
        match self.hw.c1581.as_ref() {
            Some(u) => &u.rom[..],
            None => &self.hw.rom[..],
        }
    }

    /// Put a DOS ROM of the same size back (snapshots don't hold ROMs).
    pub fn set_rom(&mut self, rom: &[u8]) {
        match self.hw.c1581.as_mut() {
            Some(u) => u.rom.copy_from_slice(rom),
            None => self.hw.rom.copy_from_slice(rom),
        }
    }

    /// Insert a disk image this drive can read: a 1541 takes .d64 and .g64
    /// (told apart by their contents), a 1581 takes .d81.
    pub fn attach_image(&mut self, d64: &[u8]) -> Result<(), String> {
        let need = DriveKind::for_image(d64)?;
        if need != self.kind() {
            return Err(format!("this disk image needs a {}; device 8 is a {}", need.name(), self.kind().name()));
        }
        if self.hw.c1581.is_some() {
            self.detach();
            let ro = self.hw.read_only;
            self.hw.image = Some(DiskImage { kind: ImageKind::D81, data: d64.to_vec(), dirty: false });
            self.hw.image_loaded = true;
            self.hw.dirty = false;
            self.hw.c1581.as_mut().unwrap().wd.fdd.attach(ro);
            return Ok(());
        }
        let (img, g) = DiskImage::parse(d64)?;
        self.hw.complicated = img.kind == ImageKind::G64;
        self.hw.image = Some(img);
        self.hw.dirty_track = false;
        self.hw.gcr = g;
        self.hw.image_loaded = true;
        self.hw.dirty = false;
        let t = self.hw.current_half_track;
        self.hw.track_size = 0;
        self.hw.set_half_track(t);
        Ok(())
    }

    /// The image file bytes with any writes saved back (flushes the current track).
    pub fn image_bytes(&mut self) -> Option<Vec<u8>> {
        self.flush();
        self.hw.image.as_ref().map(|i| i.data.clone())
    }

    /// Bring the image up to date with what was written.
    fn flush(&mut self) {
        if let Some(u) = self.hw.c1581.as_mut() {
            u.wd.fdd.flush(&mut self.hw.image);
            self.hw.dirty = false;
        } else {
            self.hw.writeback();
        }
    }

    pub fn detach(&mut self) {
        self.flush();
        self.hw.image = None;
        if let Some(u) = self.hw.c1581.as_mut() {
            u.wd.fdd.detach();
            self.hw.image_loaded = false;
            return;
        }
        self.hw.complicated = false;
        self.hw.image_loaded = false;
        self.hw.gcr = vec![Vec::new(); MAX_HALF_TRACKS];
        self.hw.track_size = 0;
    }

    /// Machine reset: like VICE drivecpu_reset + the reset taken on the
    /// next execute.
    pub fn reset(&mut self, main_clk: u64, iec: &mut Iec) {
        self.hw.clk = 0;
        // VICE resets the drive CPU's clock base 6 C64 cycles in (after the
        // C64's own reset sequence); verified against VICE drive traces
        self.last_clk = main_clk + 6;
        self.stop_clk = 0;
        self.accum = 0;
        self.reset_pending = true;
        iec.is1581 = self.hw.c1581.is_some();
        if iec.is1581 {
            self.hw.led = true;
            self.hw.irq_line = false;
            iec.update_drv_bus();
            iec.update_ports();
            return;
        }
        let mut fx = ViaEffects::default();
        self.hw.via1.reset(0, &mut fx);
        self.hw.apply_via1(fx, iec);
        let mut fx = ViaEffects::default();
        self.hw.via2.reset(0, &mut fx);
        self.hw.apply_via2(fx);
        self.hw.led = true;
    }

    fn do_reset(&mut self, iec: &mut Iec) {
        // cpu_reset(): drive clock to 6, rotation reset, VIAs reset
        self.hw.clk = 6;
        if let Some(u) = self.hw.c1581.as_mut() {
            u.reset(6);
            self.hw.led = true;
            self.hw.irq_line = false;
            let keep_p = self.cpu.p;
            self.cpu = Cpu::new();
            self.cpu.pc = u.rom[0x7ffc] as u16 | (u.rom[0x7ffd] as u16) << 8;
            self.cpu.p = (keep_p & !crate::cpu::FLAG_B) | crate::cpu::FLAG_I | crate::cpu::FLAG_U;
            self.cpu.set_no_poll();
            return;
        }
        self.hw.rot_accum = 0;
        // rotation_reset
        self.hw.xor_shift32 = 0x1234abcd;
        self.hw.ue7_counter = 0;
        self.hw.uf4_counter = 0;
        self.hw.fr_randcount = 0;
        self.hw.filter_counter = 0;
        self.hw.filter_state = 0;
        self.hw.filter_last_state = 0;
        self.hw.write_flux = 0;
        self.hw.so_delay = 0;
        self.hw.cycle_index = 0;
        self.hw.ref_advance = 0;
        self.hw.req_ref_cycles = 0;
        self.hw.last_read_data = 0;
        self.hw.last_write_data = 0;
        self.hw.bit_counter = 0;
        self.hw.rot_last_clk = 6;
        let clk = self.hw.clk;
        let mut fx = ViaEffects::default();
        self.hw.via1.reset(clk, &mut fx);
        self.hw.apply_via1(fx, iec);
        let mut fx = ViaEffects::default();
        self.hw.via2.reset(clk, &mut fx);
        self.hw.apply_via2(fx);
        self.hw.irq_line = false;
        let keep_p = self.cpu.p;
        self.cpu = Cpu::new();
        let l = self.hw.rom[0x3ffc];
        let h = self.hw.rom[0x3ffd];
        self.cpu.pc = l as u16 | (h as u16) << 8;
        // VICE: Z reads set at power-on (flag_z = 0); V set by VIA2 reset (set_ca2)
        self.cpu.p = (keep_p & !crate::cpu::FLAG_B) | crate::cpu::FLAG_I | crate::cpu::FLAG_U;
        if std::mem::take(&mut self.hw.set_overflow) {
            self.cpu.p |= crate::cpu::FLAG_V;
        }
        self.cpu.set_no_poll();
    }

    /// Run the drive up to main CPU clock `clk_value` (drivecpu_execute).
    pub fn execute(&mut self, clk_value: u64, iec: &mut Iec) {
        let cycles = clk_value.saturating_sub(self.last_clk);
        let mut c = cycles;
        while c != 0 {
            let t = c.min(0x10000);
            c -= t;
            self.accum += self.sync_factor * t;
            self.stop_clk += self.accum >> 16;
            self.accum &= 0xffff;
        }
        while self.hw.clk < self.stop_clk {
            if self.reset_pending {
                self.reset_pending = false;
                self.do_reset(iec);
                continue;
            }
            let (pc, a, x, y, sp, p) = (self.cpu.pc, self.cpu.a, self.cpu.x, self.cpu.y, self.cpu.sp, self.cpu.p);
            let c0 = self.hw.clk;
            if !self.breaks.is_empty() {
                if self.resume_skip {
                    self.resume_skip = false;
                } else if self.breaks.contains(&pc) {
                    // stop here; the cycles stay owed in stop_clk and are run
                    // on the next catch-up, so timing is unchanged
                    self.break_hit = Some((pc, c0));
                    self.resume_skip = true;
                    break;
                }
            }
            let mut bus = DriveBus { hw: &mut self.hw, iec };
            let ev = self.cpu.step(&mut bus);
            if let Some(t) = self.trace.as_mut() {
                if ev == Event::Instruction {
                    // clock of the opcode fetch: interrupts take 7 cycles first
                    let fetch = if self.cpu.last_pc == pc { c0 } else { c0 + 7 };
                    let _ = fetch;
                    t.push((self.cpu.last_pc, a, x, y, sp, p, c0));
                }
            }
            if ev == Event::Jam {
                break;
            }
        }
        self.last_clk = clk_value;
    }

    /// drive_cycle_hook: catch up after a main CPU instruction, then rotate.
    pub fn cycle_hook(&mut self, main_clk: u64, iec: &mut Iec) {
        self.execute(main_clk, iec);
        self.hw.rotate();
    }

    /// C64 wrote CIA2 port A (already inverted as VICE passes it).
    pub fn cpu_write(&mut self, data: u8, clk: u64, iec: &mut Iec) {
        self.execute(clk, iec);
        iec.cpu_bus = ((data << 2) & 0x80) | ((data << 2) & 0x40) | ((data << 1) & 0x10);
        if iec.old_atn != iec.cpu_bus & 0x10 {
            iec.old_atn = iec.cpu_bus & 0x10;
            if self.hw.log.is_some() {
                let on = iec.old_atn == 0;
                self.hw.note(if on { "ATN asserted".into() } else { "ATN released".into() });
            }
            let mut fx = ViaEffects::default();
            let c = self.hw.clk;
            if let Some(u) = self.hw.c1581.as_mut() {
                // ATN reaches the 1581's CIA on /FLAG, which sees it being asserted
                if iec.old_atn == 0 {
                    u.cia.set_flag(c);
                }
            } else {
                self.hw.via1.signal_ca1(iec.old_atn == 0, c, &mut fx);
                self.hw.apply_via1(fx, iec);
            }
            self.hw.update_irq();
        }
        iec.update_drv_bus();
        iec.update_ports();
    }

    /// C64 reads CIA2 port A.
    pub fn cpu_read(&mut self, clk: u64, iec: &mut Iec) -> u8 {
        self.execute(clk, iec);
        iec.cpu_port
    }

    pub fn peek(&self, addr: u16) -> u8 {
        self.hw.peek(addr)
    }

    pub fn current_track(&self) -> (usize, bool) {
        (self.hw.current_half_track / 2, self.hw.current_half_track & 1 == 1)
    }
}

