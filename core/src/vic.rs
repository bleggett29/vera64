//! MOS VIC-II, one call per system cycle: 6569 / 8565 (PAL), 6567R8 / 8562
//! and 6567R56A (NTSC), each from VICE's own cycle table (vic_tables.rs).
//!
//! The cycle logic (raster counter, bad lines, BA, VC/RC, sprite DMA,
//! raster IRQ, border flip-flops) is a port of VICE's viciisc
//! (vicii-cycle.c and the cycle tables in vicii-chip-model.c).
//! The pixel output is a port of VICE's per-pixel pipeline (vicii-draw-cycle.c).
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE (viciisc), Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

pub const FIRST_DMA_LINE: u16 = 0x30;
pub const LAST_DMA_LINE: u16 = 0xf7;
pub const ROW25_START: u16 = 0x33;
pub const ROW25_STOP: u16 = 0xfb;
pub const ROW24_START: u16 = 0x37;
pub const ROW24_STOP: u16 = 0xf7;

/// Visible canvas width (VICE's normal borders, PAL and NTSC).
pub const SCREEN_W: usize = 384;
/// PAL canvas height and first line; NTSC canvases are 247 lines (see `VicModel::canvas`).
pub const SCREEN_H: usize = 272;
pub const FIRST_LINE: u16 = 16;

// per-cycle flags
const F_FETCH_BA: u32 = 1 << 0;
const F_FETCH_C: u32 = 1 << 1;
const F_FETCH_G: u32 = 1 << 2;
const F_REFRESH: u32 = 1 << 3;
const F_SPR_PTR: u32 = 1 << 4; // phi1 sprite pointer, phi2 dma0
const F_SPR_DMA1: u32 = 1 << 5; // phi1 dma1, phi2 dma2
const F_UPDATE_VC: u32 = 1 << 6;
const F_UPDATE_RC: u32 = 1 << 7;
const F_UPDATE_MCBASE: u32 = 1 << 8;
const F_CHK_SPR_DMA: u32 = 1 << 9;
const F_CHK_SPR_EXP: u32 = 1 << 10;
const F_CHK_SPR_DISP: u32 = 1 << 11;
const F_CHK_SPR_CRUNCH: u32 = 1 << 12;
const F_BRD_L0: u32 = 1 << 13; // left border end, CSEL=0
const F_BRD_L1: u32 = 1 << 14; // left border end, CSEL=1
const F_BRD_R0: u32 = 1 << 15; // right border start, CSEL=0
const F_BRD_R1: u32 = 1 << 16; // right border start, CSEL=1
const SPR_NUM_SHIFT: u32 = 20; // 3 bits
const SPR_BA_SHIFT: u32 = 24; // 8 bits

/// Build the per-cycle flags and phi1 xpos from one of VICE's cycle tables
/// (vicii_chip_model_set). Index = VICE raster_cycle (cycle number - 1).
fn build_cycle_table(tab: &[[u16; 6]]) -> (Vec<u32>, Vec<u16>) {
    let n = tab.len() / 2;
    let mut t = vec![0u32; n];
    let mut xp = vec![0u16; n];
    for c in 0..n {
        let (p1, p2) = (&tab[2 * c], &tab[2 * c + 1]);
        let cycle = (p1[0] & 0x7f) as usize;
        let mut f = 0u32;
        f |= ((p1[4] & 0xff) as u32) << SPR_BA_SHIFT;
        if p1[4] & 0x100 != 0 {
            f |= F_FETCH_BA;
        }
        let num = (p1[3] & 7) as u32;
        match p1[3] & 0xf00 {
            0x100 => f |= F_SPR_PTR | num << SPR_NUM_SHIFT,
            0x300 => f |= F_SPR_DMA1 | num << SPR_NUM_SHIFT,
            0x500 => f |= F_REFRESH,
            0x600 => f |= F_FETCH_G,
            _ => {}
        }
        if p2[3] & 0xf00 == 0x700 {
            f |= F_FETCH_C;
        }
        let fl = p1[5] | p2[5];
        for (bit, flag) in [
            (0x001, F_UPDATE_MCBASE), (0x002, F_CHK_SPR_EXP), (0x004, F_CHK_SPR_DMA), (0x008, F_CHK_SPR_DISP),
            (0x010, F_CHK_SPR_CRUNCH), (0x020, F_BRD_L1), (0x040, F_BRD_L0), (0x080, F_BRD_R0), (0x100, F_BRD_R1),
            (0x200, F_UPDATE_VC), (0x400, F_UPDATE_RC),
        ] {
            if fl & bit != 0 {
                f |= flag;
            }
        }
        t[cycle - 1] = f;
        xp[cycle - 1] = p1[1] & !7;
    }
    (t, xp)
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Sprite {
    pub mc: u8,
    pub mcbase: u8,
    pub exp_flop: bool,
    pub pointer: u8,
    /// 24 bits of DMA data (first byte in bits 23-16).
    pub data: u32,
    /// X position (9 bits) from $D000-$D00F/$D010.
    pub x: u16,
}

/// What the VIC can see of memory.
pub struct VicMem<'a> {
    pub ram: &'a [u8; 0x10000],
    pub chargen: &'a [u8; 0x1000],
    pub color: &'a [u8; 0x400],
    /// Bank number 0-3 (bank * $4000).
    pub bank: u16,
    /// CPU program counter (the bus value during a 3-cycle BA prefetch).
    pub cpu_pc: u16,
    /// Ultimax cartridge: the VIC-II sees ROMH ($1000-$1FFF of it) where A12 and A13 are set, and no character ROM
    pub ultimax_romh: Option<&'a [u8]>,
    /// the same for phi2 fetches (screen matrix, sprite data): VICE's
    /// ultimax_phi2, which freezer cartridges set apart from phi1
    pub ultimax_romh_phi2: Option<&'a [u8]>,
}

impl VicMem<'_> {
    #[inline]
    fn read(&self, addr14: u16) -> u8 {
        let a = addr14 & 0x3fff;
        if let Some(r) = self.ultimax_romh {
            if a & 0x3000 == 0x3000 {
                return r[0x1000 | (a & 0x0fff) as usize];
            }
            return self.ram[(self.bank << 14 | a) as usize];
        }
        if (self.bank & 1) == 0 && (a & 0x3000) == 0x1000 {
            self.chargen[(a & 0x0fff) as usize]
        } else {
            self.ram[(self.bank << 14 | a) as usize]
        }
    }
    /// A phi2 fetch (c-access, sprite data).
    #[inline]
    fn read2(&self, addr14: u16) -> u8 {
        let a = addr14 & 0x3fff;
        if let Some(r) = self.ultimax_romh_phi2 {
            if a & 0x3000 == 0x3000 {
                return r[0x1000 | (a & 0x0fff) as usize];
            }
            return self.ram[(self.bank << 14 | a) as usize];
        }
        if (self.bank & 1) == 0 && (a & 0x3000) == 0x1000 {
            self.chargen[(a & 0x0fff) as usize]
        } else {
            self.ram[(self.bank << 14 | a) as usize]
        }
    }
    #[inline]
    fn is_char_rom(&self, addr14: u16) -> bool {
        self.ultimax_romh.is_none() && (self.bank & 1) == 0 && (addr14 & 0x3000) == 0x1000
    }
}

