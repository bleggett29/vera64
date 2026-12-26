//! The SID as VICE's sound system drives it (sound.c + sid/resid.cc):
//! the chip is clocked up to the current cycle on every SID access and
//! whenever samples are wanted, producing 16-bit mono samples at 48 kHz
//! with reSID's resampling FIR (passband 90 %, gain 97 %), VICE's defaults.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE, (C) the VICE Team, and reSID, (C) Dag Lem.
// Licensed under the GNU General Public License v3 or later.

use crate::sid::{ChipModel, Sampling, Sid};

pub const SAMPLE_RATE: u32 = 48000;
pub const PAL_CLOCK: u32 = 985248;
/// See `SidAudio::reset`.
pub const RESET_CLOCK_LAG: u64 = 63;

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct SidAudio {
    pub sid: Box<Sid>,
    /// false = VICE with sound switched off (`+sound`): the chip is not
    /// emulated and reads return VICE's fallback values.
    pub enabled: bool,
    last_clk: u64,
    /// Samples produced and not yet taken.
    pub samples: Vec<i16>,
    /// Keep samples (otherwise they are dropped after being computed).
    pub collect: bool,
    /// A second, independent tap for a live player (the GUI); filled while `live_on`.
    pub live: Vec<i16>,
    pub live_on: bool,
    /// Register file as written (VICE siddata, for peeks).
    pub regs: [u8; 0x20],
    pub last_read: u8,
    /// C64 clock rate the SID is resampled from (PAL 985248, NTSC 1022730).
    pub clock: u32,
    /// See `reset`: one raster line (63 cycles on PAL).
    pub reset_lag: u64,
    buf: Vec<i16>,
    /// Optional log of register writes (clk, reg, value).
    pub write_log: Option<Vec<(u64, u8, u8)>>,
    /// The streaming WAV feed on the SID's EXT IN pin: a playlist (queue) of
    /// files, loop on/off and a level. `None` = detached: the pin gets 0 and
    /// the voice mask is the normal 0x07, so the chip sounds exactly as it does
    /// without this feature. `$D417` bit 3 routes the feed through the filter
    /// and the `$D418` mix bit for it passes it straight out; the `$D418`
    /// volume and filter modes apply inside the chip, as to any other source.
    #[serde(skip)]
    pub input: Option<Box<crate::feed::AudioFeed>>,
}

impl SidAudio {
    pub fn new(model: ChipModel) -> SidAudio {
        let mut a = SidAudio {
            sid: Box::new(Sid::new()),
            enabled: true,
            last_clk: 0,
            samples: Vec::new(),
            collect: false,
            live: Vec::new(),
            live_on: false,
            regs: [0; 0x20],
            last_read: 0,
            clock: PAL_CLOCK,
            reset_lag: RESET_CLOCK_LAG,
            buf: vec![0; 4096],
            write_log: None,
            input: None,
        };
        a.configure(model);
        a
    }

    /// A SID resampled from a given C64 clock (PAL 985248, NTSC 1022730).
    pub fn new_with_clock(model: ChipModel, clock: u32) -> SidAudio {
        let mut a = SidAudio::new(model);
        if clock != a.clock {
            a.clock = clock;
            a.configure(model);
        }
        a
    }

    /// resid_open + resid_init with VICE's default resources.
    pub fn configure(&mut self, model: ChipModel) {
        let mut sid = Box::new(Sid::new());
        for i in 0..=0x18 {
            sid.write(i, self.regs[i as usize] as u32);
        }
        sid.set_chip_model(model);
        // voice mask 0x0f only while feeding: it lets `ve` (the external input)
        // reach the filter sum and the output mixer, as VICE's digi-boost
        // model does; detached (or with input(0)) it is the zero signal, so
        // nothing changes
        let feeding = self.input_active();
        sid.set_voice_mask(if feeding { 0x0f } else { 0x07 });
        sid.input(if feeding { self.input.as_ref().map(|f| f.scaled()).unwrap_or(0) } else { 0 });
        sid.enable_filter(true);
        sid.adjust_filter_bias(if model == ChipModel::Mos8580 { 0.0 } else { 0.5 });
        sid.enable_external_filter(true);
        let speed = SAMPLE_RATE as f64;
        let passband = speed * 90.0 / 200.0;
        sid.set_sampling_parameters(self.clock as f64, Sampling::Resample, speed, passband, 0.97);
        self.sid = sid;
    }

    pub fn model(&self) -> ChipModel {
        self.sid.model
    }

