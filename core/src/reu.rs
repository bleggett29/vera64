//! RAM Expansion Unit (Commodore 1700/1764/1750 and the bigger "hacked" ones),
//! ported from VICE's c64/cart/reu.c: the REC registers at $DF00, the four
//! transfer types, autoload with its shadow registers, fixed addresses, the
//! $FF00 trigger, the 512 KB (1700: 128 KB) wrap-around, addresses past the
//! fitted DRAM reading the bus latch, the end-of-block and verify interrupts.
//! The transfer itself runs on the C64's clock in `c64.rs`, one bus cycle per
//! byte, giving way to the VIC-II as x64sc's REU does.
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use serde::{Deserialize, Serialize};

pub const ST_VERIFY_ERROR: u8 = 0x20;
pub const ST_END_OF_BLOCK: u8 = 0x40;
pub const ST_IRQ: u8 = 0x80;
const ST_256K_CHIPS: u8 = 0x10;
const CMD_FF00_DISABLED: u8 = 0x10;
pub const CMD_AUTOLOAD: u8 = 0x20;
const CMD_EXECUTE: u8 = 0x80;
const INT_UNUSED: u8 = 0x1f;
const INT_VERIFY: u8 = 0x20;
const INT_EOB: u8 = 0x40;
const INT_ENABLED: u8 = 0x80;
const ACR_UNUSED: u8 = 0x3f;
pub const ACR_FIX_REU: u8 = 0x40;
pub const ACR_FIX_C64: u8 = 0x80;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Reu {
    pub size_kb: u32,
    pub ram: Vec<u8>,
    // REC registers
    pub status: u8,
    pub command: u8,
    pub base_c64: u16,
    pub base_reu: u16,
    pub bank: u8,
    pub length: u16,
    pub int_mask: u8,
    pub acr: u8,
    // shadows for autoload (the "half-autoload bug" comes from these)
    base_c64_shadow: u16,
    base_reu_shadow: u16,
    bank_shadow: u8,
    length_shadow: u16,
    // options for the size (rec_options)
    wrap_around: u32,
    dram_wrap_around: u32,
    not_backed: u32,
    wrap_mask_store: u32,
    bank_unused: u8,
    status_preset: u8,
    /// a transfer is running (the registers don't answer)
    #[serde(skip)]
    pub dma_active: bool,
    /// the value left in the REU's bus latch
    pub floating: u8,
    /// armed by a command write with the $FF00 trigger on
    armed: bool,
    /// the REU pulls IRQ
    pub irq: bool,
}

impl Reu {
    /// A new REU of size_kb (128, 256, 512, 1024, 2048, 4096, 8192 or 16384), RAM in
    /// VICE's power-on pattern.
    pub fn new(size_kb: u32) -> Result<Reu, String> {
        if ![128, 256, 512, 1024, 2048, 4096, 8192, 16384].contains(&size_kb) {
            return Err(format!("REU size {} KB: 128, 256, 512, 1024, 2048, 4096, 8192 or 16384", size_kb));
        }
        let size = size_kb << 10;
        let mut r = Reu {
            size_kb,
            ram: vec![0; size as usize],
            status: 0,
            command: 0,
            base_c64: 0,
            base_reu: 0,
            bank: 0,
            length: 0,
            int_mask: 0,
            acr: 0,
            base_c64_shadow: 0,
            base_reu_shadow: 0,
            bank_shadow: 0,
            length_shadow: 0,
            wrap_around: 0x80000,
            dram_wrap_around: 0x80000,
            not_backed: size,
            wrap_mask_store: 0x7ffff,
            bank_unused: 0xf8,
            status_preset: ST_256K_CHIPS,
            dma_active: false,
            floating: 0xff,
            armed: false,
            irq: false,
        };
        match size_kb {
            128 => {
                // the 1700: 64K chips and its own wrap-around
                r.status_preset = 0;
                r.wrap_around = 0x20000;
                r.dram_wrap_around = 0x20000;
            }
            256 | 512 => {}
            _ => {
                // bigger REUs: the upper bank bits are a latch on the DRAM's address lines
                r.bank_unused = 0;
                r.dram_wrap_around = size;
                r.wrap_mask_store = size - 1;
            }
        }
        r.init_ram();
        r.reset();
        Ok(r)
    }

