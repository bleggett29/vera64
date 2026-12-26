//! `vera64 pack`: the REU audio and video converters and the RADLANDS image
//! converters.
//!
//! The packers that used to be Python tools:
//!
//! * `vera64 pack audio IN.wav OUT.bin [--rate HZ]` — the REUAUDIO format-3
//!   pack (packed 4-bit, default 16 kHz): a 32-byte "REUR" header followed by
//!   two 4-bit samples per byte, high nibble first, centred on silence = 8.
//! * `vera64 pack video --raw IN.raw --fps 24 --out OUT.reu [--audio IN.wav]`
//!   — the BDV2 video image: 320x200 1-bit dithered frames, delta-coded token
//!   and data streams, and the same 4-bit audio at 8 kHz.
//! * `vera64 pack art OUTDIR IMG.png ... [--cap N]` — the RADLANDS in-game
//!   cell art (128x80, 16x10 cells, one colour per cell, tiles shared through
//!   a capped pool); `--only-preview SRC.png OUT.png` converts one picture.
//! * `vera64 pack plate SRC.png OUT.bin [--preview OUT.png] [--bg N]` — a
//!   RADLANDS 160x200 multicolour plate.
//! * `vera64 pack screen SRC.png OUT.prg [--preview OUT.png] [--bg N]` — the
//!   same plate as the boot loading screen ($A000, 10,002 bytes).
//!
//! The audio and video packers use the same audio front end: DC removal, a
//! 161-tap Blackman sinc low-pass at 0.42 * rate, a linear resample, peak
//! normalised to +/-7.2 around 7.5, 10 ms fades, and $88 page padding.
//! `pack video` also accepts 8-bit PCM WAVs, any sample rate, mono or stereo.
//! The image converters live in `img.rs`.
//!
//! A crate of its own (`vera64-pack`): nothing of the emulator is used, so it
//! builds and runs without `vera64-core`. The `vera64` CLI calls
//! `vera64_pack::main` for `vera64 pack ...`.
//!
//! Copyright (C) 2026 VERA Labs by Brian Scott.
//! Licensed under the GNU General Public License v3 or later.

pub mod img;

use std::fs;

const W: usize = 320;
const H: usize = 200;
const FRAME_BYTES: usize = H * 40; // 8000 bytes, C64 hires bitmap order

/// Bayer 8x8 ordered-dither threshold matrix (values 0..63).
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

const MAGIC: &[u8; 4] = b"BDV2";
const VER: u8 = 2;
const MAXLEN: usize = 32; // max bytes per token (player: [lo][hi][len])
const SLICE: usize = 24; // token slice bytes (8 tokens)
const MERGES: [usize; 12] = [1, 2, 3, 4, 5, 6, 8, 10, 12, 16, 24, 32];
const ZERO_LEN: usize = 16000;
const AUDIO_FMT: u8 = 3; // 4-bit packed, two samples per byte, high first
const AUDIO_RATE: u32 = 8000;
// Audio latch Bresenham: sample period = clock / 8000 cycles = latch + 1 + frac/256
const PAL_LATCH: u8 = 122; // 985248 / 8000 = 123.156
const PAL_FRAC: u8 = 40;
const NTSC_LATCH: u8 = 126; // 1022727 / 8000 = 127.841
const NTSC_FRAC: u8 = 215;

const CENTER: f64 = 7.5;
const SCALE: f64 = 7.2;
const FADE_MS: f64 = 10.0;

// ---------------------------------------------------------------------------
// WAV input (any rate; mono or stereo; 8/16/24/32-bit PCM, 32/64-bit float)

pub struct Wav {
    pub samples: Vec<f64>,
    pub rate: u32,
}