    /// sound_reset at a machine reset. Measured against x64sc 3.7.1: after
    /// a reset the SID clock base sits one raster line (63 cycles) ahead of
    /// the CPU clock, so the chip does not run for the first 63 cycles. This is
    /// invisible to the CPU (the idle envelope counter period divides 63) but
    /// moves every sound by 63 cycles against the 48 kHz sample grid.
    pub fn reset(&mut self, clk: u64) {
        self.last_clk = clk + self.reset_lag;
        self.sid.reset();
        // a reset restarts an active feed from the top of its playlist
        if let Some(f) = self.input.as_mut() {
            f.reset_if_active();
        }
        self.latch_input();
    }

    /// Present the feed's current sample (or silence) at the SID's EXT IN pin,
    /// and set the voice mask: 0x0f while feeding (so `ve` reaches the filter
    /// sum and the mixer), 0x07 when detached or finished (exactly the chip's
    /// behaviour without an input).
    fn latch_input(&mut self) {
        match self.input.as_ref().filter(|f| f.active()) {
            Some(f) => {
                let s = f.scaled();
                self.sid.set_voice_mask(0x0f);
                self.sid.input(s);
            }
            None => {
                self.sid.input(0);
                self.sid.set_voice_mask(0x07);
            }
        }
    }

    /// True while external input samples are being fed to the SID.
    pub fn input_active(&self) -> bool {
        self.input.as_ref().is_some_and(|f| f.active())
    }

    /// Attach a WAV file (or playlist) to the SID's EXT IN pin, replacing any
    /// current feed. `paths[0]` starts playing at once; `paths[1..]` are queued.
    /// The file is streamed from disk (never loaded whole): mono, resampled to
    /// the 48 kHz SID output rate as it is read.
    pub fn attach_input(&mut self, paths: &[String], loop_: bool, level: f64) -> Result<(), String> {
        let feed = crate::feed::AudioFeed::new(paths, loop_, level)?;
        self.input = Some(Box::new(feed));
        self.latch_input();
        Ok(())
    }

