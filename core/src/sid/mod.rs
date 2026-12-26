//! MOS 6581/8580 SID: a port of reSID 1.0 as shipped in VICE 3.7.1
//! (src/resid, built with the new 8580 filter, VICE's default), including
//! its waveform tables, envelope pipeline, filter model and the
//! resampling FIR that VICE uses for its 48 kHz output.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from reSID (C) 1998-2010 Dag Lem, and VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

mod filter;
pub use filter::Filter;

use std::sync::OnceLock;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipModel {
    Mos6581 = 0,
    Mos8580 = 1,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    Fast,
    Interpolate,
    Resample,
    ResampleFastmem,
}

// ---------------------------------------------------------------- dac

/// build_dac_table (dac.cc): R-2R ladder with the 6581's missing
/// termination and imperfect 2R/R ratio.
pub(crate) fn build_dac_table(dac: &mut [u16], bits: usize, r2_div_r: f64, term: bool) {
    let mut vbit = [0f64; 12];
    for set_bit in 0..bits {
        let mut vn = 1.0f64;
        let r = 1.0f64;
        let r2 = r2_div_r * r;
        let mut rn = if term { r2 } else { f64::INFINITY };
        let mut bit = 0;
        while bit < set_bit {
            if rn == f64::INFINITY {
                rn = r + r2;
            } else {
                rn = r + r2 * rn / (r2 + rn);
            }
            bit += 1;
        }
        if rn == f64::INFINITY {
            rn = r2;
        } else {
            rn = r2 * rn / (r2 + rn);
            vn = vn * rn / r2;
        }
        bit += 1;
        while bit < bits {
            rn += r;
            let i = vn / rn;
            rn = r2 * rn / (r2 + rn);
            vn = rn * i;
            bit += 1;
        }
        vbit[set_bit] = vn;
    }
    for i in 0..(1usize << bits) {
        let mut x = i;
        let mut vo = 0f64;
        for j in 0..bits {
            vo += (x & 1) as f64 * vbit[j];
            x >>= 1;
        }
        dac[i] = ((((1usize << bits) - 1) as f64) * vo + 0.5) as u16;
    }
}

// ---------------------------------------------------------------- tables

struct Tables {
    /// [6581, 8580, 6581 with 3.7.1's pulse+saw table]
    model_wave: [[[u16; 4096]; 8]; 3],
    wave_dac: [[u16; 4096]; 2],
    env_dac: [[u16; 256]; 2],
}

/// Exact VICE 3.7.1 reSID for the oscillator read-back, instead of the later
/// fixes (trunk's 6581 noise fade time and pulse+saw table, libresidfp's
/// noise write-back rule). For lockstep checks against x64sc 3.7.1; the
/// debugger turns it on with VERA64_SID_VICE371=1. Taken by each SID when
/// its chip model is set.
pub static VICE371: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn vice371_now() -> bool {
    VICE371.load(std::sync::atomic::Ordering::Relaxed)
}

fn tables() -> &'static Tables {
    static T: OnceLock<Box<Tables>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new(Tables { model_wave: [[[0; 4096]; 8]; 3], wave_dac: [[0; 4096]; 2], env_dac: [[0; 256]; 2] });
        let dat: [[&[u8]; 4]; 2] = [
            [
                include_bytes!("wave6581__ST.dat"),
                include_bytes!("wave6581_P_T.dat"),
                include_bytes!("wave6581_PS_.dat"),
                include_bytes!("wave6581_PST.dat"),
            ],
            [
                include_bytes!("wave8580__ST.dat"),
                include_bytes!("wave8580_P_T.dat"),
                include_bytes!("wave8580_PS_.dat"),
                include_bytes!("wave8580_PST.dat"),
            ],
        ];
        for m in 0..2 {
            for (k, w) in [3usize, 5, 6, 7].iter().enumerate() {
                for i in 0..4096 {
                    t.model_wave[m][*w][i] = (dat[m][k][i] as u16) << 4;
                }
            }
            let mut acc: u32 = 0;
            for i in 0..4096 {
                let msb = acc & 0x800000;
                let inv: u32 = if msb != 0 { 0xffff_ffff } else { 0 };
                t.model_wave[m][0][i] = 0xfff;
                t.model_wave[m][1][i] = (((acc ^ inv) >> 11) & 0xffe) as u16;
                t.model_wave[m][2][i] = (acc >> 12) as u16;
                t.model_wave[m][4][i] = 0xfff;
                acc = acc.wrapping_add(0x1000);
            }
        }
        t.model_wave[2] = t.model_wave[0];
        let old: &[u8] = include_bytes!("wave6581_PS_371.dat");
        for i in 0..4096 {
            t.model_wave[2][6][i] = (old[i] as u16) << 4;
        }
        build_dac_table(&mut t.wave_dac[0], 12, 2.20, false);
        build_dac_table(&mut t.wave_dac[1], 12, 2.00, true);
        build_dac_table(&mut t.env_dac[0], 8, 2.20, false);
        build_dac_table(&mut t.env_dac[1], 8, 2.00, true);
        t
    })
}

// ---------------------------------------------------------------- waveform

// VICE trunk (after 3.7.1): 35000, was 9768 (noiselfsrinit tests)
const SHIFT_REGISTER_RESET_START_6581: i32 = 35000;
const SHIFT_REGISTER_RESET_START_6581_371: i32 = 9768;
const SHIFT_REGISTER_RESET_BIT_6581: i32 = 1000;
const SHIFT_REGISTER_RESET_START_8580: i32 = 2519864;
const SHIFT_REGISTER_RESET_BIT_8580: i32 = 315000;
const FLOATING_OUTPUT_TTL_START_6581: i32 = 182000;
const FLOATING_OUTPUT_TTL_BIT_6581: i32 = 1500;
const FLOATING_OUTPUT_TTL_START_8580: i32 = 4400000;
const FLOATING_OUTPUT_TTL_BIT_8580: i32 = 50000;

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Wave {
    pub accumulator: u32,
    msb_rising: bool,
    pub freq: u32,
    pub pw: u32,
    pub shift_register: u32,
    shift_register_reset: i32,
    shift_pipeline: i32,
    ring_msb_mask: u32,
    no_noise: u32,
    noise_output: u32,
    no_noise_or_noise_output: u32,
    no_pulse: u32,
    pulse_output: u32,
    pub waveform: u32,
    tri_saw_pipeline: u32,
    osc3: u32,
    pub test: u32,
    pub ring_mod: u32,
    pub sync: u32,
    waveform_output: u32,
    floating_output_ttl: i32,
    model: ChipModel,
    /// VICE371 when the chip model was set
    #[serde(skip, default = "vice371_now")]
    vice371: bool,
}

