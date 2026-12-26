//! `vera64 pack` image converters: the RADLANDS art and fullscreen plates.
//!
//! Three converters ported from the RADLANDS Python tools, same algorithms,
//! same palettes, same defaults:
//!
//! * `vera64 pack art OUTDIR IMG.png ...`  (tools/mkart.py) — the in-game
//!   character and location art: 16x10 cells of 8x8 hires pixels, each cell
//!   one colour from the palette minus yellow and light red, lit pixels
//!   chosen to minimise the squared error; the 160 cells share a tile pool
//!   capped at 80 tiles.  Writes OUTDIR/arts.bin, art_off.bin, art/N.rec
//!   (with the two dummy load-address bytes), art.h and a _preview.png per
//!   art.  `--only-preview SRC.png OUT.png` just converts one picture.
//! * `vera64 pack plate SRC.png OUT.bin [--preview OUT.png] [--bg N]`
//!   (tools/mc16.py) — a 160x200 multicolour plate: every 8x8 cell uses
//!   three of the 16 VIC-II colours plus the global background, with the
//!   2x2 line/dot-swap ordered dither; output is
//!   [bg] + bitmap 8000 + screen 1000 + colour RAM 1000.
//! * `vera64 pack screen SRC.png OUT.prg [--preview OUT.png] [--bg N]`
//!   (tools/mkloadmc.py) — the same plate as the boot loading screen:
//!   $A000 load address + bitmap + screen + colour RAM (10,002 bytes).
//!
//! Input images: PNG (any pixel type the png crate expands: RGB, RGBA,
//! grayscale, palette, 16-bit), BMP (8-bit palette, 24 and 32-bit) or
//! binary PPM/PGM.  Cropping, resizing and the 0.5 blur follow Pillow:
//! the same Lanczos3 coefficients (22-bit fixed point) and the same
//! three-pass box blur, so the pixel arrays match `PIL` exactly.  The
//! float scoring follows the Python code in float32.
//!
//! Copyright (C) 2026 VERA Labs by Brian Scott.
//! Licensed under the GNU General Public License v3 or later.

use std::fs;
use std::io::BufWriter;
use std::path::Path;

// ------------------------------------------------------------------ palette

/// VIC-II palette (pepto), the same table the RADLANDS tools use.
pub const PAL: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00], [0xFF, 0xFF, 0xFF], [0x81, 0x33, 0x38], [0x75, 0xCE, 0xC8],
    [0x8E, 0x3C, 0x97], [0x56, 0xAC, 0x4D], [0x2E, 0x2C, 0x9B], [0xED, 0xF1, 0x71],
    [0x8E, 0x50, 0x29], [0x55, 0x38, 0x00], [0xC4, 0x6C, 0x71], [0x4A, 0x4A, 0x4A],
    [0x7B, 0x7B, 0x7B], [0xA9, 0xFF, 0x9F], [0x70, 0x6D, 0xEB], [0xB2, 0xB2, 0xB2],
];

fn pal_f(i: usize) -> [f32; 3] {
    [PAL[i][0] as f32, PAL[i][1] as f32, PAL[i][2] as f32]
}

// ------------------------------------------------------- numpy-style maths

/// numpy's pairwise summation: the accumulation order np.sum uses on a
/// contiguous float32 array.  <8 sequential, <=128 with 8 accumulators,
/// bigger split in two.
fn pairwise_f32(a: &[f32]) -> f32 {
    let n = a.len();
    if n == 0 {
        return 0.0;
    }
    if n < 8 {
        let mut res = -0.0f32;
        for v in a {
            res += *v;
        }
        return res;
    }
    if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for j in 0..8 {
                r[j] += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            res += a[i];
            i += 1;
        }
        return res;
    }
    let mut n2 = n / 2;
    n2 -= n2 % 8;
    pairwise_f32(&a[..n2]) + pairwise_f32(&a[n2..])
}

fn clip(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

/// glibc 2.39's cbrtf (frexp + one Newton step in double).  numpy's
/// np.cbrt on float32 calls that, and it is not always correctly rounded,
/// so porting it keeps the Lab values identical to the Python tools.
fn cbrt_f32(x: f32) -> f32 {
    const CBRT2: f64 = 1.2599210498948731648;
    const SQR_CBRT2: f64 = 1.5874010519681994748;
    const FACTOR: [f64; 5] = [1.0 / SQR_CBRT2, 1.0 / CBRT2, 1.0, CBRT2, SQR_CBRT2];
    let (m, xe) = frexp_f32(x.abs());
    if xe == 0 && x == 0.0 {
        return x + x;
    }
    let xm = m as f64;
    let u = (0.492659620528969547 + (0.697570460207922770 - 0.191502161678719066 * xm) * xm) as f32;
    let t2 = u * u * u;
    let ym = ((u as f64) * (t2 as f64 + 2.0 * xm) / (2.0 * t2 as f64 + xm) * FACTOR[(2 + xe % 3) as usize]) as f32;
    let ym = if x > 0.0 { ym } else { -ym };
    let k = xe / 3;
    (ym as f64 * 2f64.powi(k)) as f32
}

/// frexpf: x = m * 2^e with m in [0.5, 1)
fn frexp_f32(x: f32) -> (f32, i32) {
    if x == 0.0 || x.is_nan() || x.is_infinite() {
        return (x, 0);
    }
    let bits = x.to_bits();
    let mut e = ((bits >> 23) & 0xff) as i32;
    if e == 0 {
        // subnormal: scale up by 2^25 and recurse
        let (m, e2) = frexp_f32(x * 33554432.0);
        return (m, e2 - 25);
    }
    e -= 126;
    let mbits = (bits & 0x807fffff) | 0x3f000000;
    (f32::from_bits(mbits), e)
}

/// sRGB (0..255) -> CIELAB (D65), the mkload `_srgb_to_lab`.
/// numpy's float32 matmul is FMA-accumulated for 2-D and bigger inputs but
/// plain multiply-add for a single 1-D vector (out_mean below), so both
/// orders are here.
fn srgb_to_lab(rgb: [f32; 3]) -> [f32; 3] {
    srgb_to_lab_impl(rgb, true)
}

fn srgb_to_lab_1d(rgb: [f32; 3]) -> [f32; 3] {
    srgb_to_lab_impl(rgb, false)
}

fn srgb_to_lab_impl(rgb: [f32; 3], fma: bool) -> [f32; 3] {
    let mut l = [0f32; 3];
    for i in 0..3 {
        let c = clip(rgb[i] / 255.0, 0.0, 1.0);
        l[i] = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    }
    let m = [
        [0.4124564f32, 0.3575761, 0.1804375],
        [0.2126729, 0.7151522, 0.0721750],
        [0.0193339, 0.1191920, 0.9503041],
    ];
    let white = [0.95047f32, 1.0, 1.08883];
    let mut f = [0f32; 3];
    for r in 0..3 {
        let xyz = if fma {
            // numpy's 2-D float32 matmul: FMA accumulation in k order
            let mut acc = 0f32;
            acc = l[0].mul_add(m[r][0], acc);
            acc = l[1].mul_add(m[r][1], acc);
            acc = l[2].mul_add(m[r][2], acc);
            acc
        } else {
            // numpy's 1-D vector @ matrix: plain multiply-add, left to right
            (l[0] * m[r][0] + l[1] * m[r][1]) + l[2] * m[r][2]
        };
        let t = xyz / white[r];
        f[r] = if t > 0.008856 { cbrt_f32(t) } else { 7.787 * t + 16.0 / 116.0 };
    }
    [116.0 * f[1] - 16.0, 500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2])]
}