/// Read a WAV file as mono samples in -1..1 at its own sample rate; channels
/// are averaged. PCM 8/16/24/32-bit and IEEE float 32/64-bit, plain or
/// WAVE_FORMAT_EXTENSIBLE (other chunks are skipped).
pub fn read_wav(path: &str) -> Result<Wav, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("{}: not a RIFF/WAVE file", path));
    }
    let mut fmt: Option<(u16, usize, u32, usize)> = None;
    let mut data: Option<&[u8]> = None;
    let mut p = 12usize;
    while p + 8 <= bytes.len() {
        let len = u32::from_le_bytes([bytes[p + 4], bytes[p + 5], bytes[p + 6], bytes[p + 7]]) as usize;
        let end = (p + 8 + len).min(bytes.len());
        let body = &bytes[p + 8..end];
        match &bytes[p..p + 4] {
            b"fmt " if body.len() >= 16 => {
                let mut tag = u16::from_le_bytes([body[0], body[1]]);
                let ch = u16::from_le_bytes([body[2], body[3]]) as usize;
                let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
                let bits = u16::from_le_bytes([body[14], body[15]]) as usize;
                if tag == 0xfffe && body.len() >= 26 {
                    // WAVE_FORMAT_EXTENSIBLE: the real tag is the first word of the subformat GUID
                    tag = u16::from_le_bytes([body[24], body[25]]);
                }
                fmt = Some((tag, ch, rate, bits));
            }
            b"data" => data = Some(body),
            _ => {}
        }
        p += 8 + len + (len & 1);
    }
    let (tag, ch, rate, bits) = fmt.ok_or_else(|| format!("{}: WAV has no fmt chunk", path))?;
    let data = data.ok_or_else(|| format!("{}: WAV has no data chunk", path))?;
    let width = bits / 8;
    if ch == 0 || ch > 8 || width == 0 || bits % 8 != 0 || !matches!((tag, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64)) {
        return Err(format!("{}: unsupported WAV format (tag {}, {} channels, {} bits)", path, tag, ch, bits));
    }
    if rate == 0 {
        return Err(format!("{}: WAV sample rate is 0", path));
    }
    let frame = width * ch;
    let frames = data.len() / frame;
    let mut samples = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut sum = 0.0f64;
        for c in 0..ch {
            let s = &data[f * frame + c * width..f * frame + c * width + width];
            let v = match (tag, width) {
                (1, 1) => (s[0] as f64 - 128.0) / 128.0,
                (1, 2) => i16::from_le_bytes([s[0], s[1]]) as f64 / 32768.0,
                (1, 3) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f64 / 8388608.0,
                (1, 4) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64 / 2147483648.0,
                (3, 4) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64,
                (3, 8) => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]),
                _ => unreachable!(),
            };
            sum += v;
        }
        samples.push(sum / ch as f64);
    }
    Ok(Wav { samples, rate })
}

// ---------------------------------------------------------------------------
// Audio front end (shared by both packers)

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        let p = std::f64::consts::PI * x;
        p.sin() / p
    }
}

fn blackman(n: usize, i: usize) -> f64 {
    let t = if n > 1 { i as f64 / (n as f64 - 1.0) } else { 0.0 };
    0.42 - 0.5 * (2.0 * std::f64::consts::PI * t).cos()
        + 0.08 * (4.0 * std::f64::consts::PI * t).cos()
}

/// Blackman-windowed sinc low-pass, 161 taps, zero-padded (np.convolve "same").
fn lowpass(x: &[f64], sr: f64, cutoff: f64, taps: usize) -> Vec<f64> {
    let mut h = vec![0.0f64; taps];
    let half = (taps - 1) as f64 / 2.0;
    let mut sum = 0.0;
    for (i, v) in h.iter_mut().enumerate() {
        let n = i as f64 - half;
        *v = 2.0 * cutoff / sr * sinc(2.0 * cutoff / sr * n) * blackman(taps, i);
        sum += *v;
    }
    for v in h.iter_mut() {
        *v /= sum;
    }
    // out[i] = sum_j h[j] * x[i + half - j], with x zero outside its range
    let half = (taps / 2) as isize;
    let n = x.len();
    let mut y = vec![0.0f64; n];
    for (j, &hj) in h.iter().enumerate() {
        let d = half - j as isize; // x index = i + d
        let (i0, i1) = if d >= 0 {
            (0usize, n.saturating_sub(d as usize))
        } else {
            ((-d) as usize, n)
        };
        if i0 >= i1 {
            continue;
        }
        for i in i0..i1 {
            y[i] += hj * x[(i as isize + d) as usize];
        }
    }
    y
}

