// Native run of the web ABI booting a disk, prints a hash per 100 frames. (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
use vera64_web::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::env::var("VERA64_ROMS").unwrap_or_else(|_| "roms".into());
    let r = |f: &str| std::fs::read(format!("{dir}/{f}")).unwrap();
    let (b, k, c, d) = (r("basic-901226-01.bin"), r("kernal-901227-03.bin"), r("chargen-901225-01.bin"), r("dos1541-325302-01_901229-05.bin"));
    v64_init(b.as_ptr(), b.len(), k.as_ptr(), k.len(), c.as_ptr(), c.len(), d.as_ptr(), d.len());
    for _ in 0..150 { v64_frame(); }
    let disk = std::fs::read(&a[1]).unwrap();
    v64_attach(disk.as_ptr(), disk.len());
    v64_paste(b"LOAD\"*\",8,1\r".as_ptr(), 12);
    let mut h: u64 = 1469598103934665603;
    for i in 0..3000 {
        if i == 400 { v64_paste(b"RUN\r".as_ptr(), 4); }
        v64_frame();
        let f = unsafe { std::slice::from_raw_parts(v64_frame_ptr(), 384 * 272) };
        for &x in f { h = (h ^ x as u64).wrapping_mul(1099511628211); }
        if i % 500 == 499 { println!("{} {:016x} pc={:04x} clk={}", i + 1, h, v64_pc(), v64_clk_lo()); }
    }
}