    /// VICE reu_init_ram: the pattern observed on a 1764, with its odd inverted blocks.
    fn init_ram(&mut self) {
        let n = self.ram.len();
        for (o, b) in self.ram.iter_mut().enumerate() {
            let j = if ((o + 1) / 2) & 1 != 0 { 0xff } else { 0 };
            let k = if (o / 0x100) & 1 != 0 { 0xff } else { 0 };
            *b = 0xff ^ j ^ k;
        }
        let mut inv = |addr: usize, len: usize| {
            for a in addr..addr + len {
                if a >= n {
                    return;
                }
                self.ram[a] ^= 0xff;
            }
        };
        let mut b = 0;
        while b < (n >> 16) {
            for i in 0..2 {
                inv(0x002a00 + ((i + b) << 16), 0x2a00);
                inv(0x008000 + ((i + b) << 16), 0x2c00);
                inv(0x00d600 + ((i + b) << 16), 0x2a00);
            }
            for i in 0..2 {
                inv(0x020000 + ((i + b) << 16), 0x2a00);
                inv(0x025400 + ((i + b) << 16), 0x2c00);
                inv(0x02ac00 + ((i + b) << 16), 0x2a00);
            }
            b += 4;
        }
    }

    /// The C64's reset line (VICE reu_reset); the RAM keeps its contents.
    pub fn reset(&mut self) {
        self.status = self.status_preset;
        self.command = CMD_FF00_DISABLED;
        self.base_c64 = 0;
        self.base_reu = 0;
        self.base_c64_shadow = 0;
        self.base_reu_shadow = 0;
        self.length = 0xffff;
        self.length_shadow = 0xffff;
        self.bank = self.bank_unused;
        self.bank_shadow = self.bank_unused;
        self.int_mask = INT_UNUSED;
        self.acr = ACR_UNUSED;
        self.armed = false;
        self.irq = false;
        self.dma_active = false;
    }

    /// A register without side effects ($DF00-$DF0A; the rest of IO2 reads $FF).
    pub fn peek(&self, addr: u16) -> u8 {
        match addr & 0x1f {
            0 => self.status,
            1 => self.command,
            2 => self.base_c64 as u8,
            3 => (self.base_c64 >> 8) as u8,
            4 => self.base_reu as u8,
            5 => (self.base_reu >> 8) as u8,
            6 => self.bank | self.bank_unused,
            7 => self.length as u8,
            8 => (self.length >> 8) as u8,
            9 => self.int_mask,
            10 => self.acr,
            _ => 0xff,
        }
    }

    /// IO2 read; None while a transfer runs (nothing drives the bus then).
    pub fn read(&mut self, addr: u16) -> Option<u8> {
        if self.dma_active {
            return None;
        }
        let a = addr & 0x1f;
        let mut v = self.peek(a);
        match a {
            0 => {
                // reading the status clears bits 7-5 and the interrupt
                self.status &= !(ST_VERIFY_ERROR | ST_END_OF_BLOCK | ST_IRQ);
                self.irq = false;
            }
            // a modded REU's upper bank bits can't be read back from the latch
            6 => v |= 0xf8,
            _ => {}
        }
        Some(v)
    }

    /// IO2 write. Returns true when a transfer is to start now (before the CPU's next read).
    pub fn write(&mut self, addr: u16, v: u8) -> bool {
        let a = addr & 0x1f;
        if self.dma_active || a >= 0x0b {
            return false;
        }
        match a {
            0 => {}
            1 => self.command = v,
            2 => {
                self.base_c64_shadow = (self.base_c64_shadow & 0xff00) | v as u16;
                self.base_c64 = self.base_c64_shadow;
            }
            3 => {
                self.base_c64_shadow = (self.base_c64_shadow & 0xff) | (v as u16) << 8;
                self.base_c64 = self.base_c64_shadow;
            }
            4 => {
                self.base_reu_shadow = (self.base_reu_shadow & 0xff00) | v as u16;
                self.base_reu = self.base_reu_shadow;
            }
            5 => {
                self.base_reu_shadow = (self.base_reu_shadow & 0xff) | (v as u16) << 8;
                self.base_reu = self.base_reu_shadow;
            }
            6 => {
                self.bank_shadow = v & !self.bank_unused;
                self.bank = self.bank_shadow;
            }
            7 => {
                self.length_shadow = (self.length_shadow & 0xff00) | v as u16;
                self.length = self.length_shadow;
            }
            8 => {
                self.length_shadow = (self.length_shadow & 0xff) | (v as u16) << 8;
                self.length = self.length_shadow;
            }
            9 => self.int_mask = v | INT_UNUSED,
            10 => self.acr = v | ACR_UNUSED,
            _ => {}
        }
        match a {
            1 if self.command & CMD_EXECUTE != 0 => return self.trigger(self.command & CMD_FF00_DISABLED != 0),
            9 => {
                if self.int_mask & (INT_EOB | INT_ENABLED) == INT_EOB | INT_ENABLED && self.status & ST_END_OF_BLOCK != 0 {
                    self.status |= ST_IRQ;
                    self.irq = true;
                }
                if self.int_mask & (INT_VERIFY | INT_ENABLED) == INT_VERIFY | INT_ENABLED && self.status & ST_VERIFY_ERROR != 0 {
                    self.status |= ST_IRQ;
                    self.irq = true;
                }
            }
            _ => {}
        }
        false
    }