fn srgb_to_lin(c: f32) -> f32 {
    let c = clip(c / 255.0, 0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lin_to_srgb(c: f32) -> f32 {
    let c = clip(c, 0.0, 1.0);
    255.0 * if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

// -------------------------------------------------------------- image I/O

struct Img {
    w: usize,
    h: usize,
    px: Vec<u8>, // RGB
}

impl Img {
    fn new(w: usize, h: usize) -> Img {
        Img { w, h, px: vec![0; w * h * 3] }
    }
    #[inline]
    fn get(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }
    #[inline]
    fn set(&mut self, x: usize, y: usize, c: [u8; 3]) {
        let i = (y * self.w + x) * 3;
        self.px[i] = c[0];
        self.px[i + 1] = c[1];
        self.px[i + 2] = c[2];
    }
}

fn load_image(path: &str) -> Result<Img, String> {
    let data = fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
    if data.len() >= 8 && data[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        load_png(&data).map_err(|e| format!("{}: {}", path, e))
    } else if data.len() >= 2 && &data[..2] == b"BM" {
        load_bmp(&data).map_err(|e| format!("{}: {}", path, e))
    } else if data.len() >= 2 && data[0] == b'P' && (data[1] == b'6' || data[1] == b'5') {
        load_pnm(&data).map_err(|e| format!("{}: {}", path, e))
    } else {
        Err(format!("{}: unsupported image format (PNG, BMP, PPM/PGM)", path))
    }
}

fn load_png(data: &[u8]) -> Result<Img, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| format!("png: {}", e))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("png: {}", e))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let bytes = &buf[..info.buffer_size()];
    let mut px = Vec::with_capacity(w * h * 3);
    match info.color_type {
        png::ColorType::Rgb => px.extend_from_slice(bytes),
        png::ColorType::Rgba => {
            for c in bytes.chunks_exact(4) {
                px.extend_from_slice(&c[..3]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in bytes {
                px.extend_from_slice(&[g, g, g]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for c in bytes.chunks_exact(2) {
                px.extend_from_slice(&[c[0], c[0], c[0]]);
            }
        }
        png::ColorType::Indexed => return Err("png: palette not expanded".into()),
    }
    if px.len() != w * h * 3 {
        return Err("png: short pixel data".into());
    }
    Ok(Img { w, h, px })
}

fn u16le(d: &[u8], o: usize) -> usize {
    d[o] as usize | ((d[o + 1] as usize) << 8)
}
fn u32le(d: &[u8], o: usize) -> u32 {
    d[o] as u32 | ((d[o + 1] as u32) << 8) | ((d[o + 2] as u32) << 16) | ((d[o + 3] as u32) << 24)
}

fn load_bmp(data: &[u8]) -> Result<Img, String> {
    if data.len() < 54 {
        return Err("bmp: too short".into());
    }
    let off = u32le(data, 10) as usize;
    let dib = u32le(data, 14) as usize;
    let w = u32le(data, 18) as i32;
    let hraw = u32le(data, 22) as i32;
    let bpp = u16le(data, 28);
    let comp = u32le(data, 30);
    if w <= 0 || hraw == 0 || comp != 0 || dib < 40 {
        return Err("bmp: unsupported header (need uncompressed, 8/24/32-bit)".into());
    }
    let top_down = hraw < 0;
    let (w, h) = (w as usize, hraw.unsigned_abs() as usize);
    let row = ((bpp * w + 31) / 32) * 4;
    if off + row * h > data.len() {
        return Err("bmp: truncated".into());
    }
    let palette: Vec<[u8; 3]> = if bpp == 8 {
        let n = ((off - 14 - dib) / 4).min(256);
        (0..n)
            .map(|i| {
                let p = 14 + dib + i * 4;
                [data[p + 2], data[p + 1], data[p]]
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut im = Img::new(w, h);
    for y in 0..h {
        let sy = if top_down { y } else { h - 1 - y };
        let line = &data[off + sy * row..];
        for x in 0..w {
            let c = match bpp {
                8 => *palette.get(line[x] as usize).unwrap_or(&[0, 0, 0]),
                24 => [line[x * 3 + 2], line[x * 3 + 1], line[x * 3]],
                32 => [line[x * 4 + 2], line[x * 4 + 1], line[x * 4]],
                _ => return Err(format!("bmp: {}-bit not supported", bpp)),
            };
            im.set(x, y, c);
        }
    }
    Ok(im)
}

fn load_pnm(data: &[u8]) -> Result<Img, String> {
    let mut pos = 2usize;
    let tok = |pos: &mut usize| -> Result<usize, String> {
        loop {
            while *pos < data.len() && (data[*pos] as char).is_ascii_whitespace() {
                *pos += 1;
            }
            if *pos < data.len() && data[*pos] == b'#' {
                while *pos < data.len() && data[*pos] != b'\n' {
                    *pos += 1;
                }
                continue;
            }
            break;
        }
        let st = *pos;
        while *pos < data.len() && !(data[*pos] as char).is_ascii_whitespace() {
            *pos += 1;
        }
        let s = std::str::from_utf8(&data[st..*pos]).map_err(|_| "pnm: bad header".to_string())?;
        s.parse::<usize>().map_err(|_| format!("pnm: bad number '{}'", s))
    };
    let w = tok(&mut pos)?;
    let h = tok(&mut pos)?;
    let maxv = tok(&mut pos)?;
    if maxv != 255 || w == 0 || h == 0 {
        return Err("pnm: only 8-bit PPM/PGM supported".into());
    }
    pos += 1; // the single whitespace after the header
    let gray = data[1] == b'5';
    let n = if gray { w * h } else { w * h * 3 };
    if pos + n > data.len() {
        return Err("pnm: truncated".into());
    }
    let mut px = Vec::with_capacity(w * h * 3);
    if gray {
        for &g in &data[pos..pos + n] {
            px.extend_from_slice(&[g, g, g]);
        }
    } else {
        px.extend_from_slice(&data[pos..pos + n]);
    }
    Ok(Img { w, h, px })
}

fn save_png(path: &str, im: &Img) -> Result<(), String> {
    if let Some(p) = Path::new(path).parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p).map_err(|e| format!("{}: {}", path, e))?;
        }
    }
    let f = fs::File::create(path).map_err(|e| format!("{}: {}", path, e))?;
    let w = BufWriter::new(f);
    let mut enc = png::Encoder::new(w, im.w as u32, im.h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| format!("{}: {}", path, e))?;
    writer.write_image_data(&im.px).map_err(|e| format!("{}: {}", path, e))?;
    writer.finish().map_err(|e| format!("{}: {}", path, e))?;
    Ok(())
}

// ------------------------------------------------------------ PIL resample
//
// A port of Pillow's Resample.c (LANCZOS, 8-bit) and BoxBlur.c
// (ImagingGaussianBlur = three box blurs).  Same fixed-point coefficients,
// same edge handling, so the resized/blurred bytes match PIL byte for byte.

const PRECISION_BITS: i32 = 32 - 8 - 2; // 22

fn sinc_filter(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let x = x * std::f64::consts::PI;
    x.sin() / x
}

fn lanczos_filter(x: f64) -> f64 {
    if x >= -3.0 && x < 3.0 {
        sinc_filter(x) * sinc_filter(x / 3.0)
    } else {
        0.0
    }
}

struct Coeffs {
    ksize: usize,
    bounds: Vec<(i32, i32)>, // (first source index, count)
    kk: Vec<i32>,            // out_size * ksize, 22-bit fixed point
}

fn precompute_coeffs(in_size: usize, out_size: usize) -> Coeffs {
    let in0 = 0.0f32;
    let in1 = in_size as f32;
    let support0 = 3.0f64;
    let scale: f64 = (in1 - in0) as f64 / out_size as f64;
    let filterscale = if scale < 1.0 { 1.0 } else { scale };
    let support = support0 * filterscale;
    let ksize = (support.ceil() as usize) * 2 + 1;
    let mut bounds = vec![(0i32, 0i32); out_size];
    let mut kk = vec![0i32; out_size * ksize];
    for xx in 0..out_size {
        let center = in0 as f64 + (xx as f64 + 0.5) * scale;
        let mut xmin = (center - support + 0.5) as i32;
        if xmin < 0 {
            xmin = 0;
        }
        let mut xmax = (center + support + 0.5) as i32;
        if xmax > in_size as i32 {
            xmax = in_size as i32;
        }
        let count = (xmax - xmin) as usize;
        let ss = 1.0 / filterscale;
        let mut w = vec![0f64; count];
        let mut ww = 0f64;
        for x in 0..count {
            let wv = lanczos_filter((x as f64 + xmin as f64 - center + 0.5) * ss);
            w[x] = wv;
            ww += wv;
        }
        for x in 0..count {
            if ww != 0.0 {
                w[x] /= ww;
            }
        }
        for x in 0..count {
            let v = w[x] * ((1i64 << PRECISION_BITS) as f64);
            kk[xx * ksize + x] = if w[x] < 0.0 { (-0.5 + v) as i32 } else { (0.5 + v) as i32 };
        }
        bounds[xx] = (xmin, count as i32);
    }
    Coeffs { ksize, bounds, kk }
}

#[inline]
fn clip8(ss: i64) -> u8 {
    let v = (ss >> PRECISION_BITS).clamp(0, 255);
    v as u8
}

fn resample_horizontal(src: &Img, out_w: usize, c: &Coeffs, y0: usize, y1: usize) -> Img {
    let h = y1 - y0;
    let mut out = Img::new(out_w, h);
    for yy in 0..h {
        let row = &src.px[(y0 + yy) * src.w * 3..];
        for xx in 0..out_w {
            let (xmin, count) = c.bounds[xx];
            let count = count as usize;
            let k = &c.kk[xx * c.ksize..xx * c.ksize + count];
            let mut ss = [1i64 << (PRECISION_BITS - 1); 3];
            for x in 0..count {
                let p = ((x as i32 + xmin) as usize) * 3;
                for ch in 0..3 {
                    ss[ch] += row[p + ch] as i64 * k[x] as i64;
                }
            }
            let o = (yy * out_w + xx) * 3;
            out.px[o] = clip8(ss[0]);
            out.px[o + 1] = clip8(ss[1]);
            out.px[o + 2] = clip8(ss[2]);
        }
    }
    out
}

fn resample_vertical(src: &Img, out_h: usize, c: &Coeffs, shift: i32) -> Img {
    let out_w = src.w;
    let mut out = Img::new(out_w, out_h);
    for yy in 0..out_h {
        let (ymin0, count) = c.bounds[yy];
        let ymin = ymin0 - shift;
        let count = count as usize;
        let k = &c.kk[yy * c.ksize..yy * c.ksize + count];
        for xx in 0..out_w {
            let mut ss = [1i64 << (PRECISION_BITS - 1); 3];
            for y in 0..count {
                let py = (y as i32 + ymin) as usize;
                let p = (py * out_w + xx) * 3;
                for ch in 0..3 {
                    ss[ch] += src.px[p + ch] as i64 * k[y] as i64;
                }
            }
            let o = (yy * out_w + xx) * 3;
            out.px[o] = clip8(ss[0]);
            out.px[o + 1] = clip8(ss[1]);
            out.px[o + 2] = clip8(ss[2]);
        }
    }
    out
}

fn resize_lanczos(src: &Img, out_w: usize, out_h: usize) -> Img {
    let need_h = out_w != src.w;
    let need_v = out_h != src.h;
    if !need_h && !need_v {
        return Img { w: src.w, h: src.h, px: src.px.clone() };
    }
    let ch = precompute_coeffs(src.w, out_w);
    let cv = precompute_coeffs(src.h, out_h);
    if !need_v {
        return resample_horizontal(src, out_w, &ch, 0, src.h);
    }
    let ybox_first = cv.bounds[0].0;
    let last = out_h - 1;
    let ybox_last = cv.bounds[last].0 + cv.bounds[last].1;
    let (vsrc, shift) = if need_h {
        let temp = resample_horizontal(src, out_w, &ch, ybox_first as usize, ybox_last as usize);
        (temp, ybox_first)
    } else {
        (Img { w: src.w, h: src.h, px: src.px.clone() }, 0)
    };
    resample_vertical(&vsrc, out_h, &cv, shift)
}

fn transpose(im: &Img) -> Img {
    let mut out = Img::new(im.h, im.w);
    for y in 0..im.h {
        for x in 0..im.w {
            let c = im.get(x, y);
            out.set(y, x, c);
        }
    }
    out
}

fn gaussian_blur_radius(radius: f32, passes: f32) -> f32 {
    let sigma2 = radius * radius / passes;
    let l_big = (12.0f32 * sigma2 + 1.0).sqrt();
    let l = ((l_big - 1.0) / 2.0).floor();
    let mut a = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * sigma2);
    a /= 6.0 * (sigma2 - (l + 1.0) * (l + 1.0));
    l + a
}

fn line_box_blur8(inp: &[u8], lastx: usize, radius: usize, edge_a: usize, edge_b: usize, ww: u32, fw: u32, out: &mut [u8]) {
    let get = |i: usize| -> u32 { inp[i] as u32 };
    let mut acc: u32 = get(0).wrapping_mul(radius as u32 + 1);
    for x in 0..edge_a.saturating_sub(1) {
        acc = acc.wrapping_add(get(x));
    }
    acc = acc.wrapping_add(get(lastx).wrapping_mul((radius + 1 - edge_a) as u32));
    let save = |bulk: u32| -> u8 { ((bulk.wrapping_add(1 << 23)) >> 24) as u8 };
    if edge_a <= edge_b {
        for x in 0..edge_a {
            acc = acc.wrapping_add(get(x + radius)).wrapping_sub(get(0));
            let bulk = acc.wrapping_mul(ww).wrapping_add(get(0).wrapping_add(get(x + radius + 1)).wrapping_mul(fw));
            out[x] = save(bulk);
        }
        for x in edge_a..edge_b {
            acc = acc.wrapping_add(get(x + radius)).wrapping_sub(get(x - radius - 1));
            let bulk = acc
                .wrapping_mul(ww)
                .wrapping_add(get(x - radius - 1).wrapping_add(get(x + radius + 1)).wrapping_mul(fw));
            out[x] = save(bulk);
        }
        for x in edge_b..=lastx {
            acc = acc.wrapping_add(get(lastx)).wrapping_sub(get(x - radius - 1));
            let bulk = acc.wrapping_mul(ww).wrapping_add(get(x - radius - 1).wrapping_add(get(lastx)).wrapping_mul(fw));
            out[x] = save(bulk);
        }
    } else {
        for x in 0..edge_b {
            acc = acc.wrapping_add(get(x + radius)).wrapping_sub(get(0));
            let bulk = acc.wrapping_mul(ww).wrapping_add(get(0).wrapping_add(get(x + radius + 1)).wrapping_mul(fw));
            out[x] = save(bulk);
        }
        for x in edge_b..edge_a {
            acc = acc.wrapping_add(get(lastx)).wrapping_sub(get(0));
            let bulk = acc.wrapping_mul(ww).wrapping_add(get(0).wrapping_add(get(lastx)).wrapping_mul(fw));
            out[x] = save(bulk);
        }
        for x in edge_a..=lastx {
            acc = acc.wrapping_add(get(lastx)).wrapping_sub(get(x - radius - 1));
            let bulk = acc.wrapping_mul(ww).wrapping_add(get(x - radius - 1).wrapping_add(get(lastx)).wrapping_mul(fw));
            out[x] = save(bulk);
        }
    }
}

fn horizontal_box_blur(im: &mut Img, fr: f32) {
    let radius = fr as i32;
    let w = im.w as i32;
    let ww = ((1u32 << 24) as f32 / (fr * 2.0 + 1.0)) as u32;
    let fw = ((1u32 << 24).wrapping_sub(((radius * 2 + 1) as u32).wrapping_mul(ww))) / 2;
    let edge_a = std::cmp::min(radius + 1, w) as usize;
    let edge_b = std::cmp::max(w - radius - 1, 0) as usize;
    let r = radius as usize;
    for y in 0..im.h {
        for ch in 0..3 {
            let line: Vec<u8> = (0..im.w).map(|x| im.px[(y * im.w + x) * 3 + ch]).collect();
            let mut out = vec![0u8; im.w];
            line_box_blur8(&line, im.w - 1, r, edge_a, edge_b, ww, fw, &mut out);
            for x in 0..im.w {
                im.px[(y * im.w + x) * 3 + ch] = out[x];
            }
        }
    }
}

/// Pillow's GaussianBlur: three box blurs per direction with the box radius
/// from _gaussian_blur_radius().
fn gaussian_blur(im: &mut Img, radius: f32) {
    if radius == 0.0 {
        return;
    }
    let fr = gaussian_blur_radius(radius, 3.0);
    if fr == 0.0 {
        return;
    }
    let passes = 3;
    for _ in 0..passes {
        horizontal_box_blur(im, fr);
    }
    let mut t = transpose(im);
    for _ in 0..passes {
        horizontal_box_blur(&mut t, fr);
    }
    *im = transpose(&t);
}

fn scale_nearest(im: &Img, sx: usize, sy: usize) -> Img {
    let mut out = Img::new(im.w * sx, im.h * sy);
    for y in 0..out.h {
        for x in 0..out.w {
            let c = im.get(x / sx, y / sy);
            out.set(x, y, c);
        }
    }
    out
}

fn crop(im: &Img, x0: usize, y0: usize, w: usize, h: usize) -> Img {
    let mut out = Img::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let c = im.get(x0 + x, y0 + y);
            out.set(x, y, c);
        }
    }
    out
}

// ----------------------------------------------------------------- mkart

const ART_COLS: usize = 16;
const ART_ROWS: usize = 10;
const ART_W: usize = ART_COLS * 8; // 128
const ART_H: usize = ART_ROWS * 8; // 80

/// palette entries offered to the mkart quantiser (no yellow 7, no light red 10)
const ART_ALLOW: [usize; 13] = [1, 2, 3, 4, 5, 6, 8, 9, 11, 12, 13, 14, 15];

/// mkart.py load_cover: cover-crop to 16:10, LANCZOS to 128x80, 0.5 blur,
/// saturation 1.15, contrast 1.05, clip.
fn mkart_load_cover(path: &str) -> Result<Vec<[f32; 3]>, String> {
    let src = load_image(path)?;
    let (sw, sh) = (src.w, src.h);
    let target = ART_W as f64 / ART_H as f64;
    let im = if sw as f64 / sh as f64 > target {
        let nw = (sh as f64 * target).round_ties_even() as usize;
        crop(&src, (sw - nw) / 2, 0, nw, sh)
    } else {
        let nh = (sw as f64 / target).round_ties_even() as usize;
        crop(&src, 0, (sh - nh) / 2, sw, nh)
    };
    let mut r = resize_lanczos(&im, ART_W, ART_H);
    gaussian_blur(&mut r, 0.5);
    let mut px: Vec<[f32; 3]> = Vec::with_capacity(ART_W * ART_H);
    for c in r.px.chunks_exact(3) {
        px.push([c[0] as f32, c[1] as f32, c[2] as f32]);
    }
    // sat 1.15: g = mean(rgb); a = g + (a - g) * sat
    for p in px.iter_mut() {
        let g = (p[0] + p[1] + p[2]) / 3.0;
        for c in p.iter_mut() {
            *c = g + (*c - g) * 1.15;
        }
    }
    // contrast 1.05: a = (a - 128) * contrast + 128
    for p in px.iter_mut() {
        for c in p.iter_mut() {
            *c = (*c - 128.0) * 1.05 + 128.0;
        }
    }
    for p in px.iter_mut() {
        for c in p.iter_mut() {
            *c = clip(*c, 0.0, 255.0);
        }
    }
    Ok(px)
}

/// mkart.py quantise: -> (tiles 1280 bytes, colours 160)
fn mkart_quantise(img: &[[f32; 3]]) -> (Vec<u8>, Vec<u8>) {
    let pal: Vec<[f32; 3]> = ART_ALLOW.iter().map(|&i| pal_f(i)).collect();
    let n = pal.len();
    let p2: Vec<f32> = pal
        .iter()
        .map(|p| (p[0] * p[0] + p[1] * p[1]) + p[2] * p[2])
        .collect();
    let mut tiles = vec![0u8; ART_COLS * ART_ROWS * 8];
    let mut colours = vec![0u8; ART_COLS * ART_ROWS];
    let mut sq = vec![0f32; 64 * 3];

    for cy in 0..ART_ROWS {
        for cx in 0..ART_COLS {
            let ci = cy * ART_COLS + cx;
            let mut cell = [[0f32; 3]; 64];
            for y in 0..8 {
                for x in 0..8 {
                    cell[y * 8 + x] = img[(cy * 8 + y) * ART_W + cx * 8 + x];
                }
            }
            for i in 0..64 {
                for ch in 0..3 {
                    sq[i * 3 + ch] = cell[i][ch] * cell[i][ch];
                }
            }
            let base = pairwise_f32(&sq);
            // dots[pixel][colour] = cell @ pal.T, accumulated with FMA in k order
            let mut score = vec![0f32; 64 * n];
            for i in 0..64 {
                for c in 0..n {
                    let mut acc = 0f32;
                    for k in 0..3 {
                        acc = cell[i][k].mul_add(pal[c][k], acc);
                    }
                    // score = 2.0 * dots - p2
                    score[i * n + c] = 2.0f32 * acc - p2[c];
                }
            }
            // per colour: pixels sorted by score descending (stable on ties)
            let mut order = vec![vec![0usize; 64]; n];
            for c in 0..n {
                let mut idx: Vec<usize> = (0..64).collect();
                idx.sort_by(|&a, &b| score[b * n + c].total_cmp(&score[a * n + c]));
                order[c] = idx;
            }
            let mut cum = vec![0f32; n];
            let mut best_err = f32::INFINITY;
            let (mut bk, mut bc, mut bcsum) = (0usize, 0usize, 0f32);
            for k in 0..64 {
                for c in 0..n {
                    cum[c] += score[order[c][k] * n + c];
                    let e = base - cum[c];
                    if e < best_err {
                        best_err = e;
                        bk = k;
                        bc = c;
                        bcsum = cum[c];
                    }
                }
            }
            if bcsum <= 1.0 {
                colours[ci] = 0;
                continue; // tile stays 8 zero bytes
            }
            colours[ci] = ART_ALLOW[bc] as u8;
            let mut lit = [false; 64];
            for k in 0..=bk {
                lit[order[bc][k]] = true;
            }
            for y in 0..8 {
                let mut b = 0u8;
                for x in 0..8 {
                    b = (b << 1) | if lit[y * 8 + x] { 1 } else { 0 };
                }
                tiles[ci * 8 + y] = b;
            }
        }
    }
    (tiles, colours)
}

/// mkart.py cap_pool: keep the cap most-used tiles, snap the others to the
/// nearest kept tile (Hamming distance over the 8 bytes).
fn art_cap_pool(tiles: &[u8], cap: usize) -> Vec<u8> {
    if cap == 0 {
        return tiles.to_vec();
    }
    let mut counts: Vec<([u8; 8], usize)> = Vec::new();
    for i in 0..160 {
        let t: [u8; 8] = tiles[i * 8..i * 8 + 8].try_into().unwrap();
        if let Some(e) = counts.iter_mut().find(|e| e.0 == t) {
            e.1 += 1;
        } else {
            counts.push((t, 1));
        }
    }
    if counts.len() <= cap {
        return tiles.to_vec();
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    counts.truncate(cap);
    let mut out = vec![0u8; 160 * 8];
    for i in 0..160 {
        let t = &tiles[i * 8..i * 8 + 8];
        let mut best = 0usize;
        let mut bd = usize::MAX;
        for (j, p) in counts.iter().enumerate() {
            let d = (0..8).filter(|&k| p.0[k] != t[k]).count();
            if d < bd {
                bd = d;
                best = j;
            }
        }
        out[i * 8..i * 8 + 8].copy_from_slice(&counts[best].0);
    }
    out
}

/// mkart.py pack: dedupe tiles -> record [ntiles][pool][idx 160][colours 80].
fn art_record(name: &str, tiles: &[u8], colours: &[u8], cap: usize) -> Result<(Vec<u8>, usize), String> {
    let tiles = art_cap_pool(tiles, cap);
    let mut pool: Vec<[u8; 8]> = Vec::new();
    let mut idx = vec![0u8; 160];
    for i in 0..160 {
        let t: [u8; 8] = tiles[i * 8..i * 8 + 8].try_into().unwrap();
        let find = pool.iter().position(|p| *p == t);
        let p = match find {
            Some(p) => p,
            None => {
                pool.push(t);
                pool.len() - 1
            }
        };
        idx[i] = p as u8;
    }
    if pool.len() > 255 {
        return Err(format!("{}: tile pool {} > 255", name, pool.len()));
    }
    let mut cols = vec![0u8; 80];
    for i in 0..80 {
        cols[i] = (colours[i * 2] & 15) | ((colours[i * 2 + 1] & 15) << 4);
    }
    let mut rec = vec![pool.len() as u8];
    for p in &pool {
        rec.extend_from_slice(p);
    }
    rec.extend_from_slice(&idx);
    rec.extend_from_slice(&cols);
    Ok((rec, pool.len()))
}

/// mkart.py render: the preview with the VIC-II palette.
fn art_render(tiles: &[u8], colours: &[u8]) -> Img {
    let mut im = Img::new(ART_W, ART_H);
    for cy in 0..ART_ROWS {
        for cx in 0..ART_COLS {
            let ci = cy * ART_COLS + cx;
            let col = PAL[colours[ci] as usize];
            for y in 0..8 {
                let b = tiles[ci * 8 + y];
                for x in 0..8 {
                    if b & (0x80 >> x) != 0 {
                        im.set(cx * 8 + x, cy * 8 + y, col);
                    }
                }
            }
        }
    }
    im
}

/// mkart.py main: `--only-preview SRC OUT.png`
fn art_only_preview(src: &str, out: &str) -> Result<(), String> {
    let img = mkart_load_cover(src)?;
    let (tiles, colours) = mkart_quantise(&img);
    save_png(out, &scale_nearest(&art_render(&tiles, &colours), 4, 4))?;
    Ok(())
}

/// mkart.py build(outdir, srcs)
fn art_build(outdir: &str, srcs: &[String], cap: usize, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let dir = Path::new(outdir);
    let artdir = dir.join("art");
    fs::create_dir_all(&artdir).map_err(|e| format!("{}: {}", outdir, e))?;
    let mut recs: Vec<Vec<u8>> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for src in srcs {
        let stem = Path::new(src)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("{}: no file name", src))?
            .to_string();
        let img = mkart_load_cover(src)?;
        let (t, c) = mkart_quantise(&img);
        let (rec, n) = art_record(&stem, &t, &c, cap)?;
        let preview = dir.join(format!("{}_preview.png", stem));
        save_png(preview.to_str().unwrap(), &scale_nearest(&art_render(&t, &c), 4, 4))?;
        log(format!("{:<14} {:>4} bytes ({:>3} tiles)", stem, rec.len(), n));
        recs.push(rec);
        names.push(stem);
    }
    let mut blob: Vec<u8> = Vec::new();
    let mut offs: Vec<u16> = Vec::new();
    for r in &recs {
        offs.push(blob.len() as u16);
        blob.extend_from_slice(r);
    }
    fs::write(dir.join("arts.bin"), &blob).map_err(|e| format!("{}: {}", outdir, e))?;
    let mut ob = Vec::with_capacity(offs.len() * 2);
    for o in &offs {
        ob.push((*o & 0xFF) as u8);
        ob.push((*o >> 8) as u8);
    }
    fs::write(dir.join("art_off.bin"), &ob).map_err(|e| format!("{}: {}", outdir, e))?;
    for (i, r) in recs.iter().enumerate() {
        let mut f = vec![0u8, 0u8];
        f.extend_from_slice(r);
        fs::write(artdir.join(format!("{}.rec", i)), &f).map_err(|e| format!("{}: {}", outdir, e))?;
    }
    let mut h = String::new();
    h.push_str("/* generated by tools/mkart.py -- do not edit */\n");
    h.push_str("#ifndef ART_H\n#define ART_H\n\n");
    for (i, n) in names.iter().enumerate() {
        h.push_str(&format!("#define ART_{} {}\n", n.to_uppercase(), i));
    }
    h.push_str(&format!("#define NARTS {}\n", names.len()));
    h.push_str("#define ART_W 16\n#define ART_H_T 10\n\n");
    h.push_str(&format!(
        "/* art data lives on the disk as ART0..ART{} (see tools/mkd64.py) */\n#endif\n",
        names.len().saturating_sub(1)
    ));
    fs::write(dir.join("art.h"), h).map_err(|e| format!("{}: {}", outdir, e))?;
    log(format!("total {} bytes for {} arts", blob.len(), names.len()));
    Ok(())
}

// ------------------------------------------------------------------ mc16

const MC_FW: usize = 160;
const MC_FH: usize = 200;
const MC_CW: usize = 40;
const MC_CH: usize = 25;
const MC_CELL_W: usize = 4;
const MC_CELL_H: usize = 8;
const MC_NPIX: usize = 32;
const MC_NCELL: usize = MC_CW * MC_CH;
const FAT_ASPECT: f64 = 5.0 / 3.0;

const BAYER2: [[f32; 2]; 2] = [[1.0, 2.0], [4.0, 3.0]];

struct McTables {
    plab: [[f32; 3]; 16],
    pal_lin: [[f32; 3]; 16],
    mixlab: Vec<[[f32; 3]; 8]>, // 16 * 16 entries, index i*16+j
    thr_cell: [f32; MC_NPIX],
}

impl McTables {
    fn new() -> McTables {
        let mut plab = [[0f32; 3]; 16];
        let mut pal_lin = [[0f32; 3]; 16];
        for i in 0..16 {
            let p = pal_f(i);
            plab[i] = srgb_to_lab(p);
            pal_lin[i] = [srgb_to_lin(p[0]), srgb_to_lin(p[1]), srgb_to_lin(p[2])];
        }
        let mut mixlab = vec![[[0f32; 3]; 8]; 16 * 16];
        for i in 0..16 {
            for j in 0..16 {
                for k in 0..8 {
                    let f = k as f32 / 8.0f32;
                    let c = [
                        (1.0 - f) * pal_lin[i][0] + f * pal_lin[j][0],
                        (1.0 - f) * pal_lin[i][1] + f * pal_lin[j][1],
                        (1.0 - f) * pal_lin[i][2] + f * pal_lin[j][2],
                    ];
                    mixlab[i * 16 + j][k] =
                        srgb_to_lab([lin_to_srgb(c[0]), lin_to_srgb(c[1]), lin_to_srgb(c[2])]);
                }
            }
        }
        // 2x2 ordered dither thresholds tiled over the 4x8 fat-pixel cell
        let mut thr_cell = [0f32; MC_NPIX];
        for ry in 0..MC_CELL_H {
            for k in 0..MC_CELL_W {
                thr_cell[ry * 4 + k] = (BAYER2[ry % 2][k % 2] - 0.5) / 4.0;
            }
        }
        McTables { plab, pal_lin, mixlab, thr_cell }
    }
}

/// mc16.py load_fat: shrink the source to the 160x200 fat-pixel grid keeping
/// the aspect ratio; the rest is the background colour.
fn mc16_load_fat(path: &str, bg: usize) -> Result<Vec<[f32; 3]>, String> {
    let im = load_image(path)?;
    let ar = im.w as f64 / im.h as f64;
    let h = (MC_FW as f64 * FAT_ASPECT / ar).round_ties_even() as usize;
    let bgc = PAL[bg];
    let mut canvas = Img::new(MC_FW, MC_FH);
    for y in 0..MC_FH {
        for x in 0..MC_FW {
            canvas.set(x, y, bgc);
        }
    }
    if h > MC_FH {
        let mut w = (MC_FH as f64 * ar / FAT_ASPECT).round_ties_even() as usize;
        w -= w & 1;
        let im2 = resize_lanczos(&im, w.max(2), MC_FH);
        let x0 = (MC_FW - im2.w) / 2;
        for y in 0..im2.h {
            for x in 0..im2.w {
                if x0 + x < MC_FW {
                    canvas.set(x0 + x, y, im2.get(x, y));
                }
            }
        }
    } else {
        let im2 = resize_lanczos(&im, MC_FW, h);
        let y0 = (MC_FH - h) / 2;
        for y in 0..h {
            for x in 0..MC_FW {
                canvas.set(x, y0 + y, im2.get(x, y));
            }
        }
    }
    let mut out = Vec::with_capacity(MC_FW * MC_FH);
    for c in canvas.px.chunks_exact(3) {
        out.push([c[0] as f32, c[1] as f32, c[2] as f32]);
    }
    Ok(out)
}

/// Evaluate one cell's colour set (bg + three colours) with the 2x2
/// line/dot-swap dither.  -> (error, 32 two-bit codes).
fn mc_eval_cell(t: &McTables, target: &[[f32; 3]; MC_NPIX], setcols: [usize; 3], bg: usize, chr_w: f32) -> (f64, [u8; MC_NPIX]) {
    let cols_rgb = [bg, setcols[0], setcols[1], setcols[2]];
    // candidates: the 4 pure colours, then every pair at k/8 (k = 1..7)
    let mut labs: Vec<[f32; 3]> = Vec::with_capacity(46);
    let mut lo: Vec<u8> = Vec::with_capacity(46);
    let mut hi: Vec<u8> = Vec::with_capacity(46);
    let mut frac: Vec<f32> = Vec::with_capacity(46);
    for a in 0..4 {
        labs.push(t.mixlab[cols_rgb[a] * 16 + cols_rgb[a]][0]);
        lo.push(a as u8);
        hi.push(a as u8);
        frac.push(0.0);
    }
    for a in 0..4 {
        for b in (a + 1)..4 {
            for k in 1..8 {
                labs.push(t.mixlab[cols_rgb[a] * 16 + cols_rgb[b]][k]);
                lo.push(a as u8);
                hi.push(b as u8);
                frac.push(k as f32 / 8.0);
            }
        }
    }
    let cell_lab = [
        t.plab[cols_rgb[0]],
        t.plab[cols_rgb[1]],
        t.plab[cols_rgb[2]],
        t.plab[cols_rgb[3]],
    ];
    let cell_lin = [
        t.pal_lin[cols_rgb[0]],
        t.pal_lin[cols_rgb[1]],
        t.pal_lin[cols_rgb[2]],
        t.pal_lin[cols_rgb[3]],
    ];
    let mut best = [0usize; MC_NPIX];
    let mut code = [0u8; MC_NPIX];
    for i in 0..MC_NPIX {
        let tp = target[i];
        // np.hypot on float32 is the correctly rounded one (glibc hypotf)
        let ct = (tp[1] as f64).hypot(tp[2] as f64) as f32;
        let mut bd = f32::INFINITY;
        for (j, c) in labs.iter().enumerate() {
            let d = (tp[0] - c[0]) * (tp[0] - c[0]) + (tp[1] - c[1]) * (tp[1] - c[1]) + (tp[2] - c[2]) * (tp[2] - c[2]);
            let cc = (c[1] as f64).hypot(c[2] as f64) as f32;
            let dd = ct - cc;
            let d = d + chr_w * (dd * dd);
            if d < bd {
                bd = d;
                best[i] = j;
            }
        }
        code[i] = if frac[best[i]] > t.thr_cell[i] { hi[best[i]] } else { lo[best[i]] };
    }
    // cell average colour after the dither (linear light), in Lab
    let mut sum = [0f32; 3];
    for i in 0..MC_NPIX {
        let c = cell_lin[code[i] as usize];
        sum[0] += c[0];
        sum[1] += c[1];
        sum[2] += c[2];
    }
    let mean = [sum[0] / 32.0, sum[1] / 32.0, sum[2] / 32.0];
    let out_mean = srgb_to_lab_1d([lin_to_srgb(mean[0]), lin_to_srgb(mean[1]), lin_to_srgb(mean[2])]);
    // target mean (sequential over the 32 pixels)
    let mut tm = [0f32; 3];
    for p in target.iter() {
        tm[0] += p[0];
        tm[1] += p[1];
        tm[2] += p[2];
    }
    let tmean = [tm[0] / 32.0, tm[1] / 32.0, tm[2] / 32.0];
    // the mean term is a float32 sum; _eval_cell then combines the three
    // terms in Python float (double), so keep e in f64 from here on
    let mean_term = (out_mean[0] - tmean[0]) * (out_mean[0] - tmean[0])
        + (out_mean[1] - tmean[1]) * (out_mean[1] - tmean[1])
        + (out_mean[2] - tmean[2]) * (out_mean[2] - tmean[2]);
    let mut e = mean_term as f64;
    // detail: mean over the 32 pixels of the squared Lab distance
    // (numpy's mean() on the contiguous 32-value array is a pairwise sum)
    let mut dv = [0f32; MC_NPIX];
    for i in 0..MC_NPIX {
        let o = cell_lab[code[i] as usize];
        let tp = target[i];
        dv[i] = (o[0] - tp[0]) * (o[0] - tp[0]) + (o[1] - tp[1]) * (o[1] - tp[1]) + (o[2] - tp[2]) * (o[2] - tp[2]);
    }
    let detail = pairwise_f32(&dv) / 32.0;
    e += 0.08f64 * detail as f64;
    // noise cost on high-contrast mixes
    let mut nv = [0f32; MC_NPIX];
    for i in 0..MC_NPIX {
        let a = cell_lab[hi[best[i]] as usize];
        let b = cell_lab[lo[best[i]] as usize];
        let pdist = (a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]) + (a[2] - b[2]) * (a[2] - b[2]);
        let f = frac[best[i]];
        nv[i] = pdist * f * (1.0 - f);
    }
    let noise = pairwise_f32(&nv) / 32.0;
    e += 0.02f64 * noise as f64;
    (e, code)
}