/// Resample in -1..1 to `rate` Hz and quantise to 4-bit levels 0..15, centred
/// on silence = 8. Returns an even number of nibbles (an odd length is padded
/// with 8).
pub fn to_nibbles(x: &[f64], sr: u32, rate: u32) -> Vec<u8> {
    let mean = x.iter().sum::<f64>() / x.len() as f64;
    let xc: Vec<f64> = x.iter().map(|v| v - mean).collect();
    let y0 = lowpass(&xc, sr as f64, 0.42 * rate as f64, 161);

    let n_out = (xc.len() as f64 * rate as f64 / sr as f64).floor() as usize;
    let step = sr as f64 / rate as f64;
    let mut y = Vec::with_capacity(n_out);
    for i in 0..n_out {
        let pos = i as f64 * step;
        let i0 = pos.floor() as usize;
        let frac = pos - i0 as f64;
        let a = y0[i0.min(y0.len().saturating_sub(1))];
        let b = if i0 + 1 < y0.len() { y0[i0 + 1] } else { a };
        y.push(a + (b - a) * frac);
    }

    let peak = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak > 0.0 {
        let g = SCALE / peak;
        for v in y.iter_mut() {
            *v *= g;
        }
    }

    // 10 ms fade in and out (np.linspace over f samples; the out fade is
    // applied last, as in numpy)
    let f = ((rate as f64 * FADE_MS / 1000.0).round_ties_even() as usize).max(1);
    let n = y.len();
    let mut fade = vec![1.0f64; n];
    if f > 1 && n >= 2 * f {
        for i in 0..f {
            fade[i] = i as f64 / (f as f64 - 1.0);
        }
        for i in 0..f {
            fade[n - f + i] = 1.0 - i as f64 / (f as f64 - 1.0);
        }
    } else if f > 1 && n >= f {
        // overlapping fades: the out fade wins where they overlap
        for i in 0..f {
            fade[i] = i as f64 / (f as f64 - 1.0);
        }
        for i in 0..f {
            fade[n - f + i] = 1.0 - i as f64 / (f as f64 - 1.0);
        }
    }
    for (v, w) in y.iter_mut().zip(fade.iter()) {
        *v *= *w;
    }

    // np.clip(np.rint(y + CENTER), 0, 15)
    let mut v: Vec<u8> = y
        .iter()
        .map(|y| (y + CENTER).round_ties_even().clamp(0.0, 15.0) as u8)
        .collect();
    if v.len() & 1 == 1 {
        v.push(8);
    }
    v
}

fn pack_nibbles(v: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() / 2);
    for c in v.chunks_exact(2) {
        out.push((c[0] << 4) | c[1]);
    }
    out
}

// ---------------------------------------------------------------------------
// `vera64 pack audio`: REUAUDIO format-3 image

/// Pack a WAV into a REUAUDIO fmt-3 image, printing the report.
pub fn pack_audio(src: &str, dst: &str, rate: u32) -> Result<(), String> {
    pack_audio_log(src, dst, rate, &mut |l| println!("{}", l))
}

/// The same, with each report line handed to `log` (the MCP and GUI collect them).
pub fn pack_audio_log(src: &str, dst: &str, rate: u32, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let w = read_wav(src)?;
    let v = to_nibbles(&w.samples, w.rate, rate);
    let vmin = *v.iter().min().unwrap_or(&0);
    let vmax = *v.iter().max().unwrap_or(&0);
    let mut data = pack_nibbles(&v);
    let pages = (data.len() + 255) / 256;
    data.resize(pages * 256, 0x88);
    let blen = data.len() as u32;
    let n = blen * 2; // sample count: two 4-bit samples per byte

    let mut img = Vec::with_capacity(32 + data.len());
    img.extend_from_slice(b"REUR");
    img.push(3); // format: packed 4-bit
    img.push(1); // version
    img.extend_from_slice(&(rate as u16).to_le_bytes());
    img.extend_from_slice(&blen.to_le_bytes());
    img.extend_from_slice(&n.to_le_bytes());
    img.resize(32, 0); // 16 reserved bytes
    img.extend_from_slice(&data);
    while img.len() % 4096 != 0 {
        img.push(0);
    }
    fs::write(dst, &img).map_err(|e| format!("{}: {}", dst, e))?;

    log(format!(
        "in   {}: {} samples @ {} Hz = {:.3} s",
        src,
        w.samples.len(),
        w.rate,
        w.samples.len() as f64 / w.rate as f64
    ));
    log(format!(
        "out  {}: {:.2} Hz, 4-bit packed, {} bytes in {} pages",
        dst, rate, blen, pages
    ));
    log(format!(
        "     {} samples = {:.3} s, volume range {}..{}, fade {} ms",
        n,
        n as f64 / rate as f64,
        vmin,
        vmax,
        FADE_MS
    ));
    log(format!(
        "     file {} bytes (32 header + {} data + {} zero pad)",
        img.len(),
        blen,
        img.len() - 32 - blen as usize
    ));
    Ok(())
}

