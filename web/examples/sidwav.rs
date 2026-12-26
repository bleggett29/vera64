// Native run of the web ABI, to compare against the .wasm build. (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
use vera64_web::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::env::var("VERA64_ROMS").unwrap_or_else(|_| "roms".into());
    let r = |f: &str| std::fs::read(format!("{dir}/{f}")).unwrap();
    let (b, k, c, d) = (r("basic-901226-01.bin"), r("kernal-901227-03.bin"), r("chargen-901225-01.bin"), r("dos1541-325302-01_901229-05.bin"));
    v64_init(b.as_ptr(), b.len(), k.as_ptr(), k.len(), c.as_ptr(), c.len(), d.as_ptr(), d.len());
    for _ in 0..150 { v64_frame(); }
    let p = std::fs::read(&a[1]).unwrap();
    v64_load_prg(p.as_ptr(), p.len());
    v64_paste(b"RUN\r".as_ptr(), 4);
    let mut pcm: Vec<i16> = Vec::new();
    for _ in 0..400 { v64_frame(); let n = v64_audio_len(); pcm.extend_from_slice(unsafe { std::slice::from_raw_parts(v64_audio_ptr(), n) }); }
    let mut o = Vec::new();
    o.extend(b"RIFF"); o.extend((36 + pcm.len() as u32 * 2).to_le_bytes()); o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(1u16.to_le_bytes());
    o.extend(48000u32.to_le_bytes()); o.extend(96000u32.to_le_bytes()); o.extend(2u16.to_le_bytes()); o.extend(16u16.to_le_bytes());
    o.extend(b"data"); o.extend((pcm.len() as u32 * 2).to_le_bytes());
    for s in pcm { o.extend(s.to_le_bytes()); }
    std::fs::write(&a[2], o).unwrap();
}