    /// Queue a WAV file to play after the current playlist. With nothing
    /// attached this attaches the file; a finished one-shot feed restarts on it.
    pub fn queue_input(&mut self, path: &str) -> Result<(), String> {
        if self.input.is_some() {
            let r = {
                let f = self.input.as_mut().unwrap();
                f.queue(path)
            };
            match r {
                Ok(()) => {
                    self.latch_input();
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            self.attach_input(&[path.to_string()], true, 1.0)
        }
    }

    /// Stop and unload the feed: the pin is zero and the chip is exactly as
    /// it would be without an external input.
    pub fn detach_input(&mut self) {
        self.input = None;
        self.sid.input(0);
        self.sid.set_voice_mask(0x07);
    }

    pub fn set_input_loop(&mut self, loop_: bool) {
        if let Some(f) = self.input.as_mut() {
            f.set_loop(loop_);
        }
    }

    /// Set the feed's level gain (0..=2, 1 = unity); applies at once, including
    /// the sample currently at the pin.
    pub fn set_input_level(&mut self, level: f64) -> Result<(), String> {
        let f = self.input.as_mut().ok_or("no audio input attached")?;
        f.set_level(level)?;
        self.latch_input();
        Ok(())
    }

    /// The feed's state; `attached: false` when detached.
    pub fn input_status(&self) -> crate::feed::InputStatus {
        match self.input.as_ref() {
            Some(f) => f.status(true),
            None => crate::feed::InputStatus {
                attached: false,
                active: false,
                finished: false,
                file: None,
                files: Vec::new(),
                index: 0,
                queued: 0,
                looping: true,
                level: 1.0,
                seconds: 0.0,
                duration: 0.0,
                rate: 0,
                channels: 0,
                bits: 0,
                title: String::new(),
                artist: String::new(),
                album: String::new(),
                tags: false,
                next: String::new(),
                vu: 0,
                fed: 0,
                error: None,
            },
        }
    }

    /// Take the feed out (it is outside snapshots and resets). It comes back
    /// with `restore_input`.
    pub fn take_input(&mut self) -> Option<Box<crate::feed::AudioFeed>> {
        let f = self.input.take();
        if f.is_some() {
            self.sid.input(0);
            self.sid.set_voice_mask(0x07);
        }
        f
    }

    /// Put back a feed taken with `take_input`, carrying on where it was.
    pub fn restore_input(&mut self, feed: Box<crate::feed::AudioFeed>) {
        self.input = Some(feed);
        self.latch_input();
    }

    /// sound_run_sound: clock the chip up to `clk`.
    pub fn run(&mut self, clk: u64) {
        if !self.enabled {
            self.last_clk = clk;
            return;
        }
        if clk <= self.last_clk {
            return;
        }
        let mut delta = clk - self.last_clk;
        self.last_clk = clk;
        while delta > 0 {
            let mut d = delta.min(0x4000_0000) as i32;
            let start = d;
            if self.input_active() {
                // One external sample per 48 kHz output sample: reSID latches
                // the input (`ve`) when it is set and holds it for the cycles
                // up to the next output sample. The current sample is latched
                // on attach and each following one right as an output sample
                // comes off, so a short run (no output sample yet) never
                // latches the next input early. advance() reads on into the
                // next queued file (or round the loop) with no gap.
                let n = self.sid.clock_samples(&mut d, &mut self.buf[..1], 1);
                if n > 0 {
                    if self.collect {
                        self.samples.push(self.buf[0]);
                    }
                    if self.live_on {
                        self.live.push(self.buf[0]);
                    }
                    let more = self.input.as_mut().is_some_and(|f| f.advance());
                    if more {
                        let s = self.input.as_ref().map(|f| f.scaled()).unwrap_or(0);
                        self.sid.input(s);
                    } else {
                        // one-shot playlist finished: the pin falls silent and
                        // the chip is back to its normal voice mask
                        self.sid.input(0);
                        self.sid.set_voice_mask(0x07);
                    }
                }
            } else {
                let n = self.sid.clock_samples(&mut d, &mut self.buf, 4096);
                if self.collect {
                    self.samples.extend_from_slice(&self.buf[..n]);
                }
                if self.live_on {
                    self.live.extend_from_slice(&self.buf[..n]);
                }
            }
            delta -= (start - d) as u64;
        }
    }

    /// The audio feed's level at `clk` as an 8-bit unsigned sample (silence
    /// $80), or None with no feed playing. The same feed the SID's EXT IN pin
    /// gets: a sampler on the user port reads it (VICE's sampler module, with
    /// the feed as its file). The feed is clocked by the sound output, so it
    /// needs sound on (as VERA64 always has but for `trace --no-sound`).
    pub fn input_level(&mut self, clk: u64) -> Option<u8> {
        if !(self.enabled && self.input_active()) {
            return None;
        }
        // clock the chip up to now first: the feed advances one sample per
        // 48 kHz output sample, so this is the level at this cycle
        self.run(clk);
        let f = self.input.as_ref().filter(|f| f.active())?;
        let smp = f.scaled() as i32;
        Some(((smp + 32768) >> 8).clamp(0, 255) as u8)
    }

    /// sid_read_chip on x64sc (no mouse/paddles attached). While an EXT IN
    /// feed is active its current level is also visible at the paddle inputs
    /// $D419/$D41A as an 8-bit unsigned sample (silence $80), so a C64
    /// program can sample the feed (e.g. a recorder reading POT X); with no
    /// feed the POT registers read $FF as before. (Not hardware: on a real C64
    /// EXT IN doesn't reach the POT lines. VERA64-only, for testing samplers.)
    pub fn read(&mut self, addr: u16, clk: u64) -> u8 {
        let a = (addr & 0x1f) as u32;
        let v = if a == 0x19 || a == 0x1a {
            // with no feed (or once a one-shot feed has ended) $FF as before
            self.input_level(clk).unwrap_or(0xff)
        } else if !self.enabled {
            if a == 0x1b || a == 0x1c { (clk % 256) as u8 } else { 0 }
        } else {
            self.run(clk);
            self.sid.read(a)
        };
        self.last_read = v;
        v
    }

    pub fn write(&mut self, addr: u16, v: u8, clk: u64) {
        let a = (addr & 0x1f) as u32;
        if let Some(l) = self.write_log.as_mut() {
            l.push((clk, a as u8, v));
        }
        self.regs[a as usize] = v;
        if !self.enabled {
            return;
        }
        self.run(clk);
        self.sid.write(a, v as u32);
    }

    /// A second SID beside this one: a fresh chip of `model` on the same
    /// clock and sample grid, so both give a sample at the same time. The
    /// EXT IN feed stays with the first.
    pub fn twin(&self, model: ChipModel) -> SidAudio {
        let mut a = self.clone();
        a.input = None;
        a.samples.clear();
        a.live.clear();
        a.regs = [0; 0x20];
        a.last_read = 0;
        a.write_log = None;
        for i in 0..=0x18 {
            a.sid.write(i, 0);
        }
        a.sid.set_chip_model(model);
        a.sid.adjust_filter_bias(if model == ChipModel::Mos8580 { 0.0 } else { 0.5 });
        a.sid.reset();
        a.latch_input();
        a
    }

    pub fn take_samples(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.samples)
    }
}

/// VICE sound_audio_mix: two channels into one without clipping.
pub fn mix(a: i16, b: i16) -> i16 {
    let (a, b) = (a as i32, b as i32);
    if a == 0 {
        b as i16
    } else if b == 0 {
        a as i16
    } else if (a > 0) != (b > 0) {
        (a + b) as i16
    } else if a > 0 {
        (a + b - a * b / 32768) as i16
    } else {
        -(-a - b - a * b / 32768) as i16
    }
}

/// Sound as it leaves the machine: one channel, or two with a second SID
/// (left = the SID at $D400, right = the second one).
#[derive(Clone, Default, Debug)]
pub struct Sound {
    pub left: Vec<i16>,
    pub right: Option<Vec<i16>>,
}

impl Sound {
    pub fn channels(&self) -> u16 {
        1 + self.right.is_some() as u16
    }
    /// The samples as a WAV file holds them: left, right, left, ... in stereo.
    pub fn interleaved(&self) -> Vec<i16> {
        match &self.right {
            None => self.left.clone(),
            Some(r) => self.left.iter().zip(r).flat_map(|(&a, &b)| [a, b]).collect(),
        }
    }
    /// Both SIDs mixed into one channel, as VICE does for mono output.
    pub fn mono(self) -> Vec<i16> {
        match self.right {
            None => self.left,
            Some(r) => self.left.iter().zip(r).map(|(&a, b)| mix(a, b)).collect(),
        }
    }
    pub fn append(&mut self, o: Sound) {
        // a second SID plugged in (or out) part-way: what came before it is silent
        if o.right.is_some() && self.right.is_none() {
            self.right = Some(vec![0; self.left.len()]);
        }
        if let Some(r) = self.right.as_mut() {
            match &o.right {
                Some(x) => r.extend_from_slice(x),
                None => r.resize(r.len() + o.left.len(), 0),
            }
        }
        self.left.extend_from_slice(&o.left);
    }
    pub fn resampled(self, from: u32, to: u32) -> Sound {
        Sound { left: resample(&self.left, from, to), right: self.right.map(|r| resample(&r, from, to)) }
    }
    /// A PCM WAV file, 8 or 16 bits, mono or stereo.
    pub fn wav(&self, rate: u32, bits: u16) -> Vec<u8> {
        wav_bytes_channels(&self.interleaved(), rate, bits, self.channels())
    }
}

/// Minimal 16-bit mono WAV writer.
pub fn wav_bytes(samples: &[i16], rate: u32) -> Vec<u8> {
    wav_bytes_bits(samples, rate, 16)
}

/// Mono PCM WAV writer: 16-bit signed or 8-bit unsigned.
pub fn wav_bytes_bits(samples: &[i16], rate: u32, bits: u16) -> Vec<u8> {
    wav_bytes_channels(samples, rate, bits, 1)
}

/// PCM WAV writer; `samples` interleaved when there are two channels.
pub fn wav_bytes_channels(samples: &[i16], rate: u32, bits: u16, channels: u16) -> Vec<u8> {
    let width = if bits == 8 { 1 } else { 2 };
    let data_len = (samples.len() * width) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    let frame = width as u32 * channels as u32;
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * frame).to_le_bytes());
    v.extend_from_slice(&(frame as u16).to_le_bytes());
    v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        if bits == 8 {
            v.push((((*s as i32) >> 8) + 128) as u8);
        } else {
            v.extend_from_slice(&s.to_le_bytes());
        }
    }
    v
}