/// mc16.py convert: 160x200 RGB -> (bitmap 8000, screen 1000, colram 1000, bg, mean err)
fn mc16_convert(t: &McTables, fat: &[[f32; 3]], bg: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>, f64) {
    // Lab per fat pixel
    let lab: Vec<[f32; 3]> = fat.iter().map(|p| srgb_to_lab(*p)).collect();
    let mut bitmap = vec![0u8; 8000];
    let mut screen = vec![0u8; 1000];
    let mut colram = vec![0u8; 1000];
    let mut total_err = 0f64;
    for cy in 0..MC_CH {
        for cx in 0..MC_CW {
            let ci = cy * MC_CW + cx;
            let mut cell = [[0f32; 3]; MC_NPIX];
            for ry in 0..MC_CELL_H {
                for k in 0..MC_CELL_W {
                    cell[ry * 4 + k] = lab[(cy * 8 + ry) * MC_FW + cx * 4 + k];
                }
            }
            // nearest palette colour per fat pixel, and squared distances
            let mut d16 = [[0f32; 16]; MC_NPIX];
            let mut nearest = [0usize; MC_NPIX];
            for i in 0..MC_NPIX {
                let p = cell[i];
                let mut bd = f32::INFINITY;
                let mut bi = 0usize;
                for c in 0..16 {
                    let q = t.plab[c];
                    let d = (p[0] - q[0]) * (p[0] - q[0]) + (p[1] - q[1]) * (p[1] - q[1]) + (p[2] - q[2]) * (p[2] - q[2]);
                    d16[i][c] = d;
                    if d < bd {
                        bd = d;
                        bi = c;
                    }
                }
                nearest[i] = bi;
            }
            // mean Lab of the cell (sequential over 32 pixels)
            let mut m = [0f32; 3];
            for p in cell.iter() {
                m[0] += p[0];
                m[1] += p[1];
                m[2] += p[2];
            }
            let mean_lab = [m[0] / 32.0, m[1] / 32.0, m[2] / 32.0];
            let mut dmean = [0f32; 16];
            for c in 0..16 {
                let q = t.plab[c];
                dmean[c] = (mean_lab[0] - q[0]) * (mean_lab[0] - q[0])
                    + (mean_lab[1] - q[1]) * (mean_lab[1] - q[1])
                    + (mean_lab[2] - q[2]) * (mean_lab[2] - q[2]);
            }
            // candidate pool: top-3 nearest counts, 4 nearest to the mean,
            // nearest of the most/least confident pixels
            let mut cnt = [0usize; 16];
            for &n in nearest.iter() {
                cnt[n] += 1;
            }
            let mut order: Vec<usize> = (0..16).collect();
            order.sort_by(|&a, &b| cnt[b].cmp(&cnt[a])); // stable: index order on ties
            let mut pool: Vec<usize> = Vec::new();
            for &c in order.iter().take(3) {
                if cnt[c] > 0 {
                    pool.push(c);
                }
            }
            let mut byd: Vec<usize> = (0..16).collect();
            byd.sort_by(|&a, &b| dmean[a].total_cmp(&dmean[b]));
            for &c in byd.iter().take(4) {
                if !pool.contains(&c) {
                    pool.push(c);
                }
            }
            let mut dl = [f32::INFINITY; MC_NPIX];
            for i in 0..MC_NPIX {
                for c in 0..16 {
                    if d16[i][c] < dl[i] {
                        dl[i] = d16[i][c];
                    }
                }
            }
            let mut pmin = 0usize;
            let mut pmax = 0usize;
            for i in 0..MC_NPIX {
                if dl[i] < dl[pmin] {
                    pmin = i;
                }
                if dl[i] > dl[pmax] {
                    pmax = i;
                }
            }
            for p in [pmin, pmax] {
                let c = nearest[p];
                if !pool.contains(&c) {
                    pool.push(c);
                }
            }
            let mut pool2: Vec<usize> = pool.into_iter().filter(|&c| c != bg).collect();
            pool2.truncate(7);
            let pool = pool2;
            let mut sets: Vec<(usize, usize, usize)> = Vec::new();
            for a in 0..pool.len() {
                for b in (a + 1)..pool.len() {
                    for c in (b + 1)..pool.len() {
                        sets.push((pool[a], pool[b], pool[c]));
                    }
                }
            }
            if sets.is_empty() {
                let p = if !pool.is_empty() { pool[0] } else { (bg + 1) % 16 };
                sets = if pool.len() >= 2 {
                    vec![(pool[0], pool[1], pool[1]), (pool[0], pool[0], pool[1])]
                } else {
                    vec![(p, p, p)]
                };
            }
            let mut best: Option<(f64, [u8; MC_NPIX], (usize, usize, usize))> = None;
            for st in sets {
                let (err, code) = mc_eval_cell(t, &cell, [st.0, st.1, st.2], bg, 0.25);
                if best.is_none() || err < best.as_ref().unwrap().0 {
                    best = Some((err, code, st));
                }
            }
            let (err, code, st) = best.unwrap();
            total_err += err;
            let base = ci * 8;
            for ry in 0..8 {
                let mut v = 0u8;
                for k in 0..4 {
                    v = (v << 2) | code[ry * 4 + k];
                }
                bitmap[base + ry] = v;
            }
            screen[ci] = ((st.0 as u8) << 4) | st.1 as u8;
            colram[ci] = st.2 as u8;
        }
    }
    (bitmap, screen, colram, total_err / MC_NCELL as f64)
}