// pixel colour codes (vicii-draw-cycle.c)
const COL_NONE: u8 = 0x10;
const COL_VBUF_L: u8 = 0x11;
const COL_VBUF_H: u8 = 0x12;
const COL_CBUF: u8 = 0x13;
const COL_CBUF_MC: u8 = 0x14;
const COL_D02X_EXT: u8 = 0x15;
const COL_D020: u8 = 0x20;
const COL_D021: u8 = 0x21;
const COL_D022: u8 = 0x22;
const COL_D023: u8 = 0x23;
const COL_D025: u8 = 0x25;
const COL_D026: u8 = 0x26;
const COL_D027: u8 = 0x27;

#[rustfmt::skip]
const COLORS: [u8; 32] = [
    COL_D021, COL_D021, COL_CBUF, COL_CBUF,
    COL_D021, COL_D022, COL_D023, COL_CBUF_MC,
    COL_VBUF_L, COL_VBUF_L, COL_VBUF_H, COL_VBUF_H,
    COL_D021, COL_VBUF_H, COL_VBUF_L, COL_CBUF,
    COL_D02X_EXT, COL_D02X_EXT, COL_CBUF, COL_CBUF,
    COL_NONE, COL_NONE, COL_NONE, COL_NONE,
    COL_NONE, COL_NONE, COL_NONE, COL_NONE,
    COL_NONE, COL_NONE, COL_NONE, COL_NONE,
];

pub const DRAW_BUFFER_SIZE: usize = 65 * 8;
/// dbuf offset of canvas x = 0 (VICE: 17*8 - left border width 32).
const DBUF_OFFSET: usize = 17 * 8 - 32;

/// The per-pixel output pipeline (port of vicii-draw-cycle.c, 6569 path).
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Draw {
    gbuf_pipe0: u8,
    cbuf_pipe0: u8,
    vbuf_pipe0: u8,
    gbuf_pipe1: u8,
    cbuf_pipe1: u8,
    vbuf_pipe1: u8,
    xscroll_pipe: u8,
    vmode11_pipe: u8,
    vmode16_pipe: u8,
    vmode16_pipe2: u8,
    gbuf_reg: u8,
    gbuf_mc_flop: bool,
    gbuf_pixel_reg: u8,
    cbuf_reg: u8,
    vbuf_reg: u8,
    dmli: usize,
    sprite_x_pipe: [u16; 8],
    sprite_pri_bits: u8,
    sprite_mc_bits: u8,
    sprite_expx_bits: u8,
    sprite_pending_bits: u8,
    sprite_active_bits: u8,
    sprite_halt_bits: u8,
    sbuf_reg: [u32; 8],
    sbuf_pixel_reg: [u8; 8],
    sbuf_expx_flops: u8,
    sbuf_mc_flops: u8,
    border_state: bool,
    render_buffer: [u8; 8],
    pri_buffer: [u8; 8],
    pixel_buffer: [u8; 8],
    #[serde(with = "serde_big_array::BigArray")]
    cregs: [u8; 0x2f],
    last_color_reg: u8,
    last_color_value: u8,
    /// Raster cycle index whose flags are being drawn (one cycle behind).
    pipe_cycle: usize,
    pipe_flags: u32,
}

