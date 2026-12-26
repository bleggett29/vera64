//! Screenshots: the VIC-II frame (palette indices) to an RGB PNG.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use vera64_core::vic::SCREEN_W;
use vera64_core::C64;

/// Pepto's PAL palette.
pub const PALETTE: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0xff, 0xff, 0xff],
    [0x68, 0x37, 0x2b],
    [0x70, 0xa4, 0xb2],
    [0x6f, 0x3d, 0x86],
    [0x58, 0x8d, 0x43],
    [0x35, 0x28, 0x79],
    [0xb8, 0xc7, 0x6f],
    [0x6f, 0x4f, 0x25],
    [0x43, 0x39, 0x00],
    [0x9a, 0x67, 0x59],
    [0x44, 0x44, 0x44],
    [0x6c, 0x6c, 0x6c],
    [0x9a, 0xd2, 0x84],
    [0x6c, 0x5e, 0xb5],
    [0x95, 0x95, 0x95],
];

pub fn save_png(m: &C64, path: &str) -> std::io::Result<()> {
    std::fs::write(path, png_bytes(m, 1)?)
}

/// The current frame as PNG bytes, each pixel `scale`×`scale`.
pub fn png_bytes(m: &C64, scale: usize) -> std::io::Result<Vec<u8>> {
    let scale = scale.clamp(1, 4);
    let screen_h = m.sys.vic.screen_h();
    let mut out = Vec::new();
    {
        let w = std::io::BufWriter::new(&mut out);
        let mut enc = png::Encoder::new(w, (SCREEN_W * scale) as u32, (screen_h * scale) as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(std::io::Error::other)?;
        let mut data = Vec::with_capacity(SCREEN_W * screen_h * 3 * scale * scale);
        for y in 0..screen_h {
            let row = &m.sys.vic.frame[y * SCREEN_W..(y + 1) * SCREEN_W];
            let mut line = Vec::with_capacity(SCREEN_W * 3 * scale);
            for &c in row {
                for _ in 0..scale {
                    line.extend_from_slice(&PALETTE[(c & 15) as usize]);
                }
            }
            for _ in 0..scale {
                data.extend_from_slice(&line);
            }
        }
        wr.write_image_data(&data).map_err(std::io::Error::other)?;
    }
    Ok(out)
}
