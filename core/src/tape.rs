//! The Datasette (C2N / 1530) playing .tap images, ported from VICE 3.7.1's
//! datasette/datasette.c: the motor with its 32000-cycle start and stop
//! delays, PLAY/STOP/FORWARD/REWIND with the real tape speeds, TAP versions
//! 0/1/2 (zero bytes: 20000 cycles in v0, a 24-bit length in v1/v2), long
//! gaps cut into 100000-cycle pieces, VICE's default tape wobble and its one
//! cycle of speed tuning. Each pulse pulls the FLAG line of CIA 1; PLAY (or
//! FORWARD/REWIND) holds the sense line, read as bit 4 of $01. Also reads
//! .t64 containers (their files are copied straight into memory, as VICE's
//! autostart does).
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// VICE MOTOR_DELAY: the motor takes this long to start and to stop.
pub const MOTOR_DELAY: u64 = 32000;
const MAX_GAP: u64 = 100_000;
/// VICE DatasetteZeroGapDelay (default)
const ZERO_GAP_DELAY: u64 = 20000;
/// VICE DatasetteSpeedTuning (default)
const SPEED_TUNING: u64 = 1;
/// VICE DatasetteTapeWobbleFrequency / Amplitude (defaults)
pub const WOBBLE_FREQ: u32 = 1000;
pub const WOBBLE_AMP: u32 = 1000;

const DS_D: f64 = 1.27e-5;
const DS_R: f64 = 1.07e-2;
const DS_V_PLAY: f64 = 4.76e-2;
const DS_G: f64 = 0.525;
const DS_RPS_FAST: f64 = 4.00;

const TAP_HDR: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mode {
    #[default]
    Stop,
    Play,
    Forward,
    Rewind,
    /// RECORD (with PLAY): the write line goes onto the tape
    Record,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Stop => "stop",
            Mode::Play => "play",
            Mode::Forward => "forward",
            Mode::Rewind => "rewind",
            Mode::Record => "record",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TapImage {
    pub name: String,
    pub version: u8,
    /// the pulse bytes (the file less its 20-byte header)
    pub data: Vec<u8>,
    /// VICE next_tap / current_file_seek_position
    pub pos: usize,
    pub cycle_counter: u64,
    pub cycle_counter_total: u64,
}

impl TapImage {
    /// A blank tape to record onto (TAP version 1).
    pub fn blank(name: &str) -> TapImage {
        TapImage { name: name.into(), version: 1, data: Vec::new(), pos: 0, cycle_counter: 0, cycle_counter_total: 0 }
    }

    /// The image as a .tap file.
    pub fn to_tap(&self) -> Vec<u8> {
        let mut out = b"C64-TAPE-RAW".to_vec();
        out.extend_from_slice(&[self.version, 0, 0, 0]);
        out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.data);
        out
    }
}