fn do_pre_writeback(waveform_prev: u32, waveform: u32, is6581: bool, vice371: bool) -> bool {
    if waveform_prev <= 0x8 {
        return false;
    }
    // No write-back when switching to plain noise, except from all four
    // waveforms ($F): libresidfp's do_writeback rule. 3.7.1 had the exception
    // for every source and failed noiselfsrinit; VICE trunk drops it (#if 0)
    // and fails 12 noise_writeback tests; this keeps both apart from
    // noise_writeback_check_F_to_8_old, as libresidfp does.
    if waveform == 8 && (vice371 || waveform_prev != 0xf) {
        return false;
    }
    if waveform_prev == 0xc {
        if is6581 {
            return false;
        } else if waveform != 0x9 && waveform != 0xe {
            return false;
        }
    }
    if is6581
        && ((((waveform_prev & 0x3) == 0x1) && ((waveform & 0x3) == 0x2))
            || (((waveform_prev & 0x3) == 0x2) && ((waveform & 0x3) == 0x1)))
    {
        return false;
    }
    true
}

impl Wave {
    fn new() -> Wave {
        let mut w = Wave {
            accumulator: 0x555555,
            msb_rising: false,
            freq: 0,
            pw: 0,
            shift_register: 0,
            shift_register_reset: 0,
            shift_pipeline: 0,
            ring_msb_mask: 0,
            no_noise: 0,
            noise_output: 0,
            no_noise_or_noise_output: 0,
            no_pulse: 0,
            pulse_output: 0,
            waveform: 0,
            tri_saw_pipeline: 0x555,
            osc3: 0,
            test: 0,
            ring_mod: 0,
            sync: 0,
            waveform_output: 0,
            floating_output_ttl: 0,
            model: ChipModel::Mos6581,
            vice371: vice371_now(),
        };
        w.reset();
        w
    }