/// mc16.py render: 4x2 screen pixels per fat pixel, NEAREST scaled to (640, 400).
fn mc16_render(bitmap: &[u8], screen: &[u8], colram: &[u8], bg: usize, scale: usize) -> Img {
    let mut im = Img::new(MC_FW, MC_FH);
    for y in 0..MC_FH {
        for cx in 0..MC_CW {
            let b = bitmap[(y / 8) * MC_CW * 8 + cx * 8 + (y % 8)];
            let s = screen[(y / 8) * MC_CW + cx];
            let r = colram[(y / 8) * MC_CW + cx];
            let c = [bg as u8, s >> 4, s & 15, r];
            for k in 0..4 {
                let code = (b >> (6 - 2 * k)) & 3;
                let col = PAL[c[code as usize] as usize];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let xx = cx * 4 + k;
                        let yy = y;
                        // 4x2 block per fat pixel: fill 2x? keep 1x1 here, scale later
                        let _ = (dy, dx, xx, yy);
                    }
                }
                im.set(cx * 4 + k, y, col);
            }
        }
    }
    // PIL: im.resize((FW*scale, FH*(scale//2)), NEAREST) -> each fat pixel is
    // scale wide and scale//2 tall
    scale_nearest(&im, scale, scale / 2)
}

// ------------------------------------------------------------ CLI commands