/// Parse a .tap file.
pub fn parse_tap(name: &str, file: &[u8]) -> Result<TapImage, String> {
    if file.len() < TAP_HDR || (&file[..12] != b"C64-TAPE-RAW" && &file[..12] != b"C16-TAPE-RAW") {
        return Err("not a TAP file (no C64-TAPE-RAW header)".into());
    }
    if &file[..12] == b"C16-TAPE-RAW" {
        return Err("a C16/Plus4 tape: VERA64 plays C64 tapes".into());
    }
    let version = file[12];
    if version > 2 {
        return Err(format!("TAP version {} (VERA64 reads 0, 1 and 2)", version));
    }
    let len = u32::from_le_bytes([file[16], file[17], file[18], file[19]]) as usize;
    let end = (TAP_HDR + len).min(file.len());
    Ok(TapImage { name: name.into(), version, data: file[TAP_HDR..end].to_vec(), pos: 0, cycle_counter: 0, cycle_counter_total: 0 })
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Datasette {
    pub image: Option<TapImage>,
    /// the image's mode, or VICE's notape_mode without one
    pub mode: Mode,
    pub motor: bool,
    motor_stop_clk: u64,
    pub alarm: Option<u64>,
    long_gap_pending: u64,
    long_gap_elapsed: u64,
    last_direction: i32,
    /// the sense line (a key is down)
    pub sense: bool,
    // VICE tape_do_wobble's statics
    wobble_sin: f32,
    wobble_rest: f32,
    /// pulses sent to CIA 1 since the tape went in (for the debugger)
    pub pulses: u64,
    pub last_pulse_clk: u64,
    /// motor on/off changes (for the debugger)
    pub motor_events: u64,
    /// VICE last_write_clk (0 = no edge yet since the key or the motor changed)
    #[serde(default)]
    last_write_clk: u64,
    /// the image was written to since it went in
    #[serde(default)]
    pub changed: bool,
    /// VICE DatasetteTapeWobbleFrequency / DatasetteTapeWobbleAmplitude
    #[serde(default = "wobble_freq")]
    pub wobble_freq: u32,
    #[serde(default = "wobble_amp")]
    pub wobble_amp: u32,
}

fn wobble_freq() -> u32 {
    WOBBLE_FREQ
}
fn wobble_amp() -> u32 {
    WOBBLE_AMP
}

impl Default for Datasette {
    fn default() -> Self {
        Datasette {
            image: None,
            mode: Mode::Stop,
            motor: false,
            motor_stop_clk: 0,
            alarm: None,
            long_gap_pending: 0,
            long_gap_elapsed: 0,
            last_direction: 0,
            sense: false,
            wobble_sin: 0.0,
            wobble_rest: 0.0,
            pulses: 0,
            last_pulse_clk: 0,
            motor_events: 0,
            last_write_clk: 0,
            changed: false,
            wobble_freq: WOBBLE_FREQ,
            wobble_amp: WOBBLE_AMP,
        }
    }
}

impl Datasette {
    fn wobble(&mut self, gap: u64, total: u64) -> u64 {
        // VICE never updates last_cycle_counter, so this is always the tape's length
        let cpu_cycles = total;
        if cpu_cycles == 0 || self.wobble_freq == 0 || self.wobble_amp == 0 {
            return gap;
        }
        let amplitude = self.wobble_amp as f32 / 200000.0f32;
        self.wobble_sin += (cpu_cycles.wrapping_mul(self.wobble_freq as u64)) as f32 / 10000000000000.0f32;
        if self.wobble_sin as f64 > 2.0 * PI {
            self.wobble_sin = (self.wobble_sin as f64 - 2.0 * PI) as f32;
        }
        let factor = 1.0f32 + self.wobble_sin.sin() * amplitude;
        let newgapf = self.wobble_rest + factor * gap as f32;
        let mut newgap = (newgapf + 0.5f32) as i32 as i64;
        if newgap < 1 {
            newgap = 1;
        }
        self.wobble_rest = newgapf - newgap as f32;
        newgap as u64
    }

    fn fetch_gap(&mut self, direction: &mut i64, read_tap: i64) -> Option<u64> {
        let (version, total, b) = {
            let img = self.image.as_ref()?;
            let last = img.data.len() as i64;
            if read_tap >= last || read_tap < 0 {
                return None;
            }
            (img.version, img.cycle_counter_total, img.data[read_tap as usize])
        };
        let gap = if version == 0 || b != 0 {
            (if b != 0 { b as u64 * 8 } else { ZERO_GAP_DELAY }) + SPEED_TUNING
        } else {
            let img = self.image.as_ref()?;
            let last = img.data.len() as i64;
            if read_tap >= last - 3 {
                return None;
            }
            *direction *= 4;
            let r = read_tap as usize;
            let g = img.data[r + 1] as u64 | (img.data[r + 2] as u64) << 8 | (img.data[r + 3] as u64) << 16;
            if g == 0 {
                ZERO_GAP_DELAY
            } else {
                g
            }
        };
        Some(self.wobble(gap, total))
    }

    /// VICE datasette_read_gap (regular tape behaviour), on a tape held whole.
    fn read_gap(&mut self, direction: i64) -> u64 {
        let Some(img) = self.image.as_mut() else { return 0 };
        let mut dir = direction;
        let read_tap: i64 = if direction > 0 {
            if img.pos >= img.data.len() {
                return 0;
            }
            img.pos as i64
        } else {
            let p = img.pos;
            if img.version == 0 || p < 4 || img.data[p - 4] != 0 {
                p as i64 - 1
            } else {
                // read_gap_backward_v1: was the previous gap a long one?
                let remember = p;
                let mut q = p - 4;
                let mut nz = 0;
                while nz < 3 && q != 0 {
                    q -= 1;
                    if img.data[q] != 0 {
                        nz += 1;
                    } else {
                        nz = 0;
                    }
                }
                while q < remember - 4 {
                    if q >= img.data.len() {
                        return 0;
                    }
                    if img.data[q] != 0 {
                        q += 1;
                    } else {
                        q += 4;
                    }
                }
                img.pos = remember;
                q as i64
            }
        };
        let Some(gap) = self.fetch_gap(&mut dir, read_tap) else { return 0 };
        let img = self.image.as_mut().unwrap();
        img.pos = (img.pos as i64 + dir).max(0) as usize;
        gap
    }

    /// Insert a tape (VICE datasette_set_tape_image); `None` ejects it.
    pub fn set_image(&mut self, image: Option<TapImage>, clk: u64) {
        self.image = image;
        self.changed = false;
        // a fresh image starts stopped (as does VICE's notape mode, by default)
        self.mode = Mode::Stop;
        self.internal_reset(clk);
        if self.image.is_some() {
            // the tape's length, for the counter (and, in VICE, the wobble)
            if let Some(img) = self.image.as_mut() {
                img.cycle_counter_total = 0;
                img.pos = 0;
            }
            loop {
                let gap = self.read_gap(1);
                let img = self.image.as_mut().unwrap();
                img.cycle_counter_total += gap / 8;
                if gap == 0 {
                    break;
                }
            }
            self.image.as_mut().unwrap().pos = 0;
        }
        self.sense = false;
        self.pulses = 0;
    }

    fn internal_reset(&mut self, clk: u64) {
        if matches!(self.mode, Mode::Play | Mode::Forward | Mode::Rewind) {
            self.alarm = None;
        }
        if self.image.is_some() {
            self.control(Mode::Stop, clk);
        } else {
            let m = self.mode;
            self.control(m, clk);
        }
        if let Some(img) = self.image.as_mut() {
            img.pos = 0;
            img.cycle_counter = 0;
        }
        self.long_gap_pending = 0;
        self.long_gap_elapsed = 0;
        self.last_direction = 0;
        self.motor_stop_clk = 0;
    }

    /// Machine reset (VICE DatasetteResetWithCPU): the machine's clock goes
    /// back to 0 here, so anything pending moves with it.
    pub fn reset(&mut self, old_clk: u64) {
        if let Some(a) = self.alarm.as_mut() {
            *a = a.saturating_sub(old_clk);
        }
        self.internal_reset(0);
    }

    fn start_motor(&mut self, clk: u64) {
        if self.alarm.is_none() {
            self.alarm = Some(clk + MOTOR_DELAY);
        }
    }

    /// The keys (VICE datasette_control).
    pub fn control(&mut self, mode: Mode, clk: u64) {
        self.last_write_clk = 0;
        match mode {
            Mode::Stop => {
                self.mode = Mode::Stop;
                self.sense = false;
            }
            Mode::Play => {
                self.mode = Mode::Play;
                self.sense = true;
                if self.motor {
                    self.start_motor(clk);
                }
            }
            Mode::Record => {
                self.mode = Mode::Record;
                self.sense = true;
            }
            Mode::Forward | Mode::Rewind => {
                self.mode = mode;
                if self.image.is_some() {
                    // datasette_forward / datasette_rewind
                    self.alarm = Some(clk + 1000);
                }
                self.sense = true;
                if self.motor {
                    self.start_motor(clk);
                }
            }
        }
    }

    /// $01 bit 5 (VICE datasette_set_motor).
    pub fn set_motor(&mut self, on: bool, clk: u64) {
        if on {
            self.motor_stop_clk = 0;
            if !self.motor {
                self.last_write_clk = 0;
                self.start_motor(clk);
                self.motor = true;
                self.motor_events += 1;
            }
        } else if self.motor && self.motor_stop_clk == 0 {
            self.motor_stop_clk = clk + MOTOR_DELAY;
            if self.alarm.is_none() {
                self.alarm = Some(self.motor_stop_clk);
            }
        }
    }

    /// The datasette alarm (VICE datasette_read_bit), dispatched at `clk`.
    /// Returns true when a pulse goes to CIA 1's FLAG input.
    pub fn fire(&mut self, clk: u64, cycles_per_second: u32) -> bool {
        let Some(due) = self.alarm.take() else { return false };
        let offset = clk.saturating_sub(due) as i64;
        let mut flux = false;
        if self.motor_stop_clk > 0 && clk >= self.motor_stop_clk {
            self.motor_stop_clk = 0;
            self.motor = false;
            self.motor_events += 1;
        }
        if !self.motor {
            return false;
        }
        if self.image.is_none() {
            if self.mode == Mode::Stop && self.motor_stop_clk > 0 {
                self.alarm = Some(self.motor_stop_clk);
            }
            return false;
        }
        let cps = cycles_per_second as f64;
        let (direction, speed): (i32, f64) = match self.mode {
            Mode::Play => {
                if self.long_gap_pending == 0 {
                    flux = true;
                }
                (1, DS_V_PLAY)
            }
            Mode::Forward => {
                let cc = self.image.as_ref().unwrap().cycle_counter as f64;
                (1, DS_RPS_FAST / DS_G * (4.0 * PI * DS_D * DS_V_PLAY / cps * 8.0 * cc + 4.0 * PI * PI * DS_R * DS_R).sqrt())
            }
            Mode::Rewind => {
                let img = self.image.as_ref().unwrap();
                let cc = img.cycle_counter_total.wrapping_sub(img.cycle_counter) as f64;
                (-1, DS_RPS_FAST / DS_G * (4.0 * PI * DS_D * DS_V_PLAY / cps * 8.0 * cc + 4.0 * PI * PI * DS_R * DS_R).sqrt())
            }
            Mode::Stop | Mode::Record => return false,
        };
        if flux {
            self.pulses += 1;
            self.last_pulse_clk = clk;
        }
        let mut gap: i64;
        if direction + self.last_direction == 0 {
            // the direction changed: only the part of the gap already gone by
            gap = self.read_gap(direction as i64) as i64;
            self.long_gap_pending = self.long_gap_elapsed;
            self.long_gap_elapsed = (gap as u64).wrapping_sub(self.long_gap_elapsed);
        }
        if self.long_gap_pending != 0 {
            gap = self.long_gap_pending as i64;
            self.long_gap_pending = 0;
        } else {
            gap = self.read_gap(direction as i64) as i64;
            if gap != 0 {
                self.long_gap_elapsed = 0;
            }
        }
        if gap == 0 {
            // the end of the tape (or its start, rewinding): the keys pop up
            self.control(Mode::Stop, clk);
            return flux;
        }
        if gap as u64 > MAX_GAP {
            self.long_gap_pending = gap as u64 - MAX_GAP;
            gap = MAX_GAP as i64;
        }
        self.long_gap_elapsed = self.long_gap_elapsed.wrapping_add(gap as u64);
        self.last_direction = direction;
        let img = self.image.as_mut().unwrap();
        if direction > 0 {
            img.cycle_counter += gap as u64 / 8;
        } else {
            img.cycle_counter = img.cycle_counter.wrapping_sub(gap as u64 / 8);
        }
        gap -= offset;
        if gap > 0 {
            self.alarm = Some(clk + (gap as f64 * (DS_V_PLAY / speed)) as u64);
        } else {
            // the pulse fell inside a DMA steal: due now
            self.alarm = Some(clk);
        }
        flux
    }

    /// $01 bit 3 changed (VICE datasette_toggle_write_bit): recording, each
    /// rising edge ends one pulse, written as its length.
    pub fn toggle_write_bit(&mut self, bit: bool, clk: u64) {
        if !(bit && self.mode == Mode::Record && self.motor && self.image.is_some()) {
            return;
        }
        if self.last_write_clk == 0 {
            self.last_write_clk = clk;
            return;
        }
        let t = clk - self.last_write_clk;
        self.last_write_clk = clk;
        if t < 7 {
            return;
        }
        let img = self.image.as_mut().unwrap();
        let put = |img: &mut TapImage, b: u8| {
            if img.pos < img.data.len() {
                img.data[img.pos] = b;
            } else {
                img.data.push(b);
            }
            img.pos += 1;
        };
        if t < 255 * 8 + 7 {
            put(img, (t / 8) as u8);
        } else {
            put(img, 0);
            if img.version >= 1 {
                put(img, t as u8);
                put(img, (t >> 8) as u8);
                put(img, (t >> 16) as u8);
            }
        }
        img.cycle_counter += (t & 0xffffff) / 8;
        if img.cycle_counter_total < img.cycle_counter {
            img.cycle_counter_total = img.cycle_counter;
        }
        self.changed = true;
    }

    /// Where the tape is, in seconds of playing time.
    pub fn counter_seconds(&self, cycles_per_second: u32) -> f64 {
        self.image.as_ref().map(|i| i.cycle_counter as f64 * 8.0 / cycles_per_second as f64).unwrap_or(0.0)
    }

    /// Move the tape at once (a debugger convenience, not a datasette key):
    /// to byte `pos` of the pulse data, the counter following.
    pub fn seek(&mut self, pos: usize) {
        let Some(img) = self.image.as_mut() else { return };
        let mut p = 0usize;
        let mut cc = 0u64;
        while p < pos.min(img.data.len()) {
            let b = img.data[p];
            if b != 0 || img.version == 0 {
                cc += (if b != 0 { b as u64 * 8 } else { ZERO_GAP_DELAY }) / 8;
                p += 1;
            } else if p + 3 < img.data.len() {
                let g = img.data[p + 1] as u64 | (img.data[p + 2] as u64) << 8 | (img.data[p + 3] as u64) << 16;
                cc += (if g == 0 { ZERO_GAP_DELAY } else { g }) / 8;
                p += 4;
            } else {
                break;
            }
        }
        img.pos = p;
        img.cycle_counter = cc;
        self.long_gap_pending = 0;
        self.long_gap_elapsed = 0;
        self.last_direction = 0;
    }
}

/// One file in a .t64 container.
pub struct T64File {
    pub name: String,
    pub start: u16,
    pub data: Vec<u8>,
}

/// The program files in a .t64 (load address first, like a PRG).
pub fn parse_t64(file: &[u8]) -> Result<Vec<T64File>, String> {
    if file.len() < 64 || !(file.starts_with(b"C64") || file[..32].windows(4).any(|w| w == b"tape" || w == b"TAPE")) {
        return Err("not a T64 file".into());
    }
    let max = u16::from_le_bytes([file[34], file[35]]) as usize;
    let mut used = u16::from_le_bytes([file[36], file[37]]) as usize;
    if used == 0 {
        used = 1;
    }
    struct E {
        name: String,
        start: u16,
        end: u16,
        off: usize,
    }
    let mut es = vec![];
    for i in 0..max.max(1) {
        let o = 64 + i * 32;
        if o + 32 > file.len() {
            break;
        }
        let e = &file[o..o + 32];
        if e[0] == 0 {
            continue;
        }
        let name: String = e[16..32].iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' }).collect::<String>().trim_end().to_string();
        es.push(E {
            name,
            start: u16::from_le_bytes([e[2], e[3]]),
            end: u16::from_le_bytes([e[4], e[5]]),
            off: u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize,
        });
        if es.len() >= used.max(max) {
            break;
        }
    }
    if es.is_empty() {
        return Err("the T64 holds no files".into());
    }
    // many T64s carry a wrong end address: the next file (or the end of the
    // container) bounds each one, as in VICE's t64 reader
    let mut offs: Vec<usize> = es.iter().map(|e| e.off).collect();
    offs.push(file.len());
    offs.sort();
    let mut out = vec![];
    for e in &es {
        if e.off >= file.len() {
            continue;
        }
        let bound = offs.iter().copied().find(|&o| o > e.off).unwrap_or(file.len());
        let want = (e.end as usize).wrapping_sub(e.start as usize);
        let len = if e.end > e.start { want.min(bound - e.off) } else { bound - e.off };
        let mut data = vec![e.start as u8, (e.start >> 8) as u8];
        data.extend_from_slice(&file[e.off..e.off + len]);
        out.push(T64File { name: e.name.clone(), start: e.start, data });
    }
    Ok(out)
}
