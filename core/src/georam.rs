//! GeoRAM / BBGRam: paged RAM in the expansion port (VICE c64/cart/georam.c).
//! 256 bytes of it show at $DE00-$DEFF; $DFFE (mirrored on even addresses
//! from $DF80) picks the page (0-63) in a 16 KB block and $DFFF (odd) the block.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

/// Sizes VICE offers (KB); the original GeoRAM is 512.
pub const SIZES: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct GeoRam {
    pub size_kb: u32,
    pub ram: Vec<u8>,
    pub page: u8,
    pub block: u8,
}

impl GeoRam {
    pub fn new(size_kb: u32) -> Result<GeoRam, String> {
        if !SIZES.contains(&size_kb) {
            return Err(format!("GeoRAM size {} KB: 64, 128, 256, 512, 1024, 2048 or 4096", size_kb));
        }
        // VICE georam_powerup: start $FF, invert every 2 bytes from offset 1,
        // pattern invert every 256 bytes
        let ram = (0..(size_kb as usize) << 10)
            .map(|i| {
                let j = if ((i + 1) / 2) & 1 == 1 { 0xff } else { 0x00 };
                let k = if (i / 0x100) & 1 == 1 { 0xff } else { 0x00 };
                0xff ^ j ^ k
            })
            .collect();
        Ok(GeoRam { size_kb, ram, page: 0, block: 0 })
    }

    /// georam_reset: back to page 0; the RAM keeps its contents.
    pub fn reset(&mut self) {
        self.page = 0;
        self.block = 0;
    }

    /// Where the window at $DE00 is in the RAM.
    pub fn offset(&self) -> usize {
        self.block as usize * 16384 + self.page as usize * 256
    }

    pub fn read(&self, addr: u16) -> u8 {
        self.ram[self.offset() + (addr & 0xff) as usize]
    }

    pub fn write(&mut self, addr: u16, v: u8) {
        let i = self.offset() + (addr & 0xff) as usize;
        self.ram[i] = v;
    }

    /// The write-only registers, $DF80-$DFFF.
    pub fn write_reg(&mut self, addr: u16, v: u8) {
        if addr & 1 == 1 {
            self.block = (v as u32 % (self.size_kb / 16)) as u8;
        } else {
            self.page = v & 63;
        }
    }
}