    /// VICE reu_dma: a command with the $FF00 trigger on only arms it; a write to
    /// $FF00 then fires it. Returns true when the transfer starts.
    fn trigger(&mut self, immediate: bool) -> bool {
        if !immediate {
            self.armed = true;
            return false;
        }
        self.armed = false;
        true
    }

    /// The CPU wrote $FF00: true when that starts an armed transfer.
    pub fn ff00(&mut self) -> bool {
        if self.armed {
            self.armed = false;
            return true;
        }
        false
    }

    #[inline]
    pub fn step_reu(&self, a: u32, step: u32) -> u32 {
        let mut next = (a & 0x7ffff) + step;
        if next == self.wrap_around {
            next = 0;
        }
        (a & 0xf80000) | next
    }

    #[inline]
    pub fn store(&mut self, a: u32, v: u8) {
        let a = a & (self.dram_wrap_around - 1);
        if a < self.not_backed {
            self.ram[a as usize] = v;
        }
    }

    #[inline]
    pub fn load(&self, a: u32) -> u8 {
        let a = a & (self.dram_wrap_around - 1);
        if a < self.not_backed {
            self.ram[a as usize]
        } else {
            self.floating
        }
    }

    /// The transfer's parameters: (C64 address, REU address, C64 step, REU step, length, type).
    pub fn start(&mut self) -> (u16, u32, u16, u32, u32, u8) {
        self.dma_active = true;
        let len = if self.length == 0 { 0x10000 } else { self.length as u32 };
        (
            self.base_c64,
            self.base_reu as u32 | (self.bank as u32) << 16,
            if self.acr & ACR_FIX_C64 != 0 { 0 } else { 1 },
            if self.acr & ACR_FIX_REU != 0 { 0 } else { 1 },
            len,
            self.command & 3,
        )
    }

    /// VICE reu_dma_update_regs, then the end of reu_dma_start.
    pub fn finish(&mut self, host: u16, reu: u32, len: u32, status: u8) {
        let reu = reu & self.wrap_mask_store;
        self.status |= status;
        if self.command & CMD_AUTOLOAD == 0 {
            if self.acr & ACR_FIX_C64 == 0 {
                self.base_c64 = host;
            }
            if self.acr & ACR_FIX_REU == 0 {
                self.base_reu = reu as u16;
                self.bank = (reu >> 16) as u8;
            }
            self.length = len as u16;
        } else {
            self.base_c64 = self.base_c64_shadow;
            self.base_reu = self.base_reu_shadow;
            self.bank = self.bank_shadow;
            self.length = self.length_shadow;
        }
        if status & ST_END_OF_BLOCK != 0 && self.int_mask & (INT_EOB | INT_ENABLED) == INT_EOB | INT_ENABLED {
            self.status |= ST_IRQ;
            self.irq = true;
        }
        if status & ST_VERIFY_ERROR != 0 && self.int_mask & (INT_VERIFY | INT_ENABLED) == INT_VERIFY | INT_ENABLED {
            self.status |= ST_IRQ;
            self.irq = true;
        }
        self.dma_active = false;
        self.command = (self.command & !CMD_EXECUTE) | CMD_FF00_DISABLED;
    }
}