fn parse_i32(s: &str, what: &str) -> Result<i32, String> {
    s.parse::<i32>().map_err(|_| format!("{}: not a number: {}", what, s))
}

/// `vera64 pack art OUTDIR IMG.png ...` / `vera64 pack art --only-preview SRC OUT.png`
pub fn cmd_art(args: &[String]) -> Result<(), String> {
    cmd_art_log(args, &mut |l| println!("{}", l))
}

/// `cmd_art` with its report lines sent to `log` (the debug server and MCP).
pub fn cmd_art_log(args: &[String], log: &mut dyn FnMut(String)) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: vera64 pack art OUTDIR IMG.png ...".into());
    }
    if args[0] == "--only-preview" {
        if args.len() < 3 {
            return Err("usage: vera64 pack art --only-preview SRC.png OUT.png".into());
        }
        return art_only_preview(&args[1], &args[2]);
    }
    let mut cap: usize = 80;
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--cap" && i + 1 < args.len() {
            cap = parse_i32(&args[i + 1], "--cap")? as usize;
            i += 2;
        } else {
            pos.push(args[i].clone());
            i += 1;
        }
    }
    if pos.len() < 2 {
        return Err("usage: vera64 pack art OUTDIR IMG.png ...".into());
    }
    art_build(&pos[0], &pos[1..], cap, log)
}