    #[inline]
    fn wave_table(&self) -> &'static [u16; 4096] {
        let m = if self.vice371 && self.model == ChipModel::Mos6581 { 2 } else { self.model as usize };
        &tables().model_wave[m][(self.waveform & 7) as usize]
    }

    fn reset(&mut self) {
        self.freq = 0;
        self.pw = 0;
        self.msb_rising = false;
        self.waveform = 0;
        self.test = 0;
        self.ring_mod = 0;
        self.sync = 0;
        self.ring_msb_mask = 0;
        self.no_noise = 0xfff;
        self.no_pulse = 0xfff;
        self.pulse_output = 0xfff;
        self.shift_register = 0x7ffffe;
        self.shift_register_reset = 0;
        self.set_noise_output();
        self.shift_pipeline = 0;
        self.waveform_output = 0;
        self.osc3 = 0;
        self.floating_output_ttl = 0;
    }

    fn write_freq_lo(&mut self, v: u32) {
        self.freq = (self.freq & 0xff00) | (v & 0xff);
    }
    fn write_freq_hi(&mut self, v: u32) {
        self.freq = ((v << 8) & 0xff00) | (self.freq & 0xff);
    }
    fn write_pw_lo(&mut self, v: u32) {
        self.pw = (self.pw & 0xf00) | (v & 0x0ff);
        self.pulse_output = if (self.accumulator >> 12) >= self.pw { 0xfff } else { 0 };
    }
    fn write_pw_hi(&mut self, v: u32) {
        self.pw = ((v << 8) & 0xf00) | (self.pw & 0x0ff);
        self.pulse_output = if (self.accumulator >> 12) >= self.pw { 0xfff } else { 0 };
    }

    fn write_control(&mut self, control: u32) {
        let waveform_prev = self.waveform;
        let test_prev = self.test;
        self.waveform = (control >> 4) & 0x0f;
        self.test = control & 0x08;
        self.ring_mod = control & 0x04;
        self.sync = control & 0x02;
        self.ring_msb_mask = (((!control) >> 5) & (control >> 2) & 0x1) << 23;
        self.no_noise = if self.waveform & 0x8 != 0 { 0 } else { 0xfff };
        self.no_noise_or_noise_output = self.no_noise | self.noise_output;
        self.no_pulse = if self.waveform & 0x4 != 0 { 0 } else { 0xfff };
        let is6581 = self.model == ChipModel::Mos6581;
        if test_prev == 0 && self.test != 0 {
            self.accumulator = 0;
            self.shift_pipeline = 0;
            self.shift_register_reset = match (is6581, self.vice371) {
                (true, false) => SHIFT_REGISTER_RESET_START_6581,
                (true, true) => SHIFT_REGISTER_RESET_START_6581_371,
                _ => SHIFT_REGISTER_RESET_START_8580,
            };
            self.pulse_output = 0xfff;
        } else if test_prev != 0 && self.test == 0 {
            if do_pre_writeback(waveform_prev, self.waveform, is6581, self.vice371) {
                self.write_shift_register();
            }
            let bit0 = ((!self.shift_register) >> 17) & 0x1;
            self.shift_register = ((self.shift_register << 1) | bit0) & 0x7fffff;
            self.set_noise_output();
        }
        // set_waveform_output() needs the sync source; the SID calls it
    }

    fn wave_bitfade(&mut self) {
        self.waveform_output &= self.waveform_output >> 1;
        self.osc3 = self.waveform_output;
        if self.waveform_output != 0 {
            self.floating_output_ttl = if self.model == ChipModel::Mos6581 { FLOATING_OUTPUT_TTL_BIT_6581 } else { FLOATING_OUTPUT_TTL_BIT_8580 };
        }
    }

    fn shiftreg_bitfade(&mut self) {
        self.shift_register |= 1;
        self.shift_register |= self.shift_register << 1;
        self.set_noise_output();
        if self.shift_register != 0x7fffff {
            self.shift_register_reset = if self.model == ChipModel::Mos6581 { SHIFT_REGISTER_RESET_BIT_6581 } else { SHIFT_REGISTER_RESET_BIT_8580 };
        }
    }

    #[inline]
    fn clock(&mut self) {
        if self.test != 0 {
            if self.shift_register_reset != 0 {
                self.shift_register_reset -= 1;
                if self.shift_register_reset == 0 {
                    self.shiftreg_bitfade();
                }
            }
            self.pulse_output = 0xfff;
        } else {
            let next = (self.accumulator.wrapping_add(self.freq)) & 0xffffff;
            let bits_set = !self.accumulator & next;
            self.accumulator = next;
            self.msb_rising = bits_set & 0x800000 != 0;
            if bits_set & 0x080000 != 0 {
                self.shift_pipeline = 2;
            } else if self.shift_pipeline != 0 {
                self.shift_pipeline -= 1;
                if self.shift_pipeline == 0 {
                    self.clock_shift_register();
                }
            }
        }
    }

    fn clock_delta(&mut self, delta_t: i32) {
        if self.test != 0 {
            if self.shift_register_reset != 0 {
                self.shift_register_reset -= delta_t;
                if self.shift_register_reset <= 0 {
                    self.shift_register = 0x7fffff;
                    self.shift_register_reset = 0;
                    self.set_noise_output();
                }
            }
            self.pulse_output = 0xfff;
        } else {
            let mut delta_accumulator = (delta_t as u32).wrapping_mul(self.freq);
            let next = (self.accumulator.wrapping_add(delta_accumulator)) & 0xffffff;
            let bits_set = !self.accumulator & next;
            self.accumulator = next;
            self.msb_rising = bits_set & 0x800000 != 0;
            let mut shift_period: u32 = 0x100000;
            while delta_accumulator != 0 {
                if delta_accumulator < shift_period {
                    shift_period = delta_accumulator;
                    if shift_period <= 0x080000 {
                        if (self.accumulator.wrapping_sub(shift_period) & 0x080000) != 0 || (self.accumulator & 0x080000) == 0 {
                            break;
                        }
                    } else if (self.accumulator.wrapping_sub(shift_period) & 0x080000) != 0 && (self.accumulator & 0x080000) == 0 {
                        break;
                    }
                }
                self.clock_shift_register();
                delta_accumulator -= shift_period;
            }
            self.pulse_output = if (self.accumulator >> 12) >= self.pw { 0xfff } else { 0 };
        }
    }

    #[inline]
    fn clock_shift_register(&mut self) {
        let bit0 = ((self.shift_register >> 22) ^ (self.shift_register >> 17)) & 0x1;
        self.shift_register = ((self.shift_register << 1) | bit0) & 0x7fffff;
        self.set_noise_output();
    }

    #[inline]
    fn write_shift_register(&mut self) {
        let w = self.waveform_output;
        self.shift_register &= !((1 << 20) | (1 << 18) | (1 << 14) | (1 << 11) | (1 << 9) | (1 << 5) | (1 << 2) | (1 << 0))
            | ((w & 0x800) << 9)
            | ((w & 0x400) << 8)
            | ((w & 0x200) << 5)
            | ((w & 0x100) << 3)
            | ((w & 0x080) << 2)
            | ((w & 0x040) >> 1)
            | ((w & 0x020) >> 3)
            | ((w & 0x010) >> 4);
        self.noise_output &= w;
        self.no_noise_or_noise_output = self.no_noise | self.noise_output;
    }

    #[inline]
    fn set_noise_output(&mut self) {
        let s = self.shift_register;
        self.noise_output = ((s & 0x100000) >> 9)
            | ((s & 0x040000) >> 8)
            | ((s & 0x004000) >> 5)
            | ((s & 0x000800) >> 3)
            | ((s & 0x000200) >> 2)
            | ((s & 0x000020) << 1)
            | ((s & 0x000004) << 3)
            | ((s & 0x000001) << 4);
        self.no_noise_or_noise_output = self.no_noise | self.noise_output;
    }

    /// set_waveform_output(); `sync_src_acc` is the sync source's accumulator.
    #[inline]
    fn set_waveform_output(&mut self, sync_src_acc: u32) {
        if self.waveform != 0 {
            let ix = ((self.accumulator ^ (!sync_src_acc & self.ring_msb_mask)) >> 12) as usize;
            let wave = self.wave_table();
            self.waveform_output = wave[ix] as u32 & (self.no_pulse | self.pulse_output) & self.no_noise_or_noise_output;
            if (self.waveform & 0xc) == 0xc {
                let n = self.waveform_output;
                self.waveform_output = if self.model == ChipModel::Mos6581 {
                    if n < 0xf00 { 0 } else { n & (n << 1) & (n << 2) }
                } else if n < 0xfc0 {
                    n & (n << 1)
                } else {
                    0xfc0
                };
            }
            if (self.waveform & 3) != 0 && self.model == ChipModel::Mos8580 {
                self.osc3 = self.tri_saw_pipeline & (self.no_pulse | self.pulse_output) & self.no_noise_or_noise_output;
                self.tri_saw_pipeline = wave[ix] as u32;
            } else {
                self.osc3 = self.waveform_output;
            }
            if (self.waveform & 0x2) != 0 && (self.waveform & 0xd) != 0 && self.model == ChipModel::Mos6581 {
                self.accumulator &= (self.waveform_output << 12) | 0x7fffff;
            }
            if self.waveform > 0x8 && self.test == 0 && self.shift_pipeline != 1 {
                self.write_shift_register();
            }
        } else if self.floating_output_ttl != 0 {
            self.floating_output_ttl -= 1;
            if self.floating_output_ttl == 0 {
                self.wave_bitfade();
            }
        }
        self.pulse_output = if (self.accumulator >> 12) >= self.pw { 0xfff } else { 0 };
    }

    fn set_waveform_output_delta(&mut self, delta_t: i32, sync_src_acc: u32) {
        if self.waveform != 0 {
            let ix = ((self.accumulator ^ (!sync_src_acc & self.ring_msb_mask)) >> 12) as usize;
            self.waveform_output = self.wave_table()[ix] as u32 & (self.no_pulse | self.pulse_output) & self.no_noise_or_noise_output;
            self.osc3 = self.waveform_output;
            if (self.waveform & 0x2) != 0 && (self.waveform & 0xd) != 0 && self.model == ChipModel::Mos6581 {
                self.accumulator &= (self.waveform_output << 12) | 0x7fffff;
            }
            if self.waveform > 0x8 && self.test == 0 {
                self.write_shift_register();
            }
        } else if self.floating_output_ttl != 0 {
            self.floating_output_ttl -= delta_t;
            if self.floating_output_ttl <= 0 {
                self.floating_output_ttl = 0;
                self.osc3 = 0;
                self.waveform_output = 0;
            }
        }
    }

    #[inline]
    fn output(&self) -> i32 {
        tables().wave_dac[self.model as usize][self.waveform_output as usize] as i32
    }
}

// ---------------------------------------------------------------- envelope