/// Resample mono 16-bit audio from `from` Hz to `to` Hz. Downsampling averages
/// the input over each output sample's span (a box low-pass, so it doesn't
/// alias the way dropping samples would); upsampling interpolates linearly.
pub fn resample(samples: &[i16], from: u32, to: u32) -> Vec<i16> {
    if from == to || samples.is_empty() || from == 0 || to == 0 {
        return samples.to_vec();
    }
    let step = from as f64 / to as f64;
    let n = (samples.len() as f64 / step).floor() as usize;
    let mut out = Vec::with_capacity(n);
    if to < from {
        for i in 0..n {
            let lo = i as f64 * step;
            let hi = lo + step;
            let mut sum = 0.0f64;
            let mut k = lo.floor() as usize;
            while (k as f64) < hi && k < samples.len() {
                let a = (k as f64).max(lo);
                let b = ((k + 1) as f64).min(hi);
                if b > a {
                    sum += samples[k] as f64 * (b - a);
                }
                k += 1;
            }
            out.push((sum / step).round().clamp(-32768.0, 32767.0) as i16);
        }
    } else {
        for i in 0..n {
            let pos = i as f64 * step;
            let i0 = pos.floor() as usize;
            let f = pos - i0 as f64;
            let a = samples[i0] as f64;
            let b = samples.get(i0 + 1).copied().unwrap_or(samples[i0]) as f64;
            out.push((a + (b - a) * f).round().clamp(-32768.0, 32767.0) as i16);
        }
    }
    out
}