// ---------------------------------------------------------------------------
// `vera64 pack video`: BDV2 image

fn th(x: usize, y: usize) -> f64 {
    (BAYER[y & 7][x & 7] as f64 + 0.5) / 64.0 * 255.0
}

/// 1-bit dither of a 320x200 gray frame, returned as bool bits in row-major
/// order (true = white / 1).
fn dither_bits(gray: &[u8]) -> Vec<bool> {
    let mut bits = vec![false; W * H];
    for y in 0..H {
        for x in 0..W {
            bits[y * W + x] = gray[y * W + x] as f64 > th(x, y);
        }
    }
    bits
}

fn hyst_bits(gray: &[u8], ref_bits: &[bool], hyst: f64) -> Vec<bool> {
    let mut bits = vec![false; W * H];
    for y in 0..H {
        for x in 0..W {
            let g = gray[y * W + x] as f64;
            let t = th(x, y);
            bits[y * W + x] = if g > t + hyst {
                true
            } else if g < t - hyst {
                false
            } else {
                ref_bits[y * W + x]
            };
        }
    }
    bits
}

/// bool (H,W) -> 8000 bytes in C64 hires bitmap address order
/// (row_block*320 + column*8 + scanline).
fn pack_bits(bits: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; FRAME_BYTES];
    for block in 0..(H / 8) {
        for col in 0..40 {
            for r in 0..8 {
                let y = block * 8 + r;
                let mut byte = 0u8;
                for b in 0..8 {
                    if bits[y * W + col * 8 + b] {
                        byte |= 1 << (7 - b);
                    }
                }
                out[block * 320 + col * 8 + r] = byte;
            }
        }
    }
    out
}

/// changed-byte runs between ref and cur: gaps <= merge joined, split into
/// pieces of at most maxlen bytes. Returns (start, length) pairs.
fn runs_of(reference: &[u8], cur: &[u8], merge: usize, maxlen: usize) -> Vec<(usize, usize)> {
    let mut idx: Vec<usize> = Vec::new();
    for i in 0..reference.len() {
        if reference[i] != cur[i] {
            idx.push(i);
        }
    }
    if idx.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = idx[0];
    for k in 1..idx.len() {
        if idx[k] - idx[k - 1] > merge + 1 {
            let mut s = start;
            let e = idx[k - 1] + 1;
            while e - s > maxlen {
                out.push((s, maxlen));
                s += maxlen;
            }
            out.push((s, e - s));
            start = idx[k];
        }
    }
    let mut s = start;
    let e = idx[idx.len() - 1] + 1;
    while e - s > maxlen {
        out.push((s, maxlen));
        s += maxlen;
    }
    out.push((s, e - s));
    out
}

fn n_slices(ntok: usize) -> usize {
    (3 * (ntok + 1) + SLICE - 1) / SLICE
}

/// tokens (3 bytes each: lo, hi, len) and the data bytes for the runs.
/// Token addresses are absolute C64 addresses (base = bitmap start).
fn tokens_and_data(runs: &[(usize, usize)], cur: &[u8], base: usize) -> (Vec<u8>, Vec<u8>) {
    let mut tok = Vec::with_capacity(runs.len() * 3);
    let mut data = Vec::new();
    for &(s, len) in runs {
        let a = s + base;
        tok.push((a & 0xff) as u8);
        tok.push(((a >> 8) & 0xff) as u8);
        tok.push(len as u8);
        data.extend_from_slice(&cur[s..s + len]);
    }
    (tok, data)
}

/// Place a stream of n bytes at pos, aligned, without crossing a 512 KB REU
/// wrap (the REC's 19-bit address counter wraps there).
fn place(pos: usize, n: usize, align: usize) -> usize {
    const WRAP: usize = 0x80000;
    let mut pos = pos;
    if align > 1 {
        pos = (pos + align - 1) & !(align - 1);
    }
    if (pos & (WRAP - 1)) + n > WRAP {
        pos = (pos | (WRAP - 1)) + 1;
        if align > 1 {
            pos = (pos + align - 1) & !(align - 1);
        }
    }
    pos
}