const RATE_COUNTER_PERIOD: [u32; 16] = [8, 31, 62, 94, 148, 219, 266, 312, 391, 976, 1953, 3125, 3906, 11719, 19531, 31250];
const SUSTAIN_LEVEL: [u32; 16] = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff];

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum EnvState {
    Attack,
    DecaySustain,
    Release,
    Freezed,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Envelope {
    rate_counter: u32,
    rate_period: u32,
    exponential_counter: u32,
    exponential_counter_period: u32,
    new_exponential_counter_period: u32,
    pub envelope_counter: u32,
    env3: u32,
    envelope_pipeline: i32,
    exponential_pipeline: i32,
    state_pipeline: i32,
    hold_zero: bool,
    reset_rate_counter: bool,
    pub attack: u32,
    pub decay: u32,
    pub sustain: u32,
    pub release: u32,
    pub gate: u32,
    pub state: EnvState,
    next_state: EnvState,
    model: ChipModel,
}

impl Envelope {
    fn new() -> Envelope {
        let mut e = Envelope {
            rate_counter: 0,
            rate_period: 0,
            exponential_counter: 0,
            exponential_counter_period: 1,
            new_exponential_counter_period: 0,
            envelope_counter: 0xaa,
            env3: 0,
            envelope_pipeline: 0,
            exponential_pipeline: 0,
            state_pipeline: 0,
            hold_zero: false,
            reset_rate_counter: false,
            attack: 0,
            decay: 0,
            sustain: 0,
            release: 0,
            gate: 0,
            state: EnvState::Release,
            next_state: EnvState::Release,
            model: ChipModel::Mos6581,
        };
        e.reset();
        e
    }

    fn reset(&mut self) {
        self.envelope_pipeline = 0;
        self.exponential_pipeline = 0;
        self.state_pipeline = 0;
        self.attack = 0;
        self.decay = 0;
        self.sustain = 0;
        self.release = 0;
        self.gate = 0;
        self.rate_counter = 0;
        self.exponential_counter = 0;
        self.exponential_counter_period = 1;
        self.new_exponential_counter_period = 0;
        self.reset_rate_counter = false;
        self.state = EnvState::Release;
        self.rate_period = RATE_COUNTER_PERIOD[self.release as usize];
        self.hold_zero = false;
    }

    fn write_control(&mut self, control: u32) {
        let gate_next = control & 0x01;
        if self.gate != gate_next {
            self.next_state = if gate_next != 0 { EnvState::Attack } else { EnvState::Release };
            if self.next_state == EnvState::Attack {
                self.state = EnvState::DecaySustain;
                self.rate_period = RATE_COUNTER_PERIOD[self.decay as usize];
                self.state_pipeline = 2;
                if self.reset_rate_counter || self.exponential_pipeline == 2 {
                    self.envelope_pipeline = if self.exponential_counter_period == 1 || self.exponential_pipeline == 2 { 2 } else { 4 };
                } else if self.exponential_pipeline == 1 {
                    self.state_pipeline = 3;
                }
            } else {
                self.state_pipeline = if self.envelope_pipeline > 0 { 3 } else { 2 };
            }
            self.gate = gate_next;
        }
    }

    fn write_attack_decay(&mut self, v: u32) {
        self.attack = (v >> 4) & 0x0f;
        self.decay = v & 0x0f;
        if self.state == EnvState::Attack {
            self.rate_period = RATE_COUNTER_PERIOD[self.attack as usize];
        } else if self.state == EnvState::DecaySustain {
            self.rate_period = RATE_COUNTER_PERIOD[self.decay as usize];
        }
    }

    fn write_sustain_release(&mut self, v: u32) {
        self.sustain = (v >> 4) & 0x0f;
        self.release = v & 0x0f;
        if self.state == EnvState::Release {
            self.rate_period = RATE_COUNTER_PERIOD[self.release as usize];
        }
    }

    #[inline]
    fn clock(&mut self) {
        self.env3 = self.envelope_counter;
        if self.state_pipeline != 0 {
            self.state_change();
        }
        if self.envelope_pipeline != 0 {
            self.envelope_pipeline -= 1;
            if self.envelope_pipeline == 0 && !self.hold_zero {
                if self.state == EnvState::Attack {
                    self.envelope_counter = (self.envelope_counter + 1) & 0xff;
                    if self.envelope_counter == 0xff {
                        self.state = EnvState::DecaySustain;
                        self.rate_period = RATE_COUNTER_PERIOD[self.decay as usize];
                    }
                } else if self.state == EnvState::DecaySustain || self.state == EnvState::Release {
                    self.envelope_counter = self.envelope_counter.wrapping_sub(1) & 0xff;
                }
                self.set_exponential_counter();
            }
        }
        let mut exp_fired = false;
        if self.exponential_pipeline != 0 {
            self.exponential_pipeline -= 1;
            if self.exponential_pipeline == 0 {
                exp_fired = true;
                self.exponential_counter = 0;
                if (self.state == EnvState::DecaySustain && self.envelope_counter != SUSTAIN_LEVEL[self.sustain as usize])
                    || self.state == EnvState::Release
                {
                    self.envelope_pipeline = 1;
                }
            }
        }
        if !exp_fired && self.reset_rate_counter {
            self.rate_counter = 0;
            self.reset_rate_counter = false;
            if self.state == EnvState::Attack {
                self.exponential_counter = 0;
                self.envelope_pipeline = 2;
            } else if !self.hold_zero {
                self.exponential_counter += 1;
                if self.exponential_counter == self.exponential_counter_period {
                    self.exponential_pipeline = if self.exponential_counter_period != 1 { 2 } else { 1 };
                }
            }
        }
        if self.rate_counter != self.rate_period {
            self.rate_counter += 1;
            if self.rate_counter & 0x8000 != 0 {
                self.rate_counter = (self.rate_counter + 1) & 0x7fff;
            }
        } else {
            self.reset_rate_counter = true;
        }
    }

    fn clock_delta(&mut self, mut delta_t: i32) {
        if self.state_pipeline != 0 {
            match self.next_state {
                EnvState::Attack => {
                    self.state = EnvState::Attack;
                    self.hold_zero = false;
                    self.rate_period = RATE_COUNTER_PERIOD[self.attack as usize];
                }
                EnvState::Release => {
                    self.state = EnvState::Release;
                    self.rate_period = RATE_COUNTER_PERIOD[self.release as usize];
                }
                EnvState::Freezed => self.hold_zero = true,
                _ => {}
            }
            self.state_pipeline = 0;
        }
        let mut rate_step = self.rate_period as i32 - self.rate_counter as i32;
        if rate_step <= 0 {
            rate_step += 0x7fff;
        }
        while delta_t != 0 {
            if delta_t < rate_step {
                self.rate_counter = (self.rate_counter as i32 + delta_t) as u32;
                if self.rate_counter & 0x8000 != 0 {
                    self.rate_counter = (self.rate_counter + 1) & 0x7fff;
                }
                return;
            }
            self.rate_counter = 0;
            delta_t -= rate_step;
            let fire = if self.state == EnvState::Attack {
                true
            } else {
                self.exponential_counter += 1;
                self.exponential_counter == self.exponential_counter_period
            };
            if fire {
                self.exponential_counter = 0;
                if self.hold_zero {
                    rate_step = self.rate_period as i32;
                    continue;
                }
                match self.state {
                    EnvState::Attack => {
                        self.envelope_counter = (self.envelope_counter + 1) & 0xff;
                        if self.envelope_counter == 0xff {
                            self.state = EnvState::DecaySustain;
                            self.rate_period = RATE_COUNTER_PERIOD[self.decay as usize];
                        }
                    }
                    EnvState::DecaySustain => {
                        if self.envelope_counter != SUSTAIN_LEVEL[self.sustain as usize] {
                            self.envelope_counter = self.envelope_counter.wrapping_sub(1);
                        }
                    }
                    EnvState::Release => self.envelope_counter = self.envelope_counter.wrapping_sub(1) & 0xff,
                    EnvState::Freezed => {}
                }
                self.set_exponential_counter();
                if self.new_exponential_counter_period > 0 {
                    self.exponential_counter_period = self.new_exponential_counter_period;
                    self.new_exponential_counter_period = 0;
                    if self.next_state == EnvState::Freezed {
                        self.hold_zero = true;
                    }
                }
            }
            rate_step = self.rate_period as i32;
        }
    }

    #[inline]
    fn state_change(&mut self) {
        self.state_pipeline -= 1;
        match self.next_state {
            EnvState::Attack => {
                if self.state_pipeline == 0 {
                    self.state = EnvState::Attack;
                    self.rate_period = RATE_COUNTER_PERIOD[self.attack as usize];
                    self.hold_zero = false;
                }
            }
            EnvState::Release => {
                if (self.state == EnvState::Attack && self.state_pipeline == 0)
                    || (self.state == EnvState::DecaySustain && self.state_pipeline == 1)
                {
                    self.state = EnvState::Release;
                    self.rate_period = RATE_COUNTER_PERIOD[self.release as usize];
                }
            }
            _ => {}
        }
    }

    #[inline]
    fn set_exponential_counter(&mut self) {
        match self.envelope_counter {
            0xff => self.exponential_counter_period = 1,
            0x5d => self.exponential_counter_period = 2,
            0x36 => self.exponential_counter_period = 4,
            0x1a => self.exponential_counter_period = 8,
            0x0e => self.exponential_counter_period = 16,
            0x06 => self.exponential_counter_period = 30,
            0x00 => {
                self.exponential_counter_period = 1;
                self.hold_zero = true;
            }
            _ => {}
        }
    }

    #[inline]
    fn output(&self) -> i32 {
        tables().env_dac[self.model as usize][self.envelope_counter as usize] as i32
    }
}

// ---------------------------------------------------------------- voice

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Voice {
    pub wave: Wave,
    pub envelope: Envelope,
    wave_zero: i32,
}

impl Voice {
    fn new() -> Voice {
        let mut v = Voice { wave: Wave::new(), envelope: Envelope::new(), wave_zero: 0 };
        v.set_chip_model(ChipModel::Mos6581);
        v
    }
    fn set_chip_model(&mut self, m: ChipModel) {
        self.wave.model = m;
        self.wave.vice371 = vice371_now();
        self.envelope.model = m;
        self.wave_zero = if m == ChipModel::Mos6581 { 0x380 } else { 0x9e0 };
    }
    #[inline]
    fn output(&self) -> i32 {
        (self.wave.output() - self.wave_zero).wrapping_mul(self.envelope.output())
    }
}

// ---------------------------------------------------------------- external filter

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct ExtFilter {
    enabled: bool,
    vlp: i32,
    vhp: i32,
    w0lp_1_s7: i32,
    w0hp_1_s17: i32,
}

impl ExtFilter {
    fn new() -> ExtFilter {
        ExtFilter {
            enabled: true,
            vlp: 0,
            vhp: 0,
            w0lp_1_s7: (1e-6 / (1e-6 + 1e4 * 1e-9) * (1 << 7) as f64 + 0.5) as i32,
            w0hp_1_s17: (1e-6 / (1e-6 + 1e3 * 1e-5) * (1 << 17) as f64 + 0.5) as i32,
        }
    }
    fn reset(&mut self) {
        self.vlp = 0;
        self.vhp = 0;
    }
    #[inline]
    fn clock(&mut self, vi: i16) {
        if !self.enabled {
            self.vlp = (vi as i32) << 11;
            self.vhp = 0;
            return;
        }
        let d = (((vi as i32 as u32) << 11).wrapping_sub(self.vlp as u32)) as i32;
        let dvlp = self.w0lp_1_s7.wrapping_mul(d) >> 7;
        let dvhp = self.w0hp_1_s17.wrapping_mul(self.vlp.wrapping_sub(self.vhp)) >> 17;
        self.vlp = self.vlp.wrapping_add(dvlp);
        self.vhp = self.vhp.wrapping_add(dvhp);
    }
    fn clock_delta(&mut self, mut delta_t: i32, vi: i16) {
        if !self.enabled {
            self.vlp = (vi as i32) << 11;
            self.vhp = 0;
            return;
        }
        let mut dt = 8;
        while delta_t != 0 {
            if delta_t < dt {
                dt = delta_t;
            }
            let dvlp = ((self.w0lp_1_s7 * dt) >> 3).wrapping_mul(((vi as i32) << 11).wrapping_sub(self.vlp)) >> 4;
            let dvhp = ((self.w0hp_1_s17 * dt) >> 3).wrapping_mul(self.vlp.wrapping_sub(self.vhp)) >> 14;
            self.vlp = self.vlp.wrapping_add(dvlp);
            self.vhp = self.vhp.wrapping_add(dvhp);
            delta_t -= dt;
        }
    }
    #[inline]
    fn output(&self) -> i32 {
        (self.vlp.wrapping_sub(self.vhp)) >> 11
    }
}

// ---------------------------------------------------------------- SID

const FIR_N: i32 = 125;
const FIR_RES: i32 = 285;
const FIR_RES_FASTMEM: i32 = 51473;
const FIR_SHIFT: i32 = 15;
const RINGSIZE: usize = 1 << 14;
const RINGMASK: usize = RINGSIZE - 1;
const FIXP_SHIFT: i32 = 16;
const FIXP_MASK: i32 = 0xffff;

#[inline]
fn clip(v: i32) -> i16 {
    v.clamp(-32768, 32767) as i16
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Sid {
    pub model: ChipModel,
    pub voice: [Voice; 3],
    pub filter: Filter,
    extfilt: ExtFilter,
    pub bus_value: u32,
    bus_value_ttl: i32,
    databus_ttl: i32,
    write_pipeline: i32,
    write_address: u32,
    clock_frequency: f64,
    sampling: Sampling,
    cycles_per_sample: i32,
    sample_offset: i32,
    sample_index: usize,
    sample_prev: i16,
    sample_now: i16,
    fir_n: i32,
    fir_res: i32,
    fir_beta: f64,
    fir_f_cycles_per_sample: f64,
    fir_filter_scale: f64,
    sample: Vec<i16>,
    #[serde(skip)]
    fir: std::sync::Arc<Vec<i16>>,
}

fn i0(x: f64) -> f64 {
    let i0e = 1e-6;
    let mut sum = 1.0f64;
    let mut u = 1.0f64;
    let mut n = 1.0f64;
    let halfx = x / 2.0;
    loop {
        let temp = halfx / n;
        n += 1.0;
        u *= temp * temp;
        sum += u;
        if u < i0e * sum {
            break;
        }
    }
    sum
}

impl Default for Sid {
    fn default() -> Self {
        Sid::new()
    }
}

impl Sid {
    /// After loading a snapshot: the resampling FIR table isn't stored; take it from a running SID.
    pub fn share_fir(&mut self, from: &Sid) {
        self.fir = from.fir.clone();
    }

    pub fn new() -> Sid {
        let mut s = Sid {
            model: ChipModel::Mos6581,
            voice: [Voice::new(), Voice::new(), Voice::new()],
            filter: Filter::new(),
            extfilt: ExtFilter::new(),
            bus_value: 0,
            bus_value_ttl: 0,
            databus_ttl: 0,
            write_pipeline: 0,
            write_address: 0,
            clock_frequency: 0.0,
            sampling: Sampling::Fast,
            cycles_per_sample: 0,
            sample_offset: 0,
            sample_index: 0,
            sample_prev: 0,
            sample_now: 0,
            fir_n: 0,
            fir_res: 0,
            fir_beta: 0.0,
            fir_f_cycles_per_sample: 0.0,
            fir_filter_scale: 0.0,
            sample: Vec::new(),
            fir: std::sync::Arc::new(Vec::new()),
        };
        s.set_sampling_parameters(985248.0, Sampling::Fast, 44100.0, -1.0, 0.97);
        s
    }

    pub fn set_chip_model(&mut self, m: ChipModel) {
        self.model = m;
        self.databus_ttl = if m == ChipModel::Mos8580 { 0xa2000 } else { 0x1d00 };
        for v in self.voice.iter_mut() {
            v.set_chip_model(m);
        }
        self.filter.set_chip_model(m);
    }

    pub fn reset(&mut self) {
        for v in self.voice.iter_mut() {
            v.wave.reset();
            v.envelope.reset();
        }
        self.filter.reset();
        self.extfilt.reset();
        self.bus_value = 0;
        self.bus_value_ttl = 0;
    }

    pub fn input(&mut self, sample: i16) {
        self.filter.input(sample);
    }
    pub fn set_voice_mask(&mut self, mask: u32) {
        self.filter.set_voice_mask(mask);
    }
    pub fn enable_filter(&mut self, e: bool) {
        self.filter.enable_filter(e);
    }
    pub fn adjust_filter_bias(&mut self, bias: f64) {
        self.filter.adjust_filter_bias(bias);
    }
    pub fn enable_external_filter(&mut self, e: bool) {
        self.extfilt.enabled = e;
    }

    /// Register read ($19-$1C update the data bus; others return the bus).
    pub fn read(&mut self, offset: u32) -> u8 {
        match offset {
            0x19 | 0x1a => {
                self.bus_value = 0xff;
                self.bus_value_ttl = self.databus_ttl;
            }
            0x1b => {
                self.bus_value = self.voice[2].wave.osc3 >> 4;
                self.bus_value_ttl = self.databus_ttl;
            }
            0x1c => {
                self.bus_value = self.voice[2].envelope.env3;
                self.bus_value_ttl = self.databus_ttl;
            }
            _ => {}
        }
        self.bus_value as u8
    }

    pub fn write(&mut self, offset: u32, value: u32) {
        self.write_address = offset;
        self.bus_value = value;
        self.bus_value_ttl = self.databus_ttl;
        if self.sampling == Sampling::Fast && self.model == ChipModel::Mos8580 {
            self.write_pipeline = 1;
        } else {
            self.do_write();
        }
    }

    fn sync_src(&self, i: usize) -> usize {
        // voice[0] syncs from voice[2], voice[1] from voice[0], voice[2] from voice[1]
        (i + 2) % 3
    }

    fn set_wave_output_voice(&mut self, i: usize) {
        let src = self.voice[self.sync_src(i)].wave.accumulator;
        self.voice[i].wave.set_waveform_output(src);
    }

    fn do_write(&mut self) {
        let v = self.bus_value;
        let a = self.write_address;
        match a {
            0x00..=0x14 => {
                let n = (a / 7) as usize;
                match a % 7 {
                    0 => self.voice[n].wave.write_freq_lo(v),
                    1 => self.voice[n].wave.write_freq_hi(v),
                    2 => self.voice[n].wave.write_pw_lo(v),
                    3 => self.voice[n].wave.write_pw_hi(v),
                    4 => {
                        let had = self.voice[n].wave.waveform;
                        self.voice[n].wave.write_control(v);
                        self.voice[n].envelope.write_control(v);
                        if self.voice[n].wave.waveform != 0 {
                            self.set_wave_output_voice(n);
                        } else if had != 0 {
                            let w = &mut self.voice[n].wave;
                            w.floating_output_ttl = if w.model == ChipModel::Mos6581 { FLOATING_OUTPUT_TTL_START_6581 } else { FLOATING_OUTPUT_TTL_START_8580 };
                        }
                    }
                    5 => self.voice[n].envelope.write_attack_decay(v),
                    _ => self.voice[n].envelope.write_sustain_release(v),
                }
            }
            0x15 => self.filter.write_fc_lo(v),
            0x16 => self.filter.write_fc_hi(v),
            0x17 => self.filter.write_res_filt(v),
            0x18 => self.filter.write_mode_vol(v),
            _ => {}
        }
        self.write_pipeline = 0;
    }

    #[inline]
    pub fn output(&self) -> i32 {
        self.extfilt.output()
    }

    /// One cycle (SID::clock()).
    #[inline]
    pub fn clock(&mut self) {
        for v in self.voice.iter_mut() {
            v.envelope.clock();
        }
        for v in self.voice.iter_mut() {
            v.wave.clock();
        }
        self.synchronize_all();
        for i in 0..3 {
            self.set_wave_output_voice(i);
        }
        let (o0, o1, o2) = (self.voice[0].output(), self.voice[1].output(), self.voice[2].output());
        self.filter.clock(o0, o1, o2);
        let fo = self.filter.output();
        self.extfilt.clock(fo);
        if self.write_pipeline != 0 {
            self.do_write();
        }
        self.bus_value_ttl = self.bus_value_ttl.wrapping_sub(1);
        if self.bus_value_ttl == 0 {
            self.bus_value = 0;
        }
    }

    #[inline]
    fn synchronize_all(&mut self) {
        // WaveformGenerator::synchronize() for each voice in order; each
        // resets its sync_dest (voice[(i+1)%3])
        for i in 0..3 {
            let dest = (i + 1) % 3;
            let src = self.sync_src(i);
            let w = &self.voice[i].wave;
            if w.msb_rising && self.voice[dest].wave.sync != 0 && !(w.sync != 0 && self.voice[src].wave.msb_rising) {
                self.voice[dest].wave.accumulator = 0;
            }
        }
    }

    /// SID::clock(cycle_count delta_t)
    pub fn clock_delta(&mut self, mut delta_t: i32) {
        if self.write_pipeline != 0 && delta_t > 0 {
            self.write_pipeline = 0;
            self.clock_delta(1);
            self.do_write();
            delta_t -= 1;
        }
        if delta_t <= 0 {
            return;
        }
        self.bus_value_ttl -= delta_t;
        if self.bus_value_ttl <= 0 {
            self.bus_value = 0;
            self.bus_value_ttl = 0;
        }
        for v in self.voice.iter_mut() {
            v.envelope.clock_delta(delta_t);
        }
        let mut delta_t_osc = delta_t;
        while delta_t_osc != 0 {
            let mut delta_t_min = delta_t_osc;
            for i in 0..3 {
                let dest = (i + 1) % 3;
                let w = &self.voice[i].wave;
                if !(self.voice[dest].wave.sync != 0 && w.freq != 0) {
                    continue;
                }
                let freq = w.freq;
                let acc = w.accumulator;
                let delta_acc = (if acc & 0x800000 != 0 { 0x1000000 } else { 0x800000 }) - acc;
                let mut next = (delta_acc / freq) as i32;
                if delta_acc % freq != 0 {
                    next += 1;
                }
                if next < delta_t_min {
                    delta_t_min = next;
                }
            }
            for v in self.voice.iter_mut() {
                v.wave.clock_delta(delta_t_min);
            }
            self.synchronize_all();
            delta_t_osc -= delta_t_min;
        }
        for i in 0..3 {
            let src = self.voice[self.sync_src(i)].wave.accumulator;
            self.voice[i].wave.set_waveform_output_delta(delta_t, src);
        }
        let (o0, o1, o2) = (self.voice[0].output(), self.voice[1].output(), self.voice[2].output());
        self.filter.clock_delta(delta_t, o0, o1, o2);
        let fo = self.filter.output();
        self.extfilt.clock_delta(delta_t, fo);
    }

    pub fn set_sampling_parameters(&mut self, clock_freq: f64, method: Sampling, sample_freq: f64, mut pass_freq: f64, filter_scale: f64) -> bool {
        let resample = matches!(method, Sampling::Resample | Sampling::ResampleFastmem);
        if resample {
            if FIR_N as f64 * clock_freq / sample_freq >= RINGSIZE as f64 {
                return false;
            }
            if pass_freq < 0.0 {
                pass_freq = 20000.0;
                if 2.0 * pass_freq / sample_freq >= 0.9 {
                    pass_freq = 0.9 * sample_freq / 2.0;
                }
            } else if pass_freq > 0.9 * sample_freq / 2.0 {
                return false;
            }
            if !(0.9..=1.0).contains(&filter_scale) {
                return false;
            }
        }
        self.clock_frequency = clock_freq;
        self.sampling = method;
        self.cycles_per_sample = (clock_freq / sample_freq * (1 << FIXP_SHIFT) as f64 + 0.5) as i32;
        self.sample_offset = 0;
        self.sample_prev = 0;
        self.sample_now = 0;
        if !resample {
            self.sample = Vec::new();
            self.fir = std::sync::Arc::new(Vec::new());
            return true;
        }
        self.sample = vec![0; RINGSIZE * 2];
        self.sample_index = 0;
        let pi = 3.1415926535897932385f64;
        let a = -20.0 * (1.0 / (1u32 << 16) as f64).log10();
        let dw = (1.0 - 2.0 * pass_freq / sample_freq) * pi * 2.0;
        let wc = pi;
        let beta = 0.1102 * (a - 8.7);
        let i0beta = i0(beta);
        let mut n = ((a - 7.95) / (2.285 * dw) + 0.5) as i32;
        n += n & 1;
        let f_samples_per_cycle = sample_freq / clock_freq;
        let f_cycles_per_sample = clock_freq / sample_freq;
        let mut fir_n_new = (n as f64 * f_cycles_per_sample) as i32 + 1;
        fir_n_new |= 1;
        let res = if method == Sampling::Resample { FIR_RES } else { FIR_RES_FASTMEM };
        let nn = ((res as f64 / f_cycles_per_sample).ln() / 2.0f64.ln()).ceil() as i32;
        let fir_res_new = 1 << nn;
        if !self.fir.is_empty()
            && fir_res_new == self.fir_res
            && fir_n_new == self.fir_n
            && beta == self.fir_beta
            && f_cycles_per_sample == self.fir_f_cycles_per_sample
            && self.fir_filter_scale == filter_scale
        {
            return true;
        }
        self.fir_res = fir_res_new;
        self.fir_n = fir_n_new;
        self.fir_beta = beta;
        self.fir_f_cycles_per_sample = f_cycles_per_sample;
        self.fir_filter_scale = filter_scale;
        let mut fir = vec![0i16; (self.fir_n * self.fir_res) as usize];
        for i in 0..self.fir_res {
            let fir_offset = i * self.fir_n + self.fir_n / 2;
            let j_offset = i as f64 / self.fir_res as f64;
            for j in -self.fir_n / 2..=self.fir_n / 2 {
                let jx = j as f64 - j_offset;
                let wt = wc * jx / f_cycles_per_sample;
                let temp = jx / (self.fir_n / 2) as f64;
                let kaiser = if temp.abs() <= 1.0 { i0(beta * (1.0 - temp * temp).sqrt()) / i0beta } else { 0.0 };
                let sincwt = if wt.abs() >= 1e-6 { wt.sin() / wt } else { 1.0 };
                let val = (1 << FIR_SHIFT) as f64 * filter_scale * f_samples_per_cycle * wc / pi * sincwt * kaiser;
                // round(): C99 round, half away from zero
                fir[(fir_offset + j) as usize] = val.round() as i32 as i16;
            }
        }
        self.fir = std::sync::Arc::new(fir);
        true
    }

    /// SID::clock(delta_t, buf, n): run up to delta_t cycles producing up
    /// to n samples; delta_t is reduced by the cycles run.
    pub fn clock_samples(&mut self, delta_t: &mut i32, buf: &mut [i16], n: usize) -> usize {
        match self.sampling {
            Sampling::Fast => self.clock_fast(delta_t, buf, n),
            Sampling::Interpolate => self.clock_interpolate(delta_t, buf, n),
            Sampling::Resample => self.clock_resample(delta_t, buf, n),
            Sampling::ResampleFastmem => self.clock_resample_fastmem(delta_t, buf, n),
        }
    }

    fn clock_fast(&mut self, delta_t: &mut i32, buf: &mut [i16], n: usize) -> usize {
        let mut s = 0;
        while s < n {
            let next = self.sample_offset + self.cycles_per_sample + (1 << (FIXP_SHIFT - 1));
            let mut dts = next >> FIXP_SHIFT;
            if dts > *delta_t {
                dts = *delta_t;
            }
            self.clock_delta(dts);
            *delta_t -= dts;
            if *delta_t == 0 {
                self.sample_offset -= dts << FIXP_SHIFT;
                break;
            }
            self.sample_offset = (next & FIXP_MASK) - (1 << (FIXP_SHIFT - 1));
            buf[s] = self.output() as i16;
            s += 1;
        }
        s
    }

    fn clock_interpolate(&mut self, delta_t: &mut i32, buf: &mut [i16], n: usize) -> usize {
        let mut s = 0;
        while s < n {
            let next = self.sample_offset + self.cycles_per_sample;
            let mut dts = next >> FIXP_SHIFT;
            if dts > *delta_t {
                dts = *delta_t;
            }
            let mut i = dts;
            while i > 0 {
                self.clock();
                if i <= 2 {
                    self.sample_prev = self.sample_now;
                    self.sample_now = self.output() as i16;
                }
                i -= 1;
            }
            *delta_t -= dts;
            if *delta_t == 0 {
                self.sample_offset -= dts << FIXP_SHIFT;
                break;
            }
            self.sample_offset = next & FIXP_MASK;
            buf[s] = (self.sample_prev as i32 + ((self.sample_offset * (self.sample_now as i32 - self.sample_prev as i32)) >> FIXP_SHIFT)) as i16;
            s += 1;
        }
        s
    }

    fn clock_resample(&mut self, delta_t: &mut i32, buf: &mut [i16], n: usize) -> usize {
        let fir = self.fir.clone();
        let fir_n = self.fir_n as usize;
        let mut s = 0;
        while s < n {
            let next = self.sample_offset + self.cycles_per_sample;
            let mut dts = next >> FIXP_SHIFT;
            if dts > *delta_t {
                dts = *delta_t;
            }
            for _ in 0..dts {
                self.clock();
                let o = clip(self.output());
                self.sample[self.sample_index] = o;
                self.sample[self.sample_index + RINGSIZE] = o;
                self.sample_index = (self.sample_index + 1) & RINGMASK;
            }
            *delta_t -= dts;
            if *delta_t == 0 {
                self.sample_offset -= dts << FIXP_SHIFT;
                break;
            }
            self.sample_offset = next & FIXP_MASK;
            let mut fir_offset = (self.sample_offset * self.fir_res) >> FIXP_SHIFT;
            let fir_offset_rmd = (self.sample_offset * self.fir_res) & FIXP_MASK;
            let mut ss = self.sample_index + RINGSIZE - fir_n - 1;
            let f0 = fir_offset as usize * fir_n;
            let mut v1: i32 = 0;
            for j in 0..fir_n {
                v1 = v1.wrapping_add(self.sample[ss + j] as i32 * fir[f0 + j] as i32);
            }
            fir_offset += 1;
            if fir_offset == self.fir_res {
                fir_offset = 0;
                ss += 1;
            }
            let f1 = fir_offset as usize * fir_n;
            let mut v2: i32 = 0;
            for k in 0..fir_n {
                v2 = v2.wrapping_add(self.sample[ss + k] as i32 * fir[f1 + k] as i32);
            }
            let mut v = v1.wrapping_add(((fir_offset_rmd as u32).wrapping_mul(v2.wrapping_sub(v1) as u32) >> FIXP_SHIFT) as i32);
            v >>= FIR_SHIFT;
            buf[s] = clip(v);
            s += 1;
        }
        s
    }

    fn clock_resample_fastmem(&mut self, delta_t: &mut i32, buf: &mut [i16], n: usize) -> usize {
        let fir = self.fir.clone();
        let fir_n = self.fir_n as usize;
        let mut s = 0;
        while s < n {
            let next = self.sample_offset + self.cycles_per_sample;
            let mut dts = next >> FIXP_SHIFT;
            if dts > *delta_t {
                dts = *delta_t;
            }
            for _ in 0..dts {
                self.clock();
                let o = self.output() as i16;
                self.sample[self.sample_index] = o;
                self.sample[self.sample_index + RINGSIZE] = o;
                self.sample_index = (self.sample_index + 1) & RINGMASK;
            }
            *delta_t -= dts;
            if *delta_t == 0 {
                self.sample_offset -= dts << FIXP_SHIFT;
                break;
            }
            self.sample_offset = next & FIXP_MASK;
            let fir_offset = (self.sample_offset * self.fir_res) >> FIXP_SHIFT;
            let ss = self.sample_index + RINGSIZE - fir_n;
            let f0 = fir_offset as usize * fir_n;
            let mut v: i32 = 0;
            for j in 0..fir_n {
                v = v.wrapping_add(self.sample[ss + j] as i32 * fir[f0 + j] as i32);
            }
            v >>= FIR_SHIFT;
            buf[s] = clip(v);
            s += 1;
        }
        s
    }

    /// Fixed-point phase of the next output sample (debug/alignment).
    pub fn set_sample_offset(&mut self, v: i32) {
        self.sample_offset = v;
    }
    pub fn sample_offset(&self) -> i32 {
        self.sample_offset
    }
    pub fn cycles_per_sample(&self) -> i32 {
        self.cycles_per_sample
    }

    /// OSC3 / ENV3 without touching the bus (for debuggers).
    pub fn peek_osc3(&self) -> u8 {
        (self.voice[2].wave.osc3 >> 4) as u8
    }
    pub fn peek_env3(&self) -> u8 {
        self.voice[2].envelope.env3 as u8
    }
}
