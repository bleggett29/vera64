//! Commodore 1581: what differs from the 1541. 8 KB RAM, a 32 KB DOS ROM, a
//! CIA for the serial bus and front panel, a WD1772 floppy controller and a
//! 3.5" mechanism with MFM tracks built from a D81 image.
//!
//! Ported from VICE 3.7.1: cia1581d.c, wd1770.c, fdd.c, memiec.c. The CPU,
//! its catch-up scheduling and the serial bus are shared with the 1541
//! (drive.rs); here everything counts in the drive's own 2 MHz clock.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE, Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use crate::cia::{Cia, CiaModel};
use crate::drive::DiskImage;

pub const D81_SIZE: usize = 819_200;
/// A D81 with one error byte per sector after the data.
pub const D81_SIZE_ERR: usize = 822_400;
pub const ROM_SIZE: usize = 0x8000;

// ---------------------------------------------------------------- mechanism

/// 25 * 250 kbit/s: bytes per revolution of a double-density track.
const RAW_SIZE: usize = 6250;
const INDEX_LEN: usize = 16;
/// VICE keeps one track more than a D81 has (fdd.c explains: FD-2000 ROMs).
const TRACKS: usize = 81;
const SECTORS: usize = 10;
const GAP2: usize = 22;
const GAP3: usize = 35;
const NO_TRACK: usize = usize::MAX;
/// A byte written with a missing clock bit (MFM address mark).
const MARK: u16 = 0x100;

fn crc(mut c: u16, b: u8) -> u16 {
    c ^= (b as u16) << 8;
    for _ in 0..8 {
        c = if c & 0x8000 != 0 { c << 1 ^ 0x1021 } else { c << 1 };
    }
    c
}