/// Reference decoder on the finished image, exactly what the player does:
/// per frame walk the 24-byte token slices; token = [lo][hi][len], len 0 ends.
fn decode_image(img: &[u8], nf: usize, table_addr: usize) -> Result<Vec<Vec<u8>>, String> {
    let mut buf = vec![vec![0u8; FRAME_BYTES], vec![0u8; FRAME_BYTES]];
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(nf);
    for k in 0..nf {
        let e = table_addr + 12 * k;
        let tb = img[e] as usize;
        let ta = img[e + 1] as usize | (img[e + 2] as usize) << 8;
        let tlen = img[e + 3] as usize | (img[e + 4] as usize) << 8;
        let db = img[e + 5] as usize;
        let da = img[e + 6] as usize | (img[e + 7] as usize) << 8;
        let dl = img[e + 8] as usize | (img[e + 9] as usize) << 8;
        let slices = img[e + 10] as usize | (img[e + 11] as usize) << 8;
        if tlen != slices * SLICE {
            return Err(format!("frame {}: token bytes {} != {} slices", k, tlen, slices));
        }
        let mut t = tb << 16 | ta;
        let mut d = db << 16 | da;
        let mut used = 0usize;
        let mut end = false;
        let base = if k & 1 == 1 { 0x6000 } else { 0x2000 };
        for _ in 0..slices {
            for _ in 0..8 {
                let lo = img[t] as usize;
                let hi = img[t + 1] as usize;
                let ln = img[t + 2] as usize;
                t += 3;
                if ln == 0 {
                    end = true;
                    break;
                }
                let addr = lo | hi << 8;
                if addr < base || addr - base + ln > FRAME_BYTES {
                    return Err(format!("frame {}: addr {:04X} len {}", k, addr, ln));
                }
                let o = addr - base;
                buf[k & 1][o..o + ln].copy_from_slice(&img[d..d + ln]);
                d += ln;
                used += ln;
            }
            if end {
                break;
            }
        }
        if !end {
            return Err(format!("frame {}: no end token", k));
        }
        if used != dl {
            return Err(format!("frame {}: data {} != {}", k, used, dl));
        }
        out.push(buf[k & 1].clone());
    }
    Ok(out)
}