/// `vera64 pack plate SRC.png OUT.bin [--preview OUT.png] [--bg N]`
pub fn cmd_plate(args: &[String]) -> Result<(), String> {
    cmd_plate_log(args, &mut |l| println!("{}", l))
}

/// `cmd_plate` with its report lines sent to `log`.
pub fn cmd_plate_log(args: &[String], log: &mut dyn FnMut(String)) -> Result<(), String> {
    let (src, out, prev, bg) = plate_args(args, "plate")?;
    let t = McTables::new();
    let fat = mc16_load_fat(&src, bg)?;
    let (bm, scr, col, err) = mc16_convert(&t, &fat, bg);
    let mut data = Vec::with_capacity(10001);
    data.push(bg as u8);
    data.extend_from_slice(&bm);
    data.extend_from_slice(&scr);
    data.extend_from_slice(&col);
    fs::write(&out, &data).map_err(|e| format!("{}: {}", out, e))?;
    log(format!("wrote {} {} bytes, bg {}, mean cell err {:.1}", out, 10000, bg, err));
    if let Some(p) = prev {
        save_png(&p, &mc16_render(&bm, &scr, &col, bg, 4))?;
        log(format!("preview {}", p));
    }
    Ok(())
}

/// `vera64 pack screen SRC.png OUT.prg [--preview OUT.png] [--bg N]`
pub fn cmd_screen(args: &[String]) -> Result<(), String> {
    cmd_screen_log(args, &mut |l| println!("{}", l))
}

