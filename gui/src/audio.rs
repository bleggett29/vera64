//! Audio output: SID samples (48 kHz; stereo with a second SID) into the host's default output
//! device through cpal, resampled linearly to the device rate.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub struct Ring {
    /// left, right (the same with one SID)
    pub q: VecDeque<[f32; 2]>,
    pos: f64,
    pub underruns: u64,
}

pub struct AudioOut {
    _stream: cpal::Stream,
    pub ring: Arc<Mutex<Ring>>,
    pub device_rate: u32,
    pub name: String,
}

impl AudioOut {
    pub fn open() -> Result<AudioOut, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("no audio output device")?;
        let name = device.id().map(|i| i.to_string()).unwrap_or_else(|_| "audio".into());
        let cfg = device.default_output_config().map_err(|e| e.to_string())?;
        let ring = Arc::new(Mutex::new(Ring { q: VecDeque::with_capacity(48000), pos: 0.0, underruns: 0 }));
        let rate = cfg.sample_rate();
        let fmt = cfg.sample_format();
        let sc: cpal::StreamConfig = cfg.into();
        let stream = match fmt {
            cpal::SampleFormat::F32 => build::<f32>(&device, &sc, ring.clone()),
            cpal::SampleFormat::I16 => build::<i16>(&device, &sc, ring.clone()),
            cpal::SampleFormat::U16 => build::<u16>(&device, &sc, ring.clone()),
            cpal::SampleFormat::I32 => build::<i32>(&device, &sc, ring.clone()),
            f => return Err(format!("unsupported sample format {:?}", f)),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(AudioOut { _stream: stream, ring, device_rate: rate as u32, name })
    }

    /// Queue 48 kHz samples; drop the oldest if far ahead of playback.
    pub fn push(&self, s: &vera64_core::audio::Sound) {
        let mut r = self.ring.lock().unwrap();
        let right = s.right.as_ref().unwrap_or(&s.left);
        r.q.extend(s.left.iter().zip(right).map(|(&a, &b)| [a as f32 / 32768.0, b as f32 / 32768.0]));
        let max = 48000 / 4;
        if r.q.len() > max {
            let n = r.q.len() - max / 2;
            r.q.drain(..n);
        }
    }

    /// Milliseconds of sound queued.
    pub fn queued_ms(&self) -> f64 {
        self.ring.lock().unwrap().q.len() as f64 / 48.0
    }
}

fn build<T>(device: &cpal::Device, sc: &cpal::StreamConfig, ring: Arc<Mutex<Ring>>) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = sc.channels as usize;
    let step = 48000.0 / sc.sample_rate as f64;
    device
        .build_output_stream(
            *sc,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let mut r = ring.lock().unwrap();
                for frame in data.chunks_mut(channels) {
                    let v = if r.q.len() >= 2 {
                        let a = r.q[0];
                        let b = r.q[1];
                        let f = r.pos as f32;
                        let v = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                        r.pos += step;
                        while r.pos >= 1.0 && !r.q.is_empty() {
                            r.pos -= 1.0;
                            r.q.pop_front();
                        }
                        v
                    } else {
                        r.underruns += 1;
                        [0.0, 0.0]
                    };
                    if channels == 1 {
                        frame[0] = T::from_sample((v[0] + v[1]) * 0.5);
                    } else {
                        for (i, s) in frame.iter_mut().enumerate() {
                            *s = T::from_sample(v[i & 1]);
                        }
                    }
                }
            },
            |e| eprintln!("audio: {}", e),
            None,
        )
        .map_err(|e| e.to_string())
}