/// Offset in the image of 512-byte sector `s` (0-9) of a physical track side.
/// The 1581's image side is the opposite of the head line (head_invert).
fn sector_offset(track: usize, head: usize, s: usize) -> usize {
    ((track * 2 + (head ^ 1)) * SECTORS + s) * 512
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Fdd {
    pub disk_change: bool,
    /// Physical head position, 0-82.
    pub track: usize,
    pub head: usize,
    pub motor: bool,
    write_protect: bool,
    index_count: u32,
    write_beyond: bool,
    pos: usize,
    /// track * 2 + head of what `raw` holds.
    track_head: usize,
    raw_dirty: bool,
    raw: Vec<u16>,
}

impl Fdd {
    fn new() -> Self {
        Fdd { disk_change: true, track: 0, head: 0, motor: false, write_protect: true, index_count: 0, write_beyond: false, pos: 0, track_head: NO_TRACK, raw_dirty: false, raw: vec![0x4e; RAW_SIZE] }
    }

    /// fdd_image_attach
    pub fn attach(&mut self, read_only: bool) {
        self.write_protect = read_only;
        self.pos = 0;
        self.track_head = NO_TRACK;
        self.raw_dirty = false;
        self.write_beyond = false;
        self.disk_change = true;
    }

    /// fdd_image_detach (after `flush`)
    pub fn detach(&mut self) {
        self.track_head = NO_TRACK;
        self.disk_change = true;
    }

    /// fdd_flush_raw: read the sectors back out of the MFM track, the way the
    /// controller would find them, and store them in the image.
    pub fn flush(&mut self, img: &mut Option<DiskImage>) {
        if !std::mem::take(&mut self.raw_dirty) {
            return;
        }
        let Some(img) = img.as_mut() else { return };
        if self.track_head / 2 >= TRACKS {
            return;
        }
        let (track, head) = (self.track_head / 2, self.track_head & 1);
        let mut p = 0;
        for s in 0..SECTORS {
            let mut step = 0;
            let mut data = Vec::with_capacity(512);
            for _ in 0..RAW_SIZE * 2 {
                let w = self.raw[p];
                p = (p + 1) % RAW_SIZE;
                let sync = w == 0xa1 | MARK;
                step = match step {
                    0 => (w == 0) as u32,
                    1 if w == 0 => 1,
                    1 if sync => 2,
                    2 if sync => 2,
                    2 if w == 0xfe => 3,
                    3 if w as usize == track => 4,
                    4 if w as usize == head ^ 1 => 5,
                    5 if w as usize == s + 1 => 6,
                    6 if w == 2 => 7,
                    7 | 8 => step + 1,
                    9 => 9 + (w == 0) as u32,
                    10 if w == 0 => 10,
                    10 if sync => 11,
                    10 => 9,
                    11 if sync => 11,
                    11 if w == 0xfb => 12,
                    12 => {
                        data.push(w as u8);
                        12 + (data.len() >= 512) as u32
                    }
                    13 => 14,
                    14 => {
                        let o = sector_offset(track, head, s);
                        for (j, half) in data.chunks(256).enumerate() {
                            // track 81 isn't in a D81: only remember if it got real data
                            if track >= 80 && !self.write_beyond {
                                self.write_beyond = half.iter().any(|&b| b != 0);
                            } else {
                                if track < 80 {
                                    img.data[o + j * 256..o + j * 256 + 256].copy_from_slice(half);
                                    img.dirty = true;
                                }
                                self.write_beyond = false;
                            }
                        }
                        break;
                    }
                    _ => 0,
                };
            }
        }
    }

    /// fdd_update_raw: lay the track under the head out as MFM bytes.
    fn update_raw(&mut self, img: &mut Option<DiskImage>) {
        let th = self.track * 2 + self.head;
        if th == self.track_head {
            return;
        }
        self.flush(img);
        self.track_head = th;
        self.raw.fill(0x4e);
        let Some(img) = img.as_ref() else { return };
        if self.track >= TRACKS {
            return;
        }
        if self.track >= 80 && std::mem::take(&mut self.write_beyond) {
            return;
        }
        let mut out: Vec<u16> = Vec::with_capacity(RAW_SIZE);
        out.resize(32, 0x4e); // gap 4a
        for s in 0..SECTORS {
            out.extend([0; 12]);
            out.extend([0xa1 | MARK; 3]);
            let id = [self.track as u8, (self.head ^ 1) as u8, s as u8 + 1, 2];
            out.push(0xfe);
            out.extend(id.map(u16::from));
            let c = id.iter().fold(0xb230, |c, &b| crc(c, b));
            out.extend([c >> 8, c & 0xff]);
            out.extend([0x4e; GAP2]);
            out.extend([0; 12]);
            out.extend([0xa1 | MARK; 3]);
            out.push(0xfb);
            let blank = [0u8; 512];
            let o = sector_offset(self.track, self.head, s);
            let d = if self.track >= 80 { &blank[..] } else { &img.data[o..o + 512] };
            out.extend(d.iter().map(|&b| b as u16));
            let c = d.iter().fold(0xe295, |c, &b| crc(c, b));
            out.extend([c >> 8, c & 0xff]);
            out.extend([0x4e; GAP3]);
        }
        self.raw[..out.len()].copy_from_slice(&out);
    }

    fn rotate(&mut self, bytes: u64, disk: bool) {
        if self.motor && disk {
            let n = self.pos as u64 + bytes;
            self.index_count = self.index_count.wrapping_add((n / RAW_SIZE as u64) as u32);
            self.pos = (n % RAW_SIZE as u64) as usize;
        }
    }

    fn advance(&mut self) {
        self.pos += 1;
        if self.pos >= RAW_SIZE {
            self.pos = 0;
            self.index_count = self.index_count.wrapping_add(1);
        }
    }

    fn read(&mut self, img: &mut Option<DiskImage>) -> u16 {
        // VICE never gets here without a disk: the index pulses stop first
        if !self.motor || img.is_none() {
            return 0;
        }
        self.update_raw(img);
        let d = self.raw[self.pos];
        self.advance();
        d
    }

    fn write(&mut self, v: u16, img: &mut Option<DiskImage>) {
        if !self.motor || img.is_none() {
            return;
        }
        self.update_raw(img);
        self.raw[self.pos] = v & 0x1ff;
        self.raw_dirty = true;
        self.advance();
    }

    fn seek_pulse(&mut self, inward: bool, disk: bool) {
        if self.motor {
            self.track = if inward { (self.track + 1).min(82) } else { self.track.saturating_sub(1) };
        }
        if disk {
            self.disk_change = false;
        }
    }

    /// Unsaved sectors are still only in the MFM track.
    pub fn dirty(&self) -> bool {
        self.raw_dirty
    }
}

// ---------------------------------------------------------------- WD1772

const ST_MO: u8 = 0x80;
const ST_WP: u8 = 0x40;
const ST_RT: u8 = 0x20;
const ST_SE: u8 = 0x10;
const ST_RNF: u8 = 0x10;
const ST_CRC: u8 = 0x08;
const ST_T0: u8 = 0x04;
const ST_LD: u8 = 0x04;
const ST_IP: u8 = 0x02;
const ST_DRQ: u8 = 0x02;
const ST_BSY: u8 = 0x01;

const C_A: u8 = 0x01;
const C_E: u8 = 0x04;
const C_V: u8 = 0x04;
const C_H: u8 = 0x08;
const C_U: u8 = 0x10;
const C_M: u8 = 0x10;
const C_I2: u8 = 0x04;
const C_I3: u8 = 0x08;

// in 2 MHz clocks
const PREPARE: u64 = 2 * 24;
const SETTLING: u64 = 2 * 30000;
const BYTE_RATE: u64 = 2 * 8000 / 250;
/// VICE runs the 1581's controller with the WD1770's step rates.
const STEP_RATE: [u64; 4] = [2 * 6000, 2 * 12000, 2 * 20000, 2 * 30000];

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum WdCmd {
    Restore,
    Seek,
    Step,
    StepIn,
    StepOut,
    ReadSector,
    WriteSector,
    ReadAddress,
    ReadTrack,
    ForceInterrupt,
    WriteTrack,
}

impl WdCmd {
    /// The command and its type (1-4).
    fn decode(b: u8) -> (WdCmd, i32) {
        use WdCmd::*;
        match b >> 4 {
            0x0 => (Restore, 1),
            0x1 => (Seek, 1),
            0x2 | 0x3 => (Step, 1),
            0x4 | 0x5 => (StepIn, 1),
            0x6 | 0x7 => (StepOut, 1),
            0x8 | 0x9 => (ReadSector, 2),
            0xa | 0xb => (WriteSector, 2),
            0xc => (ReadAddress, 3),
            0xd => (ForceInterrupt, 4),
            0xe => (ReadTrack, 3),
            _ => (WriteTrack, 3),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Wd1772 {
    pub data: u8,
    pub track: u8,
    pub sector: u8,
    pub status: u8,
    pub cmd: u8,
    crc: u16,
    pub command: WdCmd,
    /// Command type 1-4; 0 idle, -1 idle with type 1 status.
    typ: i32,
    step: i32,
    byte_count: i32,
    tmp: u32,
    inward: bool,
    clk: u64,
    pub irq: bool,
    sync: bool,
    pub fdd: Fdd,
}

impl Wd1772 {
    fn new() -> Self {
        Wd1772 { data: 0, track: 0, sector: 0, status: 0, cmd: 0, crc: 0, command: WdCmd::Restore, typ: 0, step: -1, byte_count: 0, tmp: 0, inward: false, clk: 0, irq: false, sync: false, fdd: Fdd::new() }
    }

    fn reset(&mut self, clk: u64) {
        self.typ = 0;
        self.status = 0;
        self.track = 0;
        self.sector = 0;
        self.data = 0;
        self.cmd = 0;
        self.step = -1;
        self.clk = clk;
    }

    /// Let the disk turn up to now, in whole bytes.
    fn rotate(&mut self, now: u64, disk: bool) {
        let n = now.saturating_sub(self.clk) / BYTE_RATE;
        self.fdd.rotate(n, disk);
        self.clk += n * BYTE_RATE;
    }

    /// True (and time moves on) once `t` clocks have passed.
    fn elapsed(&mut self, now: u64, t: u64) -> bool {
        if now < self.clk + t {
            return false;
        }
        self.clk += t;
        true
    }

    fn drq(&mut self) {
        self.status |= if self.status & ST_DRQ != 0 { ST_LD } else { ST_DRQ };
    }

    /// Waiting for an ID address mark: true when it has just gone by.
    fn id_mark(&mut self, res: u16) -> bool {
        if !self.sync || res != 0xfe {
            self.sync = res == 0xa1 | MARK;
            return false;
        }
        true
    }

    /// wd1770_execute: bring the controller up to drive clock `now`. Each arm
    /// is one of VICE's steps; falling through a step is another turn of the loop.
    fn execute(&mut self, now: u64, img: &mut Option<DiskImage>) {
        let disk = img.is_some();
        let wp = self.fdd.write_protect;
        loop {
            let done = match self.typ {
                -1 | 0 => {
                    if self.typ == -1 {
                        self.status &= !(ST_WP | ST_IP | ST_T0);
                        if self.fdd.pos < INDEX_LEN {
                            self.status |= ST_IP;
                        }
                        if self.fdd.track == 0 {
                            self.status |= ST_T0;
                        }
                        if wp {
                            self.status |= ST_WP;
                        }
                    }
                    if now < self.clk + PREPARE {
                        return;
                    }
                    self.status &= !ST_BSY;
                    self.rotate(now, disk);
                    if self.fdd.index_count >= 10 {
                        self.status &= !ST_MO;
                    }
                    if self.cmd & C_I2 != 0 && self.fdd.index_count != self.tmp {
                        self.irq = true;
                        self.tmp = self.fdd.index_count;
                    }
                    return;
                }
                4 => {
                    if !self.elapsed(now, PREPARE) {
                        return;
                    }
                    self.status &= ST_BSY;
                    if self.cmd & C_I3 != 0 {
                        self.irq = true;
                    }
                    self.fdd.index_count = 0;
                    self.tmp = 0;
                    self.typ = if self.status & ST_BSY != 0 { 0 } else { -1 };
                    continue;
                }
                t => {
                    // the start all of types 1-3 share: spin-up
                    match self.step {
                        0 => {
                            if !self.elapsed(now, PREPARE) {
                                return;
                            }
                            self.status |= ST_BSY;
                            self.status &= !match t {
                                1 => ST_CRC | ST_SE | ST_DRQ,
                                2 => ST_DRQ | ST_LD | ST_RNF | ST_RT | ST_WP,
                                _ => ST_DRQ | ST_LD | ST_RNF | ST_CRC,
                            };
                            if t == 1 {
                                self.irq = false;
                            }
                            self.step = 1;
                            continue;
                        }
                        1 => {
                            if self.cmd & C_H != 0 || self.status & ST_MO != 0 {
                                self.step = 3;
                            } else {
                                self.fdd.index_count = 0;
                                self.step = 2;
                            }
                            self.status |= ST_MO;
                            continue;
                        }
                        2 => {
                            self.rotate(now, disk);
                            if self.fdd.index_count < 6 {
                                return;
                            }
                            self.step = 3;
                            continue;
                        }
                        3 if t != 1 => {
                            self.step = if self.cmd & C_E != 0 { 4 } else { 5 };
                            continue;
                        }
                        4 if t != 1 => {
                            if !self.elapsed(now, SETTLING) {
                                return;
                            }
                            self.step = 5;
                            continue;
                        }
                        _ => {}
                    }
                    let r = match t {
                        1 => self.type1(now, img),
                        2 => self.type2(now, img, wp),
                        _ => self.type3(now, img, wp),
                    };
                    match r {
                        Some(done) => done,
                        None => return,
                    }
                }
            };
            if done {
                self.cmd = 0;
                self.irq = true;
                self.fdd.index_count = 0;
            }
        }
    }

    /// Head movement, from step 3. None: wait; Some(true): command finished.
    fn type1(&mut self, now: u64, img: &mut Option<DiskImage>) -> Option<bool> {
        let disk = img.is_some();
        match self.step {
            3 => {
                self.step = if self.cmd & C_U != 0 { 5 } else { 6 };
                match self.command {
                    WdCmd::Step => {}
                    WdCmd::StepIn => self.inward = true,
                    WdCmd::StepOut => self.inward = false,
                    c => {
                        if c == WdCmd::Restore {
                            self.track = 0xff;
                            self.data = 0;
                        }
                        self.step = 4;
                    }
                }
            }
            4 => {
                if self.data == self.track {
                    self.step = 8;
                } else {
                    self.inward = self.data > self.track;
                    self.step = 5;
                }
            }
            5 => {
                self.track = if self.inward { self.track.wrapping_add(1) } else { self.track.wrapping_sub(1) };
                self.step = 6;
            }
            6 => {
                if self.fdd.track == 0 && !self.inward {
                    self.track = 0;
                    self.step = 8;
                } else {
                    self.fdd.seek_pulse(self.inward, disk);
                    self.step = 7;
                }
            }
            7 => {
                if !self.elapsed(now, STEP_RATE[(self.cmd & 3) as usize]) {
                    return None;
                }
                self.step = if self.cmd < 0x20 { 4 } else { 8 };
            }
            8 => {
                if self.cmd & C_V == 0 {
                    self.typ = -1;
                    return Some(true);
                }
                self.step = 9;
            }
            9 => {
                if !self.elapsed(now, SETTLING) {
                    return None;
                }
                self.fdd.index_count = 0;
                self.sync = false;
                self.step = 10;
            }
            10 => {
                if self.fdd.index_count >= 6 {
                    self.status |= ST_SE;
                    self.typ = -1;
                    return Some(true);
                }
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                let res = self.fdd.read(img);
                if self.id_mark(res) {
                    self.sync = false;
                    self.crc = 0xb230;
                    self.byte_count = 6;
                    self.step = 11;
                }
            }
            _ => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                let res = self.fdd.read(img);
                if self.byte_count == 6 && res != self.track as u16 {
                    self.step = 10;
                    return Some(false);
                }
                self.crc = crc(self.crc, res as u8);
                self.byte_count -= 1;
                if self.byte_count == 0 {
                    if self.crc != 0 {
                        self.status |= ST_CRC;
                        self.step = 10;
                    } else {
                        self.status &= !ST_CRC;
                        self.typ = -1;
                        return Some(true);
                    }
                }
            }
        }
        Some(false)
    }

    /// Read/write sector, from step 5.
    fn type2(&mut self, now: u64, img: &mut Option<DiskImage>, wp: bool) -> Option<bool> {
        match self.step {
            5 => {
                if self.command == WdCmd::WriteSector && wp {
                    self.status |= ST_WP;
                    self.typ = 0;
                    return Some(true);
                }
                self.fdd.index_count = 0;
                self.sync = false;
                self.step = 6;
            }
            6 => {
                if self.fdd.index_count >= 5 {
                    self.status |= ST_RNF;
                    self.typ = 0;
                    return Some(true);
                }
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                let res = self.fdd.read(img);
                if self.id_mark(res) {
                    self.sync = false;
                    self.crc = 0xb230;
                    self.byte_count = 6;
                    self.step = 7;
                }
            }
            7 => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                let res = self.fdd.read(img);
                if self.byte_count == 6 && res != self.track as u16 || self.byte_count == 4 && res != self.sector as u16 {
                    self.step = 6;
                    return Some(false);
                }
                if self.byte_count == 3 {
                    self.tmp = res as u32;
                }
                self.crc = crc(self.crc, res as u8);
                self.byte_count -= 1;
                if self.byte_count != 0 {
                    return Some(false);
                }
                if self.crc != 0 {
                    self.status |= ST_CRC;
                    self.step = 6;
                    return Some(false);
                }
                self.status &= !ST_CRC;
                self.crc = 0xffff;
                if self.command == WdCmd::WriteSector {
                    self.byte_count = 0;
                    self.step = 10;
                } else {
                    self.byte_count = 43;
                    self.step = 8;
                }
            }
            8 => {
                if now < self.clk + BYTE_RATE {
                    return None;
                }
                self.byte_count -= 1;
                if self.byte_count < 0 {
                    self.step = 6;
                    return Some(false);
                }
                self.clk += BYTE_RATE;
                let res = self.fdd.read(img);
                if !self.sync || res != 0xfb && res != 0xf8 {
                    if !self.sync {
                        self.crc = 0xffff;
                    }
                    self.crc = crc(self.crc, res as u8);
                    self.sync = res == 0xa1 | MARK;
                    return Some(false);
                }
                self.crc = crc(self.crc, res as u8);
                if res == 0xf8 {
                    self.status |= ST_RT;
                }
                self.byte_count = (128 << (self.tmp & 3)) + 2;
                self.step = 9;
            }
            9 => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                let res = self.fdd.read(img) as u8;
                if self.byte_count > 2 {
                    self.drq();
                    self.data = res;
                }
                self.crc = crc(self.crc, res);
                self.byte_count -= 1;
                if self.byte_count != 0 {
                    return Some(false);
                }
                if self.crc != 0 {
                    self.status |= ST_CRC;
                    self.typ = 0;
                    return Some(true);
                }
                return Some(self.next_sector());
            }
            10 => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                self.byte_count += 1;
                if self.byte_count == 2 {
                    self.status |= ST_DRQ;
                }
                if self.byte_count == 2 + 9 && self.status & ST_DRQ != 0 {
                    // nobody supplied the first byte in time
                    self.status ^= ST_DRQ | ST_LD;
                    self.typ = 0;
                    return Some(true);
                }
                match self.byte_count {
                    ..=22 => {
                        self.fdd.read(img);
                    }
                    23..=34 => self.fdd.write(0, img),
                    35..=37 => {
                        self.fdd.write(0xa1 | MARK, img);
                        self.crc = crc(self.crc, 0xa1);
                    }
                    _ => {
                        let m: u8 = if self.cmd & C_A != 0 { 0xf8 } else { 0xfb };
                        self.fdd.write(m as u16, img);
                        self.crc = crc(self.crc, m);
                        self.byte_count = (128 << (self.tmp & 3)) + 3;
                        self.step = 11;
                    }
                }
            }
            _ => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                self.byte_count -= 1;
                match self.byte_count {
                    0 => {
                        self.fdd.write(0xff, img);
                        return Some(self.next_sector());
                    }
                    1 => self.fdd.write(self.crc & 0xff, img),
                    2 => self.fdd.write(self.crc >> 8, img),
                    _ => {
                        self.drq();
                        self.crc = crc(self.crc, self.data);
                        self.fdd.write(self.data as u16, img);
                        self.data = 0;
                    }
                }
            }
        }
        Some(false)
    }

    /// After a sector: on to the next for a multiple-sector command, else done.
    fn next_sector(&mut self) -> bool {
        if self.cmd & C_M != 0 {
            self.sector = self.sector.wrapping_add(1);
            self.step = 5;
            false
        } else {
            self.typ = 0;
            true
        }
    }

    /// Read address, read track, write track, from step 5.
    fn type3(&mut self, now: u64, img: &mut Option<DiskImage>, wp: bool) -> Option<bool> {
        let disk = img.is_some();
        match self.step {
            5 => {
                self.fdd.index_count = 0;
                self.sync = false;
                self.step = match self.command {
                    WdCmd::WriteTrack => {
                        if wp {
                            self.status |= ST_WP;
                            self.typ = 0;
                            return Some(true);
                        }
                        self.status |= ST_DRQ;
                        self.byte_count = 3;
                        9
                    }
                    WdCmd::ReadTrack => 6,
                    _ => 7,
                };
            }
            6 => {
                if self.fdd.index_count < 1 {
                    self.rotate(now, disk);
                    return None;
                }
                if self.fdd.index_count > 1 {
                    self.typ = 0;
                    return Some(true);
                }
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                self.data = self.fdd.read(img) as u8;
                self.drq();
            }
            7 => {
                if self.fdd.index_count >= 6 {
                    self.status |= ST_RNF;
                    self.typ = 0;
                    return Some(true);
                }
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                let res = self.fdd.read(img);
                if self.id_mark(res) {
                    self.crc = 0xb230;
                    self.byte_count = 6;
                    self.step = 8;
                }
            }
            8 => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                self.drq();
                self.data = self.fdd.read(img) as u8;
                if self.byte_count == 6 {
                    self.sector = self.data;
                }
                self.crc = crc(self.crc, self.data);
                self.byte_count -= 1;
                if self.byte_count == 0 {
                    if self.crc != 0 {
                        self.status |= ST_CRC;
                    }
                    self.typ = 0;
                    return Some(true);
                }
            }
            9 => {
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                self.fdd.read(img);
                self.byte_count -= 1;
                if self.byte_count != 0 {
                    return Some(false);
                }
                if self.status & ST_DRQ != 0 {
                    self.status ^= ST_DRQ | ST_LD;
                    self.typ = 0;
                    return Some(true);
                }
                self.tmp = 0;
                self.step = 10;
            }
            _ => {
                if self.fdd.index_count < 1 {
                    self.rotate(now, disk);
                    return None;
                }
                if self.fdd.index_count > 1 {
                    self.status &= !ST_DRQ;
                    self.typ = 0;
                    return Some(true);
                }
                if !self.elapsed(now, BYTE_RATE) {
                    return None;
                }
                if self.byte_count != 0 {
                    self.fdd.write(self.crc & 0xff, img);
                    self.byte_count -= 1;
                    return Some(false);
                }
                let mut res = self.data as u16;
                self.drq();
                match res {
                    0xf5 => {
                        res = 0xa1 | MARK;
                        if self.tmp == 0 {
                            self.crc = 0xffff;
                            self.tmp = 1;
                        }
                    }
                    0xf6 => res = 0xc2 | MARK,
                    0xf7 => {
                        self.byte_count = 1;
                        res = self.crc >> 8;
                        self.tmp = 0;
                    }
                    _ => {}
                }
                if self.tmp != 0 {
                    self.crc = crc(self.crc, res as u8);
                }
                self.fdd.write(res, img);
                self.data = 0;
            }
        }
        Some(false)
    }

    pub fn store(&mut self, addr: u16, v: u8, now: u64, img: &mut Option<DiskImage>) {
        self.execute(now, img);
        match addr & 3 {
            0 => {
                self.cmd = v;
                (self.command, self.typ) = WdCmd::decode(v);
                self.rotate(now, img.is_some());
                self.step = 0;
                self.execute(now, img);
            }
            1 => self.track = v,
            2 => self.sector = v,
            _ => {
                self.status &= !ST_DRQ;
                self.data = v;
            }
        }
    }

    pub fn load(&mut self, addr: u16, now: u64, img: &mut Option<DiskImage>) -> u8 {
        self.execute(now, img);
        match addr & 3 {
            0 => self.irq = false,
            3 => self.status &= !ST_DRQ,
            _ => {}
        }
        self.peek(addr)
    }

    pub fn peek(&self, addr: u16) -> u8 {
        [self.status, self.track, self.sector, self.data][addr as usize & 3]
    }
}