impl Draw {
    fn new() -> Self {
        let mut cregs = [0u8; 0x2f];
        for (i, c) in cregs.iter_mut().enumerate().take(16) {
            *c = i as u8;
        }
        Draw {
            gbuf_pipe0: 0,
            cbuf_pipe0: 0,
            vbuf_pipe0: 0,
            gbuf_pipe1: 0,
            cbuf_pipe1: 0,
            vbuf_pipe1: 0,
            xscroll_pipe: 0,
            vmode11_pipe: 0,
            vmode16_pipe: 0,
            vmode16_pipe2: 0,
            gbuf_reg: 0,
            gbuf_mc_flop: false,
            gbuf_pixel_reg: 0,
            cbuf_reg: 0,
            vbuf_reg: 0,
            dmli: 0,
            sprite_x_pipe: [0; 8],
            sprite_pri_bits: 0,
            sprite_mc_bits: 0,
            sprite_expx_bits: 0,
            sprite_pending_bits: 0,
            sprite_active_bits: 0,
            sprite_halt_bits: 0,
            sbuf_reg: [0; 8],
            sbuf_pixel_reg: [0; 8],
            sbuf_expx_flops: 0,
            sbuf_mc_flops: 0,
            border_state: false,
            render_buffer: [0; 8],
            pri_buffer: [0; 8],
            pixel_buffer: [0; 8],
            cregs,
            last_color_reg: 0xff,
            last_color_value: 0,
            pipe_cycle: 0,
            pipe_flags: 0,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VicModel {
    /// Original PAL VIC-II (breadbin C64): colour latency, no grey dots.
    Mos6569,
    /// Later PAL VIC-II (C64C, VICE's default): grey dots on colour changes.
    Mos8565,
    /// NTSC VIC-II (breadbin C64): 65 cycles, 263 lines, colour latency.
    Mos6567R8,
    /// Later NTSC VIC-II (C64C): 65 cycles, 263 lines, grey dots.
    Mos8562,
    /// First NTSC VIC-II: 64 cycles, 262 lines.
    Mos6567R56A,
    /// PAL-N VIC-II (the Drean C64, Argentina): 65 cycles, 312 lines, colour latency.
    Mos6572,
}

impl VicModel {
    pub fn name(self) -> &'static str {
        match self {
            VicModel::Mos6569 => "6569",
            VicModel::Mos8565 => "8565",
            VicModel::Mos6567R8 => "6567R8",
            VicModel::Mos8562 => "8562",
            VicModel::Mos6567R56A => "6567R56A",
            VicModel::Mos6572 => "6572",
        }
    }
    pub fn ntsc(self) -> bool {
        !matches!(self, VicModel::Mos6569 | VicModel::Mos8565 | VicModel::Mos6572)
    }
    pub fn cycles_per_line(self) -> usize {
        match self {
            VicModel::Mos6569 | VicModel::Mos8565 => 63,
            VicModel::Mos6567R56A => 64,
            _ => 65,
        }
    }
    pub fn lines(self) -> u16 {
        match self {
            VicModel::Mos6569 | VicModel::Mos8565 | VicModel::Mos6572 => 312,
            VicModel::Mos6567R56A => 262,
            _ => 263,
        }
    }
    pub fn color_latency(self) -> bool {
        matches!(self, VicModel::Mos6569 | VicModel::Mos6567R8 | VicModel::Mos6567R56A | VicModel::Mos6572)
    }
    /// CPU clock in Hz (VICE's C64_*_CYCLES_PER_SEC).
    pub fn clock(self) -> u32 {
        match self {
            VicModel::Mos6572 => 1_023_440,
            _ if self.ntsc() => 1_022_730,
            _ => 985_248,
        }
    }
    /// Mains frequency driving the CIA TOD clocks.
    pub fn power_freq(self) -> u32 {
        if self.ntsc() { 60 } else { 50 }
    }
    pub fn cycles_per_frame(self) -> u64 {
        self.cycles_per_line() as u64 * self.lines() as u64
    }
    pub fn fps(self) -> f64 {
        self.clock() as f64 / self.cycles_per_frame() as f64
    }
    /// First raster line of the canvas and its height (VICE's normal borders).
    /// NTSC shows lines 28..lines-1 and then 0..11 of the next frame below them.
    pub fn canvas(self) -> (u16, usize) {
        if self.ntsc() { (0x1c, 0x112 - 0x1c + 1) } else { (FIRST_LINE, SCREEN_H) }
    }
    fn table(self) -> &'static [[u16; 6]] {
        match self {
            VicModel::Mos6569 | VicModel::Mos8565 => &crate::vic_tables::CYCLE_TAB_PAL,
            VicModel::Mos6567R56A => &crate::vic_tables::CYCLE_TAB_NTSC_OLD,
            _ => &crate::vic_tables::CYCLE_TAB_NTSC,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Vic {
    pub model: VicModel,
    #[serde(with = "serde_big_array::BigArray")]
    pub regs: [u8; 0x40],
    pub raster_line: u16,
    /// VICE raster_cycle: 0..cycles_per_line-1 (cycle number - 1).
    pub raster_cycle: usize,
    cycle_flags: u32,
    table: Vec<u32>,
    /// phi1 xpos of each cycle, floored to 8 (cycle_get_xpos).
    xpos: Vec<u16>,
    cpl: usize,
    lines: u16,
    /// the light pen (VICE vicii-lightpen.c): input held low, latched this frame,
    /// latched position, when a pending trigger fires, sub-cycle x bits
    lp_state: bool,
    lp_triggered: bool,
    lp_x: u8,
    lp_y: u8,
    pub lp_trigger_clk: u64,
    lp_extra: u8,
    first_line: u16,
    screen_h: usize,
    /// The canvas is complete after this raster line (VICE's vsync point).
    vsync_line: u16,
    start_of_frame: bool,
    /// Set at the end of the last raster line (VICE's vsync point).
    pub vsync: bool,
    allow_bad_lines: bool,
    pub bad_line: bool,
    idle_state: bool,
    ysmooth: u8,
    vc: u16,
    vcbase: u16,
    rc: u8,
    vmli: usize,
    #[serde(with = "serde_big_array::BigArray")]
    vbuf: [u8; 40],
    #[serde(with = "serde_big_array::BigArray")]
    cbuf: [u8; 40],
    gbuf: u8,
    pub sprite_dma: u8,
    sprite_display_bits: u8,
    pub sprites: [Sprite; 8],
    pub irq_status: u8,
    pub raster_irq_line: u16,
    raster_irq_triggered: bool,
    vborder: bool,
    set_vborder: bool,
    main_border: bool,
    reg11_delay: u8,
    pub last_read_phi1: u8,
    last_bus_phi2: u8,
    pub ba_low: bool,
    prefetch_cycles: u8,
    refresh_counter: u8,
    pub sprite_sprite_coll: u8,
    pub sprite_bg_coll: u8,
    clear_collisions: u8,
    last_color_reg: u8,
    last_color_value: u8,
    draw: Box<Draw>,
    #[serde(with = "crate::snap::boxbytes")]
    dbuf: Box<[u8; DRAW_BUFFER_SIZE]>,
    dbuf_offset: usize,
    // output
    pub frame: Vec<u8>,
    pub frame_count: u64,
}

impl Default for Vic {
    fn default() -> Self {
        Self::new()
    }
}

impl Vic {
    pub fn new() -> Self {
        let mut v = Vic {
            model: VicModel::Mos8565,
            regs: [0; 0x40],
            raster_line: 0,
            raster_cycle: 0,
            cycle_flags: 0,
            table: Vec::new(),
            xpos: Vec::new(),
            cpl: 0,
            lines: 0,
            lp_state: false,
            lp_triggered: false,
            lp_x: 0,
            lp_y: 0,
            lp_trigger_clk: u64::MAX,
            lp_extra: 0,
            first_line: 0,
            screen_h: 0,
            start_of_frame: false,
            vsync: false,
            allow_bad_lines: false,
            bad_line: false,
            idle_state: true,
            ysmooth: 0,
            vc: 0,
            vcbase: 0,
            rc: 0,
            vmli: 0,
            vbuf: [0; 40],
            cbuf: [0; 40],
            gbuf: 0,
            sprite_dma: 0,
            sprite_display_bits: 0,
            sprites: Default::default(),
            irq_status: 0,
            raster_irq_line: 0,
            raster_irq_triggered: false,
            vborder: true,
            set_vborder: true,
            main_border: true,
            reg11_delay: 0,
            last_read_phi1: 0,
            last_bus_phi2: 0xff,
            ba_low: false,
            prefetch_cycles: 0,
            refresh_counter: 0xff,
            sprite_sprite_coll: 0,
            sprite_bg_coll: 0,
            clear_collisions: 0,
            last_color_reg: 0xff,
            last_color_value: 0,
            draw: Box::new(Draw::new()),
            dbuf: Box::new([0; DRAW_BUFFER_SIZE]),
            dbuf_offset: 0,
            frame: Vec::new(),
            frame_count: 0,
            vsync_line: 0,
        };
        v.set_model(VicModel::Mos8565);
        v.reset();
        v
    }

    /// Switch the chip (its cycle table, line count and canvas). Normally followed by a reset.
    pub fn set_model(&mut self, model: VicModel) {
        self.model = model;
        let (t, x) = build_cycle_table(model.table());
        self.table = t;
        self.xpos = x;
        self.cpl = model.cycles_per_line();
        self.lines = model.lines();
        let (first, h) = model.canvas();
        self.first_line = first;
        self.screen_h = h;
        self.vsync_line = if first as usize + h > self.lines as usize { (first as usize + h - 1 - self.lines as usize) as u16 } else { self.lines - 1 };
        self.frame = vec![0; SCREEN_W * h];
        if self.raster_cycle >= self.cpl {
            self.raster_cycle = 0;
        }
        if self.raster_line >= self.lines {
            self.raster_line = 0;
        }
    }

    pub fn cycles_per_line(&self) -> usize {
        self.cpl
    }
    pub fn lines(&self) -> u16 {
        self.lines
    }
    /// Canvas height in pixels (`frame` is SCREEN_W x this).
    pub fn screen_h(&self) -> usize {
        self.screen_h
    }

    /// Canvas row of a raster line, if it is shown.
    fn canvas_row(&self, line: u16) -> Option<usize> {
        let r = if line >= self.first_line { (line - self.first_line) as usize } else { (line + self.lines - self.first_line) as usize };
        (r < self.screen_h).then_some(r)
    }

    pub fn reset(&mut self) {
        self.raster_line = 0;
        self.raster_cycle = 0;
        self.cycle_flags = 0;
        self.start_of_frame = false;
        self.raster_irq_triggered = false;
        self.regs[0x1a] = 0;
        self.vborder = true;
        self.set_vborder = true;
        self.main_border = true;
    }

    #[inline]
    fn color_latency(&self) -> bool {
        self.model.color_latency()
    }

    /// IRQ output (true = asserting).
    pub fn irq_out(&self) -> bool {
        self.irq_status & 0x80 != 0
    }

    fn set_irq_line(&mut self) {
        if self.irq_status & self.regs[0x1a] & 0x0f != 0 {
            self.irq_status |= 0x80;
        } else {
            self.irq_status &= 0x7f;
        }
    }

    fn update_raster_irq_line(&mut self) {
        self.raster_irq_line = self.regs[0x12] as u16 | ((self.regs[0x11] & 0x80) as u16) << 1;
    }

    // --- fetches (vicii-fetch.c, 6569 / colour latency path) -------------------

    fn g_fetch_addr(&self, mode: u8) -> u16 {
        let mut a = if mode & 0x20 != 0 {
            (self.vc << 3) | self.rc as u16 | ((self.regs[0x18] & 0x08) as u16) << 10
        } else {
            ((self.vbuf[self.vmli.min(39)] as u16) << 3) | self.rc as u16 | ((self.regs[0x18] & 0x0e) as u16) << 10
        };
        if mode & 0x40 != 0 {
            a &= 0x39ff;
        }
        a
    }

    fn fetch_graphics(&mut self, m: &VicMem) -> u8 {
        let cur = self.regs[0x11];
        let mut addr;
        if !self.color_latency() {
            addr = self.g_fetch_addr(self.reg11_delay);
        } else {
            addr = self.g_fetch_addr(cur | (self.reg11_delay & 0x20));
        }
        if self.color_latency() && (cur ^ self.reg11_delay) & 0x20 != 0 {
            // 6569: RAM -> char ROM switch keeps the low byte of the old address
            let from = self.g_fetch_addr(self.reg11_delay);
            let to = self.g_fetch_addr(cur);
            if !m.is_char_rom(from) && m.is_char_rom(to) {
                addr = (from & 0xff) | (to & 0x3f00);
            }
        }
        let d = m.read(addr);
        self.gbuf = d;
        self.vmli += 1;
        self.vc = (self.vc + 1) & 0x3ff;
        d
    }

    fn fetch_idle_gfx(&mut self, m: &VicMem) -> u8 {
        let r11 = if self.color_latency() { self.regs[0x11] } else { self.reg11_delay };
        let d = if r11 & 0x40 != 0 { m.read(0x39ff) } else { m.read(0x3fff) };
        self.gbuf = d;
        d
    }

    fn fetch_matrix(&mut self, m: &VicMem) {
        if self.vmli >= 40 {
            return;
        }
        if self.prefetch_cycles != 0 {
            self.vbuf[self.vmli] = 0xff;
            self.cbuf[self.vmli] = m.ram[m.cpu_pc as usize] & 0x0f;
        } else {
            let base = ((self.regs[0x18] & 0xf0) as u16) << 6;
            self.vbuf[self.vmli] = m.read2(base + self.vc);
            self.cbuf[self.vmli] = m.color[self.vc as usize & 0x3ff] & 0x0f;
        }
    }

    fn sprite_dma_phi2(&mut self, s: usize, m: &VicMem, first: bool) {
        let mut d = self.last_bus_phi2;
        if self.sprite_dma & (1 << s) != 0 {
            let sp = &self.sprites[s];
            if self.prefetch_cycles == 0 {
                d = m.read2(((sp.pointer as u16) << 6) + sp.mc as u16);
            }
            let sp = &mut self.sprites[s];
            sp.mc = (sp.mc + 1) & 0x3f;
        }
        let sp = &mut self.sprites[s];
        if first {
            sp.data = (sp.data & 0x00ffff) | (d as u32) << 16;
        } else {
            sp.data = (sp.data & 0xffff00) | d as u32;
        }
    }

    fn phi1_fetch(&mut self, m: &VicMem) -> u8 {
        let f = self.cycle_flags;
        if f & F_FETCH_G != 0 {
            if !self.idle_state {
                return self.fetch_graphics(m);
            }
            return self.fetch_idle_gfx(m);
        }
        let s = ((f >> SPR_NUM_SHIFT) & 7) as usize;
        if f & F_SPR_PTR != 0 {
            let base = ((self.regs[0x18] & 0xf0) as u16) << 6;
            let p = m.read(base + 0x3f8 + s as u16);
            self.sprites[s].pointer = p;
            return p;
        }
        if f & F_SPR_DMA1 != 0 {
            let d = if self.sprite_dma & (1 << s) != 0 {
                let sp = &self.sprites[s];
                let d = m.read(((sp.pointer as u16) << 6) + sp.mc as u16);
                let sp = &mut self.sprites[s];
                sp.mc = (sp.mc + 1) & 0x3f;
                d
            } else {
                m.read(0x3fff)
            };
            let sp = &mut self.sprites[s];
            sp.data = (sp.data & 0xff00ff) | (d as u32) << 8;
            return d;
        }
        if f & F_REFRESH != 0 {
            let d = m.read(0x3f00 + self.refresh_counter as u16);
            self.refresh_counter = self.refresh_counter.wrapping_sub(1);
            return d;
        }
        m.read(0x3fff)
    }

    fn phi2_sprite_fetch(&mut self, m: &VicMem) {
        let f = self.cycle_flags;
        let s = ((f >> SPR_NUM_SHIFT) & 7) as usize;
        if f & F_SPR_PTR != 0 {
            self.sprite_dma_phi2(s, m, true);
        }
        if f & F_SPR_DMA1 != 0 {
            self.sprite_dma_phi2(s, m, false);
        }
    }

    // --- sprite logic --------------------------------------------------------

    fn check_sprite_dma(&mut self) {
        let en = self.regs[0x15];
        for i in 0..8 {
            let b = 1u8 << i;
            let y = self.regs[i * 2 + 1];
            if en & b != 0 && y == self.raster_line as u8 && self.sprite_dma & b == 0 {
                self.sprite_dma |= b;
                self.sprites[i].mcbase = 0;
                self.sprites[i].exp_flop = true;
            }
        }
    }
    fn check_exp(&mut self) {
        let yexp = self.regs[0x17];
        for i in 0..8 {
            let b = 1u8 << i;
            if self.sprite_dma & b != 0 && yexp & b != 0 {
                self.sprites[i].exp_flop = !self.sprites[i].exp_flop;
            }
        }
    }
    fn check_sprite_display(&mut self) {
        let en = self.regs[0x15];
        for i in 0..8 {
            let b = 1u8 << i;
            let y = self.regs[i * 2 + 1];
            self.sprites[i].mc = self.sprites[i].mcbase;
            if self.sprite_dma & b != 0 {
                if en & b != 0 && y == self.raster_line as u8 {
                    self.sprite_display_bits |= b;
                }
            } else {
                self.sprite_display_bits &= !b;
            }
        }
    }
    fn mcbase_update(&mut self) {
        for i in 0..8 {
            if self.sprites[i].exp_flop {
                self.sprites[i].mcbase = self.sprites[i].mc;
                if self.sprites[i].mcbase == 63 {
                    self.sprite_dma &= !(1 << i);
                }
            }
        }
    }

    // --- border ----------------------------------------------------------------

    fn check_vborder_top(&mut self, line: u16) {
        let rsel = self.regs[0x11] & 0x08 != 0;
        let start = if rsel { ROW25_START } else { ROW24_START };
        if line == start && self.regs[0x11] & 0x10 != 0 {
            self.vborder = false;
            self.set_vborder = false;
        }
    }
    fn check_vborder_bottom(&mut self, line: u16) {
        let rsel = self.regs[0x11] & 0x08 != 0;
        let stop = if rsel { ROW25_STOP } else { ROW24_STOP };
        if line == stop {
            self.set_vborder = true;
        }
    }
    fn check_hborder(&mut self) {
        let csel = self.regs[0x16] & 0x08 != 0;
        let f = self.cycle_flags;
        if (csel && f & F_BRD_L1 != 0) || (!csel && f & F_BRD_L0 != 0) {
            let l = self.raster_line;
            self.check_vborder_bottom(l);
            self.vborder = self.set_vborder;
            if !self.vborder {
                self.main_border = false;
            }
        }
        if (csel && f & F_BRD_R1 != 0) || (!csel && f & F_BRD_R0 != 0) {
            self.main_border = true;
        }
    }

    // --- pixel pipeline (vicii-draw-cycle.c) -------------------------------------

    #[inline(always)]
    fn draw_graphics(&mut self, i: usize) {
        Self::draw_graphics_px(&mut self.draw, i);
    }

    #[inline(always)]
    fn draw_graphics_px(d: &mut Draw, i: usize) {
        if i as u8 == d.xscroll_pipe {
            d.vbuf_reg = d.vbuf_pipe1;
            d.cbuf_reg = d.cbuf_pipe1;
            d.gbuf_reg = d.gbuf_pipe1;
            d.gbuf_mc_flop = true;
        }
        if d.vmode16_pipe2 != 0 {
            if d.vmode11_pipe & 0x08 != 0 || d.cbuf_reg & 0x08 != 0 {
                if d.gbuf_mc_flop {
                    d.gbuf_pixel_reg = d.gbuf_reg >> 6;
                }
            } else {
                d.gbuf_pixel_reg = if d.gbuf_reg & 0x80 != 0 { 3 } else { 0 };
            }
        } else if d.vmode11_pipe & 0x08 != 0 || d.cbuf_reg & 0x08 != 0 {
            d.gbuf_pixel_reg = if d.gbuf_reg & 0x80 != 0 { 2 } else { 0 };
        } else {
            d.gbuf_pixel_reg = if d.gbuf_reg & 0x80 != 0 { 3 } else { 0 };
        }
        let px = d.gbuf_pixel_reg;
        d.gbuf_reg <<= 1;
        d.gbuf_mc_flop = !d.gbuf_mc_flop;
        let vmode = d.vmode11_pipe | d.vmode16_pipe;
        let pri = px & 2;
        let mut cc = COLORS[(vmode | px) as usize & 31];
        cc = match cc {
            COL_NONE => 0,
            COL_VBUF_L => d.vbuf_reg & 0x0f,
            COL_VBUF_H => d.vbuf_reg >> 4,
            COL_CBUF => d.cbuf_reg,
            COL_CBUF_MC => d.cbuf_reg & 0x07,
            COL_D02X_EXT => COL_D021 + (d.vbuf_reg >> 6),
            c => c,
        };
        d.render_buffer[i] = cc;
        d.pri_buffer[i] = pri;
    }

    fn draw_graphics8(&mut self) {
        let vis_en = self.draw.pipe_flags & F_FETCH_C != 0;
        for i in 0..4 {
            self.draw_graphics(i);
        }
        let lat = self.color_latency();
        self.draw.vmode16_pipe = (self.regs[0x16] & 0x10) >> 2;
        if lat {
            // colour latency: rising edge of the internal signal
            self.draw.vmode11_pipe |= (self.regs[0x11] & 0x60) >> 2;
        }
        self.draw_graphics(4);
        self.draw_graphics(5);
        if lat {
            // falling edge
            self.draw.vmode11_pipe &= (self.regs[0x11] & 0x60) >> 2;
        }
        self.draw_graphics(6);
        if self.draw.vmode16_pipe != 0 && self.draw.vmode16_pipe2 == 0 {
            self.draw.gbuf_mc_flop = false;
        }
        self.draw.vmode16_pipe2 = self.draw.vmode16_pipe;
        self.draw_graphics(7);
        if !lat {
            self.draw.vmode11_pipe = (self.regs[0x11] & 0x60) >> 2;
        }

        let d = &mut *self.draw;
        d.vbuf_pipe1 = d.vbuf_pipe0;
        d.cbuf_pipe1 = d.cbuf_pipe0;
        d.gbuf_pipe1 = d.gbuf_pipe0;
        if vis_en && !self.vborder {
            d.gbuf_pipe0 = self.gbuf;
            d.xscroll_pipe = self.regs[0x16] & 7;
            if !self.idle_state {
                let k = d.dmli.min(39);
                d.vbuf_pipe0 = self.vbuf[k];
                d.cbuf_pipe0 = self.cbuf[k];
                d.dmli += 1;
            } else {
                d.vbuf_pipe0 = 0;
                d.cbuf_pipe0 = 0;
            }
        } else {
            d.gbuf_pipe0 = 0;
            d.dmli = 0;
        }
    }

    #[inline]
    fn trigger_sprites(&mut self, xpos: u16, cand: u8) {
        let d = &mut *self.draw;
        if cand == 0 || d.sprite_pending_bits == 0 {
            return;
        }
        for s in 0..8 {
            let m = 1u8 << s;
            if cand & m != 0
                && d.sprite_pending_bits & m != 0
                && d.sprite_active_bits & m == 0
                && d.sprite_halt_bits & m == 0
                && xpos == d.sprite_x_pipe[s]
            {
                d.sbuf_expx_flops |= m;
                d.sbuf_mc_flops |= m;
                d.sprite_active_bits |= m;
            }
        }
    }

    #[inline]
    fn draw_sprites(&mut self, i: usize) {
        let lat = self.color_latency();
        let d = &mut *self.draw;
        if d.sprite_active_bits == 0 {
            return;
        }
        let mut active: i32 = -1;
        let mut cmask = 0u8;
        for s in (0..8).rev() {
            let m = 1u8 << s;
            if d.sprite_active_bits & m == 0 {
                continue;
            }
            if d.sbuf_reg[s] != 0 || d.sbuf_pixel_reg[s] != 0 {
                if d.sprite_halt_bits & m == 0 {
                    if d.sbuf_expx_flops & m != 0 {
                        if d.sprite_mc_bits & m != 0 {
                            if d.sbuf_mc_flops & m != 0 {
                                d.sbuf_pixel_reg[s] = ((d.sbuf_reg[s] >> 22) & 3) as u8;
                            }
                            d.sbuf_mc_flops ^= m;
                        } else if d.sbuf_mc_flops & m != 0 || lat {
                            // SPRITESPLITPATCH
                            d.sbuf_pixel_reg[s] = (((d.sbuf_reg[s] >> 23) & 1) << 1) as u8;
                        } else {
                            d.sbuf_mc_flops |= m;
                        }
                    }
                    if d.sbuf_expx_flops & m != 0 {
                        d.sbuf_reg[s] = (d.sbuf_reg[s] << 1) & 0xff_ffff;
                    }
                    if d.sprite_expx_bits & m != 0 {
                        d.sbuf_expx_flops ^= m;
                    } else {
                        d.sbuf_expx_flops |= m;
                    }
                }
                if d.sbuf_pixel_reg[s] != 0 {
                    active = s as i32;
                    cmask |= m;
                }
            } else {
                d.sprite_active_bits &= !m;
            }
        }
        if cmask != 0 {
            let pri = d.pri_buffer[i];
            let a = active as usize;
            let spri = d.sprite_pri_bits & (1 << a);
            if !(pri != 0 && spri != 0) {
                match d.sbuf_pixel_reg[a] {
                    1 => d.render_buffer[i] = COL_D025,
                    2 => d.render_buffer[i] = COL_D027 + a as u8,
                    3 => d.render_buffer[i] = COL_D026,
                    _ => {}
                }
            }
            if pri != 0 {
                self.sprite_bg_coll |= cmask;
            }
        }
        if cmask & cmask.wrapping_sub(1) != 0 {
            self.sprite_sprite_coll |= cmask;
        }
    }

    fn draw_sprites8(&mut self) {
        let pf = self.draw.pipe_flags;
        let xpos = self.xpos[self.draw.pipe_cycle];
        let spr_en = pf & F_CHK_SPR_DISP != 0;
        let snum = ((pf >> SPR_NUM_SHIFT) & 7) as usize;
        let dma0 = if pf & F_SPR_PTR != 0 { 1u8 << snum } else { 0 };
        let dma2 = if pf & F_SPR_DMA1 != 0 { 1u8 << snum } else { 0 };
        if self.draw.sprite_pending_bits == 0 && self.draw.sprite_active_bits == 0 && !spr_en {
            // fast path: no sprite can trigger or draw in this cycle; keep
            // exactly the state updates of the full path
            let lat = self.color_latency();
            let d = &mut *self.draw;
            d.sprite_halt_bits |= dma0;
            if dma2 != 0 {
                d.sbuf_reg[snum] = self.sprites[snum].data;
            }
            let next = self.regs[0x1c];
            let toggled = next ^ d.sprite_mc_bits;
            if lat {
                d.sbuf_mc_flops &= !toggled;
            } else {
                d.sbuf_mc_flops ^= toggled & !d.sbuf_expx_flops;
                d.sbuf_mc_flops |= toggled & !d.sbuf_expx_flops & !next;
            }
            d.sprite_mc_bits = next;
            d.sprite_pri_bits = self.regs[0x1b];
            d.sprite_expx_bits = self.regs[0x1d];
            d.sprite_halt_bits &= !dma2;
            for s in 0..8 {
                d.sprite_x_pipe[s] = self.sprites[s].x;
            }
            return;
        }
        let mut cand = 0u8;
        for s in 0..8 {
            if (xpos & 0x1f8) == (self.draw.sprite_x_pipe[s] & 0x1f8) {
                cand |= 1 << s;
            }
        }
        self.trigger_sprites(xpos, cand);
        self.draw_sprites(0);
        self.trigger_sprites(xpos + 1, cand);
        self.draw_sprites(1);
        self.draw.sprite_active_bits &= !dma2;
        self.trigger_sprites(xpos + 2, cand);
        self.draw_sprites(2);
        self.draw.sprite_halt_bits |= dma0;
        self.trigger_sprites(xpos + 3, cand);
        self.draw_sprites(3);
        if spr_en {
            self.draw.sprite_pending_bits = self.sprite_display_bits;
        }
        if dma2 != 0 {
            self.draw.sbuf_reg[snum] = self.sprites[snum].data;
        }
        self.trigger_sprites(xpos + 4, cand);
        self.draw_sprites(4);
        self.trigger_sprites(xpos + 5, cand);
        self.draw_sprites(5);
        let lat = self.color_latency();
        if !lat {
            // 8565: multicolour bits change before pixel 6
            let d = &mut *self.draw;
            let next = self.regs[0x1c];
            let toggled = next ^ d.sprite_mc_bits;
            d.sbuf_mc_flops ^= toggled & !d.sbuf_expx_flops;
            d.sbuf_mc_flops |= toggled & !d.sbuf_expx_flops & !next;
            d.sprite_mc_bits = next;
        }
        self.draw.sprite_pri_bits = self.regs[0x1b];
        self.draw.sprite_expx_bits = self.regs[0x1d];
        self.trigger_sprites(xpos + 6, cand);
        self.draw_sprites(6);
        if lat {
            // 6569: multicolour bits change between pixels 6 and 7
            let next = self.regs[0x1c];
            let toggled = next ^ self.draw.sprite_mc_bits;
            self.draw.sbuf_mc_flops &= !toggled;
            self.draw.sprite_mc_bits = next;
        }
        self.draw.sprite_halt_bits &= !dma2;
        self.trigger_sprites(xpos + 7, cand);
        self.draw_sprites(7);
        for s in 0..8 {
            self.draw.sprite_x_pipe[s] = self.sprites[s].x;
        }
    }

    fn draw_border8(&mut self) {
        let csel = self.regs[0x16] & 0x08 != 0;
        let d = &mut *self.draw;
        if !(d.border_state || self.main_border) {
            return;
        }
        if d.border_state && self.main_border {
            d.render_buffer = [COL_D020; 8];
            return;
        }
        if csel {
            if d.border_state {
                d.render_buffer = [COL_D020; 8];
            }
            d.border_state = self.main_border;
        } else {
            if d.border_state {
                for p in d.render_buffer.iter_mut().take(7) {
                    *p = COL_D020;
                }
            }
            d.border_state = self.main_border;
            if d.border_state {
                d.render_buffer[7] = COL_D020;
            }
        }
    }

    fn draw_colors8(&mut self) {
        let offs = self.dbuf_offset;
        if offs > DRAW_BUFFER_SIZE - 8 {
            return;
        }
        let lat = self.color_latency();
        let visible = self.canvas_row(self.raster_line).is_some();
        let d = &mut *self.draw;
        if d.last_color_reg != 0xff {
            d.cregs[d.last_color_reg as usize] = d.last_color_value;
        }
        if !visible {
            // nothing reaches the screen: keep only the pipeline state
            d.pixel_buffer = d.render_buffer;
            self.dbuf_offset += 8;
            d.last_color_reg = self.last_color_reg;
            d.last_color_value = self.last_color_value;
            self.last_color_reg = 0xff;
            return;
        }
        for i in 0..8 {
            if lat {
                // 6569 colour latency: resolve one pixel ahead
                let li = (i + 1) & 7;
                d.pixel_buffer[li] = d.cregs[d.pixel_buffer[li] as usize % 0x2f];
            } else if i == 0 && d.pixel_buffer[0] == d.last_color_reg {
                // 8565 grey dot: the first pixel after a colour register write
                d.pixel_buffer[0] = 0x0f;
            } else {
                d.pixel_buffer[i] = d.cregs[d.pixel_buffer[i] as usize % 0x2f];
            }
            self.dbuf[offs + i] = d.pixel_buffer[i];
            d.pixel_buffer[i] = d.render_buffer[i];
        }
        self.dbuf_offset += 8;
        d.last_color_reg = self.last_color_reg;
        d.last_color_value = self.last_color_value;
        self.last_color_reg = 0xff;
    }

    fn draw_cycle(&mut self) {
        if self.raster_cycle == 1 {
            self.dbuf_offset = 0;
        }
        self.draw_graphics8();
        self.draw_sprites8();
        self.draw_border8();
        self.draw_colors8();
        self.draw.pipe_flags = self.cycle_flags;
        self.draw.pipe_cycle = self.raster_cycle;
    }

    fn end_of_line(&mut self) {
        if let Some(y) = self.canvas_row(self.raster_line) {
            let row = &mut self.frame[y * SCREEN_W..(y + 1) * SCREEN_W];
            for (x, p) in row.iter_mut().enumerate() {
                *p = self.dbuf[DBUF_OFFSET + x] & 0x0f;
            }
        }
    }

    // --- the cycle ---------------------------------------------------------

    /// Advance one cycle. Called after the CPU access of the current cycle.
    pub fn cycle(&mut self, m: &VicMem) {
        // phi2 sprite fetch of the cycle that just ended
        self.phi2_sprite_fetch(m);

        self.raster_cycle += 1;
        if self.raster_cycle == self.cpl {
            self.raster_cycle = 0;
        }
        self.cycle_flags = self.table[self.raster_cycle];

        // phi1
        self.last_read_phi1 = self.phi1_fetch(m);
        self.check_hborder();
        let can_ss = self.sprite_sprite_coll == 0;
        let can_sb = self.sprite_bg_coll == 0;
        self.draw_cycle();
        match self.clear_collisions {
            0x1e => {
                self.sprite_sprite_coll = 0;
                self.clear_collisions = 0;
            }
            0x1f => {
                self.sprite_bg_coll = 0;
                self.clear_collisions = 0;
            }
            _ => {}
        }
        if can_ss && self.sprite_sprite_coll != 0 {
            self.irq_status |= 0x04;
            self.set_irq_line();
        }
        if can_sb && self.sprite_bg_coll != 0 {
            self.irq_status |= 0x02;
            self.set_irq_line();
        }

        // phi2
        if self.raster_cycle == 0 {
            self.end_of_line();
            if self.raster_line == self.vsync_line {
                // vicii_raster_draw_handler -> vsync_do_vsync (after line 311 on PAL, line 11 on NTSC)
                self.vsync = true;
            }
            if self.raster_line == self.lines - 1 {
                self.start_of_frame = true;
            }
            if self.raster_line == FIRST_DMA_LINE && !self.allow_bad_lines && self.regs[0x11] & 0x10 != 0 {
                self.allow_bad_lines = true;
            }
            if self.raster_line == LAST_DMA_LINE {
                self.allow_bad_lines = false;
            }
            self.bad_line = false;
        }
        if self.start_of_frame {
            if self.raster_cycle == 1 {
                self.start_of_frame = false;
                self.raster_line = 0;
                self.refresh_counter = 0xff;
                self.allow_bad_lines = false;
                self.vcbase = 0;
                self.vc = 0;
                self.frame_count += 1;
                // the light pen latches again in the new frame if its line is still low
                self.lp_triggered = false;
                if self.lp_state {
                    self.lp_extra = if self.color_latency() { 2 } else { 1 };
                    self.trigger_light_pen(true);
                }
            }
        } else if self.raster_cycle == 0 {
            self.raster_line += 1;
        }

        if self.raster_line == self.raster_irq_line {
            if !self.raster_irq_triggered {
                if self.irq_status & 1 == 0 {
                    self.irq_status |= 1;
                    self.set_irq_line();
                }
                self.raster_irq_triggered = true;
            }
        } else {
            self.raster_irq_triggered = false;
        }

        let l = self.raster_line;
        self.check_vborder_top(l);
        self.check_vborder_bottom(l);
        if self.raster_cycle == 0 {
            self.vborder = self.set_vborder;
        }

        let f = self.cycle_flags;
        if f & F_UPDATE_MCBASE != 0 {
            self.mcbase_update();
        }
        if f & F_CHK_SPR_DMA != 0 {
            self.check_sprite_dma();
        }
        if f & F_CHK_SPR_EXP != 0 {
            self.check_exp();
        }
        if f & F_CHK_SPR_DISP != 0 {
            self.check_sprite_display();
        }

        if self.raster_line == FIRST_DMA_LINE && !self.allow_bad_lines {
            self.allow_bad_lines = self.regs[0x11] & 0x10 != 0;
        }
        if self.allow_bad_lines {
            if (self.raster_line & 7) as u8 == self.ysmooth {
                self.bad_line = true;
                self.idle_state = false;
            } else {
                self.bad_line = false;
            }
        }

        if f & F_UPDATE_VC != 0 {
            self.vc = self.vcbase;
            self.vmli = 0;
            if self.bad_line {
                self.rc = 0;
            }
        }
        if f & F_UPDATE_RC != 0 {
            if self.rc == 7 {
                self.idle_state = true;
                self.vcbase = self.vc;
            }
            if !self.idle_state || self.bad_line {
                self.rc = (self.rc + 1) & 7;
                self.idle_state = false;
            }
        }

        // BA
        let mut ba = self.bad_line && f & F_FETCH_BA != 0;
        if ((f >> SPR_BA_SHIFT) as u8) & self.sprite_dma != 0 {
            ba = true;
        }
        if ba {
            if self.prefetch_cycles > 0 {
                self.prefetch_cycles -= 1;
            }
        } else {
            self.prefetch_cycles = 4;
        }
        self.ba_low = ba;

        if self.bad_line && f & F_FETCH_C != 0 {
            self.fetch_matrix(m);
        }
        self.last_bus_phi2 = 0xff;
        self.reg11_delay = self.regs[0x11];
    }

    // --- light pen (VICE vicii-lightpen.c) --------------------------------

    /// The light pen input (CIA1 PB4 / joystick port 1 fire) at clock clk; low = state true.
    pub fn set_light_pen(&mut self, clk: u64, state: bool) {
        if state {
            self.lp_extra = if self.color_latency() { 2 } else { 1 };
            // the trigger happens a clock later
            self.lp_trigger_clk = clk + 1;
        }
        self.lp_state = state;
    }

    /// vicii_trigger_light_pen_internal: latch the beam position, raise the IRQ.
    pub fn trigger_light_pen(&mut self, retrigger: bool) {
        self.lp_trigger_clk = u64::MAX;
        if self.lp_triggered {
            return;
        }
        self.lp_triggered = true;
        let y = self.raster_line;
        // no trigger on the last line, except in its first cycle
        if y == self.lines - 1 && self.raster_cycle > 0 {
            return;
        }
        let mut x = (self.xpos.get(self.raster_cycle).copied().unwrap_or(0) / 2) as u32 + self.lp_extra as u32;
        if retrigger {
            x = if self.cpl == 65 { 0xd5 } else { 0xd1 };
        }
        self.lp_x = x as u8;
        self.lp_y = y as u8;
        self.lp_extra = 0;
        self.irq_status |= 0x08;
        self.set_irq_line();
    }

    // --- registers -------------------------------------------------------

    pub fn read(&mut self, addr: u16) -> u8 {
        let a = (addr & 0x3f) as usize;
        let v = match a {
            0x11 => (self.regs[0x11] & 0x7f) | ((self.raster_line & 0x100) >> 1) as u8,
            0x12 => self.raster_line as u8,
            0x13 => self.lp_x,
            0x14 => self.lp_y,
            0x16 => self.regs[a] | 0xc0,
            0x18 => self.regs[a] | 0x01,
            0x19 => self.irq_status | 0x70,
            0x1a => self.regs[a] | 0xf0,
            0x1e => {
                self.regs[0x1e] = self.sprite_sprite_coll;
                self.clear_collisions = 0x1e;
                self.regs[0x1e]
            }
            0x1f => {
                self.regs[0x1f] = self.sprite_bg_coll;
                self.clear_collisions = 0x1f;
                self.regs[0x1f]
            }
            0x20..=0x2e => self.regs[a] | 0xf0,
            0x2f..=0x3f => 0xff,
            _ => self.regs[a],
        };
        self.last_bus_phi2 = v;
        v
    }

    pub fn peek(&self, addr: u16) -> u8 {
        let a = (addr & 0x3f) as usize;
        match a {
            0x11 => (self.regs[0x11] & 0x7f) | ((self.raster_line & 0x100) >> 1) as u8,
            0x12 => self.raster_line as u8,
            0x13 => self.lp_x,
            0x14 => self.lp_y,
            0x16 => self.regs[a] | 0xc0,
            0x18 => self.regs[a] | 0x01,
            0x19 => self.irq_status | 0x70,
            0x1a => self.regs[a] | 0xf0,
            0x1e => self.sprite_sprite_coll,
            0x1f => self.sprite_bg_coll,
            0x20..=0x2e => self.regs[a] | 0xf0,
            0x2f..=0x3f => 0xff,
            _ => self.regs[a],
        }
    }

    pub fn write(&mut self, addr: u16, v: u8) {
        let a = (addr & 0x3f) as usize;
        self.last_bus_phi2 = v;
        match a {
            0x00 | 0x02 | 0x04 | 0x06 | 0x08 | 0x0a | 0x0c | 0x0e => {
                if v != self.regs[a] {
                    self.regs[a] = v;
                    let n = a >> 1;
                    self.sprites[n].x = v as u16 | if self.regs[0x10] & (1 << n) != 0 { 0x100 } else { 0 };
                }
            }
            0x10 => {
                if v != self.regs[0x10] {
                    self.regs[0x10] = v;
                    for i in 0..8 {
                        self.sprites[i].x = self.regs[2 * i] as u16 | if v & (1 << i) != 0 { 0x100 } else { 0 };
                    }
                }
            }
            0x11 => {
                self.ysmooth = v & 7;
                self.regs[0x11] = v;
                self.update_raster_irq_line();
            }
            0x12 => {
                if v != self.regs[0x12] {
                    self.regs[0x12] = v;
                    self.update_raster_irq_line();
                }
            }
            0x17 => {
                // x64sc d017_store: clearing Y-expand while the flip-flop is
                // clear sets it again; in cycle 15 that also crunches MC.
                if v != self.regs[0x17] {
                    for i in 0..8 {
                        let sp = &mut self.sprites[i];
                        if v & (1 << i) == 0 && !sp.exp_flop {
                            if self.cycle_flags & F_CHK_SPR_CRUNCH != 0 {
                                let (mc, mcb) = (sp.mc, sp.mcbase);
                                sp.mc = (0x2a & (mcb & mc)) | (0x15 & (mcb | mc));
                            }
                            sp.exp_flop = true;
                        }
                    }
                    self.regs[0x17] = v;
                }
            }
            0x19 => {
                self.irq_status &= !((v & 0x0f) | 0x80);
                self.set_irq_line();
            }
            0x1a => {
                self.regs[0x1a] = v & 0x0f;
                self.set_irq_line();
            }
            0x1e | 0x1f => {}
            0x20..=0x2e => {
                let v = v & 0x0f;
                self.regs[a] = v;
                self.last_color_reg = a as u8;
                self.last_color_value = v;
            }
            0x2f..=0x3f => {}
            _ => self.regs[a] = v,
        }
    }

    /// Cycle number 1..cycles_per_line of the current cycle.
    pub fn pal_cycle(&self) -> usize {
        self.raster_cycle + 1
    }
}