fn mean64(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

pub struct VideoOpts {
    pub raw: String,
    pub out: String,
    pub fps: usize,
    pub audio: Option<String>,
    pub size: usize,
    pub cap: usize,
    pub hyst: usize,
    pub rawframes: Option<String>,
    pub audiodata: Option<String>,
    pub verify: bool,
}

impl VideoOpts {
    /// The CLI's defaults: 24 fps, a 16 MiB image, cap 200, hysteresis 16, verify on.
    pub fn new(raw: &str, out: &str) -> VideoOpts {
        VideoOpts { raw: raw.into(), out: out.into(), fps: 24, audio: None, size: 16_777_216, cap: 200, hyst: 16, rawframes: None, audiodata: None, verify: true }
    }
}

/// Pack frames (and audio) into a BDV2 image, printing the report.
pub fn pack_video(o: &VideoOpts) -> Result<(), String> {
    pack_video_log(o, &mut |l| println!("{}", l))
}

/// The same, with each report line handed to `log`.
pub fn pack_video_log(o: &VideoOpts, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let raw = fs::read(&o.raw).map_err(|e| format!("{}: {}", o.raw, e))?;
    let nf = raw.len() / (W * H);
    if nf == 0 {
        return Err("no frames".into());
    }
    let fps = o.fps;
    let cap = o.cap;
    let hyst = o.hyst as f64;
    log(format!("{} frames of {}x{} @ {} fps = {:.2} s", nf, W, H, fps, nf as f64 / fps as f64));

    // ---- frames: hysteresis dither + per-frame merge choice
    let zero = vec![0u8; FRAME_BYTES];
    let zbits = vec![false; W * H];
    let mut frames: Vec<Vec<u8>> = Vec::with_capacity(nf);
    let mut bits2 = zbits.clone(); // bitmap bits of frame k-2 (hysteresis reference)
    let mut bits1 = zbits.clone();
    let mut bytes2 = zero.clone(); // bytes of frame k-2 (delta reference)
    let mut bytes1 = zero.clone();
    let mut tok_streams: Vec<Vec<u8>> = Vec::with_capacity(nf);
    let mut dat_streams: Vec<Vec<u8>> = Vec::with_capacity(nf);
    let mut slices_l: Vec<usize> = Vec::with_capacity(nf);
    let mut runs_l: Vec<usize> = Vec::with_capacity(nf);
    let mut merges_used: Vec<usize> = Vec::with_capacity(nf);

    for k in 0..nf {
        let g = &raw[k * W * H..(k + 1) * W * H];
        let b = if k < 2 { dither_bits(g) } else { hyst_bits(g, &bits2, hyst) };
        let cur = pack_bits(&b);
        let refb: &[u8] = if k >= 2 { &bytes2 } else { &zero };
        let base = if k & 1 == 1 { 0x6000 } else { 0x2000 };

        let mut chosen: Option<(usize, Vec<(usize, usize)>, usize)> = None;
        for &m in MERGES.iter() {
            let runs = runs_of(refb, &cur, m, MAXLEN);
            let sl = n_slices(runs.len());
            if runs.len() + 2 * sl <= cap {
                chosen = Some((m, runs, sl));
                break;
            }
        }
        let (m, runs, sl) = match chosen {
            Some(c) => c,
            None => {
                let m = *MERGES.last().unwrap();
                let runs = runs_of(refb, &cur, m, MAXLEN);
                let sl = n_slices(runs.len());
                (m, runs, sl)
            }
        };
        let ntok = runs.len();
        let (tok, data) = tokens_and_data(&runs, &cur, base);
        merges_used.push(m);
        runs_l.push(ntok);
        slices_l.push(sl);

        // token stream, padded to a whole number of 24-byte slices, with an end token (0,0,0)
        let mut ts = tok;
        ts.extend_from_slice(&[0, 0, 0]);
        let want = sl * SLICE;
        if ts.len() > want {
            return Err(format!("frame {}: token stream {} > {} bytes", k, ts.len(), want));
        }
        ts.resize(want, 0);
        tok_streams.push(ts);
        dat_streams.push(data);
        frames.push(cur);

        bits2 = bits1;
        bits1 = b;
        bytes2 = bytes1;
        bytes1 = frames.last().unwrap().clone();
    }

    let hist: Vec<String> = MERGES
        .iter()
        .filter(|m| merges_used.contains(m))
        .map(|m| format!("{}:{}", m, merges_used.iter().filter(|x| *x == m).count()))
        .collect();
    log(format!("merge histogram: {}", hist.join(" ")));

    let tk: Vec<f64> = tok_streams.iter().map(|t| t.len() as f64).collect();
    let dl: Vec<f64> = dat_streams.iter().map(|d| d.len() as f64).collect();
    let rn: Vec<f64> = runs_l.iter().map(|v| *v as f64).collect();
    let slf: Vec<f64> = slices_l.iter().map(|v| *v as f64).collect();

    // ---- layout: header, table, zero block, token+data streams, audio
    let table_addr = 0x20usize;
    let table_len = 12 * nf;
    let mut pos = table_addr + table_len;
    let zero_addr = (pos + 0xFF) & !0xFF;
    pos = zero_addr + ZERO_LEN;
    pos = (pos + 0xFF) & !0xFF;

    let mut tok_adr: Vec<usize> = Vec::with_capacity(nf);
    let mut dat_adr: Vec<usize> = Vec::with_capacity(nf);
    for k in 0..nf {
        pos = place(pos, tok_streams[k].len(), SLICE);
        tok_adr.push(pos);
        pos += tok_streams[k].len();
    }
    for k in 0..nf {
        pos = place(pos, dat_streams[k].len(), 1);
        dat_adr.push(pos);
        pos += dat_streams[k].len();
    }
    let audio_addr = (pos + 0xFF) & !0xFF;
    pos = audio_addr;

    // ---- audio
    let mut audio: Vec<u8> = Vec::new();
    let mut audio_pages = 0usize;
    let mut nsamp = 0usize;
    if let Some(ap) = &o.audio {
        let w = read_wav(ap)?;
        let mut v = to_nibbles(&w.samples, w.rate, AUDIO_RATE);
        let n_target = ((nf as f64 / fps as f64) * AUDIO_RATE as f64).round_ties_even() as usize;
        if v.len() < n_target {
            v.resize(n_target, 8);
        } else {
            v.truncate(n_target);
        }
        if v.len() & 1 == 1 {
            v.push(8);
        }
        nsamp = v.len();
        audio = pack_nibbles(&v);
        audio_pages = (audio.len() + 255) / 256;
        audio.resize(audio_pages * 256, 0x88);
        pos += audio.len();
    }
    let total = pos;

    log(format!(
        "table {} B @ ${:04X}  zero block {} B @ REU ${:06X}  audio {} B ({} pages) @ ${:06X}",
        table_len, table_addr, ZERO_LEN, zero_addr, audio.len(), audio_pages, audio_addr
    ));
    log(format!(
        "tokens {:.0} B avg {:.0}  slices/frame avg {:.1} max {:.0}  runs/frame avg {:.1} max {:.0}",
        tk.iter().sum::<f64>(),
        mean64(&tk),
        mean64(&slf),
        slf.iter().fold(0.0f64, |a, b| a.max(*b)),
        mean64(&rn),
        rn.iter().fold(0.0f64, |a, b| a.max(*b))
    ));
    log(format!(
        "data   {:.0} B avg {:.0} max {:.0}",
        dl.iter().sum::<f64>(),
        mean64(&dl),
        dl.iter().fold(0.0f64, |a, b| a.max(*b))
    ));
    let cost: Vec<f64> = rn.iter().zip(slf.iter()).map(|(r, s)| r + 2.0 * s).collect();
    let mut top = cost.clone();
    top.sort_by(|a, b| b.partial_cmp(a).unwrap());
    top.truncate(10);
    log(format!(
        "cost (tokens+2*slices): avg {:.1} max {:.0}  cap {}  top10: {}",
        mean64(&cost),
        cost.iter().fold(0.0f64, |a, b| a.max(*b)),
        cap,
        top.iter().map(|v| format!("{:.0}", v)).collect::<Vec<_>>().join(" ")
    ));
    log(format!(
        "image total {} B = {:.1}% of 16 MB",
        total,
        total as f64 / 16_777_216.0 * 100.0
    ));
    if total > o.size {
        return Err(format!("image {} B does not fit {} B", total, o.size));
    }
    if (zero_addr & 0x7FFFF) + ZERO_LEN > 0x80000 {
        return Err("zero block crosses a 512 KB REU wrap".into());
    }
    if table_addr + table_len > zero_addr {
        return Err("frame table overlaps the zero block".into());
    }

    // ---- build the image
    let mut img = vec![0u8; o.size];
    img[0..4].copy_from_slice(MAGIC);
    img[4] = VER;
    img[5] = fps as u8;
    img[6] = AUDIO_FMT;
    img[7] = (AUDIO_RATE / 1000) as u8;
    img[8..12].copy_from_slice(&(nf as u32).to_le_bytes());
    img[12] = 0; // frame table bank
    img[13..15].copy_from_slice(&(table_addr as u16).to_le_bytes());
    img[15] = 12; // frame table entry size
    img[16] = ((zero_addr >> 16) & 0xFF) as u8;
    img[17..19].copy_from_slice(&((zero_addr & 0xFFFF) as u16).to_le_bytes());
    img[19..21].copy_from_slice(&(ZERO_LEN as u16).to_le_bytes());
    img[21] = PAL_LATCH;
    img[22] = PAL_FRAC;
    img[23] = NTSC_LATCH;
    img[24] = NTSC_FRAC;
    img[25] = ((audio_addr >> 16) & 0xFF) as u8;
    img[26..28].copy_from_slice(&((audio_addr & 0xFFFF) as u16).to_le_bytes());
    img[28..30].copy_from_slice(&(audio_pages as u16).to_le_bytes());
    for k in 0..nf {
        let e = table_addr + 12 * k;
        let ta = tok_adr[k];
        let da = dat_adr[k];
        img[e] = ((ta >> 16) & 0xFF) as u8;
        img[e + 1..e + 3].copy_from_slice(&((ta & 0xFFFF) as u16).to_le_bytes());
        img[e + 3..e + 5].copy_from_slice(&(tok_streams[k].len() as u16).to_le_bytes());
        img[e + 5] = ((da >> 16) & 0xFF) as u8;
        img[e + 6..e + 8].copy_from_slice(&((da & 0xFFFF) as u16).to_le_bytes());
        img[e + 8..e + 10].copy_from_slice(&(dat_streams[k].len() as u16).to_le_bytes());
        img[e + 10..e + 12].copy_from_slice(&(slices_l[k] as u16).to_le_bytes());
    }
    for k in 0..nf {
        let ta = tok_adr[k];
        img[ta..ta + tok_streams[k].len()].copy_from_slice(&tok_streams[k]);
        let da = dat_adr[k];
        img[da..da + dat_streams[k].len()].copy_from_slice(&dat_streams[k]);
    }
    if !audio.is_empty() {
        img[audio_addr..audio_addr + audio.len()].copy_from_slice(&audio);
    }

    fs::write(&o.out, &img).map_err(|e| format!("{}: {}", o.out, e))?;
    log(format!("wrote {} {} bytes", o.out, img.len()));

    if let Some(f) = &o.rawframes {
        let mut all = Vec::with_capacity(nf * FRAME_BYTES);
        for fr in &frames {
            all.extend_from_slice(fr);
        }
        fs::write(f, &all).map_err(|e| format!("{}: {}", f, e))?;
    }
    if let Some(f) = &o.audiodata {
        if !audio.is_empty() {
            fs::write(f, &audio).map_err(|e| format!("{}: {}", f, e))?;
        }
    }

    if o.verify {
        let out = decode_image(&img, nf, table_addr)?;
        for k in 0..nf {
            if out[k] != frames[k] {
                let n = out[k].iter().zip(frames[k].iter()).filter(|(a, b)| a != b).count();
                let first = out[k].iter().zip(frames[k].iter()).position(|(a, b)| a != b).unwrap_or(0);
                return Err(format!("verify failed at frame {}: {} bytes differ, first at {}", k, n, first));
            }
        }
        log(format!("verify: {} frames decode identically", nf));
        if !audio.is_empty() {
            if img[audio_addr..audio_addr + audio.len()] != audio[..] {
                return Err("verify: audio differs from the image".into());
            }
            log(format!("verify: audio {} samples in {} pages", nsamp, audio_pages));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// CLI

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn numeric<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> Result<T, String> {
    match arg(args, name) {
        Some(v) => v.parse().map_err(|_| format!("{}: not a number: {}", name, v)),
        None => Ok(default),
    }
}

fn cmd_audio(args: &[String]) -> Result<(), String> {
    let mut pos: Vec<&str> = Vec::new();
    let mut rate: u32 = 16000;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--rate" => {
                let v = args.get(i + 1).ok_or("--rate needs a value")?;
                rate = v.parse().map_err(|_| format!("--rate: not a number: {}", v))?;
                i += 2;
            }
            a if a.starts_with("--") => return Err(format!("unknown option {}", a)),
            a => {
                pos.push(a);
                i += 1;
            }
        }
    }
    if pos.len() != 2 {
        return Err("usage: vera64 pack audio IN.wav OUT.bin [--rate HZ]".into());
    }
    pack_audio(pos[0], pos[1], rate)
}

fn cmd_video(args: &[String]) -> Result<(), String> {
    let raw = arg(args, "--raw").ok_or("--raw FILE is required")?.to_string();
    let out = arg(args, "--out").ok_or("--out FILE is required")?.to_string();
    let o = VideoOpts {
        raw,
        out,
        fps: numeric(args, "--fps", 24)?,
        audio: arg(args, "--audio").map(|s| s.to_string()),
        size: numeric(args, "--size", 16_777_216)?,
        cap: numeric(args, "--cap", 200)?,
        hyst: numeric(args, "--hyst", 16)?,
        rawframes: arg(args, "--rawframes").map(|s| s.to_string()),
        audiodata: arg(args, "--audiodata").map(|s| s.to_string()),
        verify: !args.iter().any(|a| a == "--no-verify"),
    };
    pack_video(&o)
}

pub fn main(args: &[String]) -> i32 {
    if args.is_empty() {
        eprintln!(
            "usage:\n\
  vera64 pack audio IN.wav OUT.bin [--rate HZ]\n\
  vera64 pack video --raw IN.raw --fps N --out OUT.reu [--audio WAV] [--size BYTES]\n\
                    [--cap N] [--hyst N] [--rawframes FILE] [--audiodata FILE] [--no-verify]\n\
  vera64 pack art OUTDIR IMG.png ... [--cap N]   (RADLANDS in-game art, 128x80 cell art)\n\
  vera64 pack art --only-preview SRC.png OUT.png\n\
  vera64 pack plate SRC.png OUT.bin [--preview OUT.png] [--bg N]   (16-colour multicolour plate)\n\
  vera64 pack screen SRC.png OUT.prg [--preview OUT.png] [--bg N]  (loading screen, $A000)"
        );
        return 2;
    }
    let r = match args[0].as_str() {
        "audio" => cmd_audio(&args[1..]),
        "video" => cmd_video(&args[1..]),
        "art" => img::cmd_art(&args[1..]),
        "plate" => img::cmd_plate(&args[1..]),
        "screen" => img::cmd_screen(&args[1..]),
        other => Err(format!("unknown pack command: {} (audio, video, art, plate or screen)", other)),
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("vera64 pack: {}", e);
            1
        }
    }
}