// ---------------------------------------------------------------- the unit

/// The 1581's own parts; CPU, clock and disk image live in the shared drive.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Hw1581 {
    #[serde(with = "crate::snap::boxbytes")]
    pub ram: Box<[u8; 0x2000]>,
    #[serde(skip, default = "crate::snap::zeros")]
    pub rom: Box<[u8; ROM_SIZE]>,
    pub cia: Cia,
    pub wd: Wd1772,
}

impl Hw1581 {
    pub fn new(rom: &[u8]) -> Self {
        let mut r = Box::new([0u8; ROM_SIZE]);
        r.copy_from_slice(rom);
        let mut cia = Cia::new("1581");
        cia.model = CiaModel::Mos6526;
        // cia1581_set_timing(1000000, 50), counted in drive clocks as VICE does
        cia.set_timing(1_000_000, 50);
        Hw1581 { ram: Box::new([0; 0x2000]), rom: r, cia, wd: Wd1772::new() }
    }

    pub fn reset(&mut self, clk: u64) {
        self.cia.reset();
        self.wd.reset(clk);
    }

    /// read_ciapa: device 8 on the switches, and the disk change line.
    pub fn pa(&self) -> u8 {
        let pins = if self.wd.fdd.disk_change { 0 } else { 0x80 };
        let ddr = self.cia.regs[2];
        pins & !ddr | self.cia.regs[0] & ddr
    }

    /// read_ciapb: the serial bus and the write protect sensor (bit 6).
    pub fn pb(&self, drv_port: u8, read_only: bool) -> u8 {
        (self.cia.regs[1] & 0x1a | drv_port) ^ 0x85 | if read_only { 0 } else { 0x40 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drive::ImageKind;

    /// Every track side laid out as MFM and read back gives the same image.
    #[test]
    fn mfm_round_trip() {
        let data: Vec<u8> = (0..D81_SIZE as u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let mut src = Some(DiskImage { kind: ImageKind::D81, data: data.clone(), dirty: false });
        let mut f = Fdd::new();
        for t in 0..80 {
            for h in 0..2 {
                f.track = t;
                f.head = h;
                f.update_raw(&mut src);
                let mut out = Some(DiskImage { kind: ImageKind::D81, data: vec![0; D81_SIZE], dirty: false });
                f.raw_dirty = true;
                f.flush(&mut out);
                let o = sector_offset(t, h, 0);
                assert_eq!(out.unwrap().data[o..o + 5120], data[o..o + 5120], "track {} head {}", t, h);
            }
        }
    }
}