/// `cmd_screen` with its report lines sent to `log`.
pub fn cmd_screen_log(args: &[String], log: &mut dyn FnMut(String)) -> Result<(), String> {
    let (src, out, prev, bg) = plate_args(args, "screen")?;
    let t = McTables::new();
    let fat = mc16_load_fat(&src, bg)?;
    let (bm, scr, col, err) = mc16_convert(&t, &fat, bg);
    if bg != 0 {
        return Err(format!("{}: background ${:02x}, BOOT sets $D021 = 0", src, bg));
    }
    let mut data = Vec::with_capacity(10002);
    data.extend_from_slice(&[0x00, 0xA0]);
    data.extend_from_slice(&bm);
    data.extend_from_slice(&scr);
    data.extend_from_slice(&col);
    fs::write(&out, &data).map_err(|e| format!("{}: {}", out, e))?;
    let name = Path::new(&src).file_name().and_then(|s| s.to_str()).unwrap_or(&src);
    log(format!("loading screen: {} -> {} ({} B) [multicolour, 16 colours]",
        name,
        out,
        data.len()
    ));
    log(format!("  bitmap $A000-$BF3F, screen $BF40-$C327 -> $8C00, colour RAM $C328-$C70F -> $D800, mean cell err {:.1}",
        err
    ));
    if let Some(p) = prev {
        save_png(&p, &mc16_render(&bm, &scr, &col, bg, 4))?;
        log(format!("  preview {}", p));
    }
    Ok(())
}

fn plate_args(args: &[String], cmd: &str) -> Result<(String, String, Option<String>, usize), String> {
    let mut pos: Vec<String> = Vec::new();
    let mut prev: Option<String> = None;
    let mut bg: i32 = 0;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--preview" if i + 1 < args.len() => {
                prev = Some(args[i + 1].clone());
                i += 2;
            }
            "--bg" if i + 1 < args.len() => {
                bg = parse_i32(&args[i + 1], "--bg")?;
                i += 2;
            }
            a if a.starts_with("--") => return Err(format!("unknown option {}", a)),
            a => {
                pos.push(a.to_string());
                i += 1;
            }
        }
    }
    if pos.len() != 2 {
        return Err(format!("usage: vera64 pack {} SRC.png OUT [--preview OUT.png] [--bg N]", cmd));
    }
    if !(0..16).contains(&bg) {
        return Err(format!("--bg {}: must be 0..15", bg));
    }
    Ok((pos[0].clone(), pos[1].clone(), prev, bg as usize))
}
