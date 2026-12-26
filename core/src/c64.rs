//! The C64 machine: memory map, PLA, processor port, and the per-cycle glue
//! that ties CPU, VIC-II and CIAs together the way VICE's x64sc does:
//!
//! * each CPU bus access is one cycle; after it, the clock advances and the
//!   VIC-II and both CIAs run one cycle (VICE's `CLK_INC`),
//! * a read first waits while the VIC-II holds BA low (`check_ba`),
//! * IRQ/NMI delay counting follows VICE's `interrupt_delay` rules.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE (c64memsc.c, c64pla.c, mainc64cpu.c), Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use crate::cia::Cia;
use crate::drive::{Drive, DriveKind, Iec};
use crate::cpu::{Bus, Cpu, Event};
use crate::vic::{Vic, VicMem};

pub const IRQ_VIC: u8 = 1;
pub const IRQ_CIA1: u8 = 2;
pub const IRQ_REU: u8 = 4;
pub const NMI_CIA2: u8 = 1;
pub const NMI_RESTORE: u8 = 2;
pub const NMI_CART: u8 = 4;

/// Access kinds for watchpoints.
pub const W_READ: u8 = 1;
pub const W_WRITE: u8 = 2;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct WatchHit {
    pub addr: u16,
    pub value: u8,
    pub write: bool,
    pub pc: u16,
    pub clk: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Port {
    pub dir: u8,
    pub data: u8,
    pub data_out: u8,
    pub data_read: u8,
    bit6: u8,
    bit7: u8,
    bit6_falloff: Option<u64>,
    bit7_falloff: Option<u64>,
}

/// Everything except the CPU registers.
// VICE c64meminit.c tables, indexed by the 5-bit map number
const IO_CFG: [u8; 32] = [0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 0, 0, 0, 0, 0, 1, 1, 1];
const ROML_CFG: [bool; 32] = {
    let mut t = [false; 32];
    let on = [11, 15, 16, 17, 18, 19, 20, 21, 22, 23, 27, 31];
    let mut i = 0;
    while i < on.len() {
        t[on[i]] = true;
        i += 1;
    }
    t
};
const ROMH_A000: [bool; 32] = {
    let mut t = [false; 32];
    t[26] = true;
    t[27] = true;
    t[30] = true;
    t[31] = true;
    t
};
const CHR_CFG: [bool; 32] = {
    let mut t = [false; 32];
    let on = [1, 2, 3, 9, 10, 11, 26, 27];
    let mut i = 0;
    while i < on.len() {
        t[on[i]] = true;
        i += 1;
    }
    t
};
const KER_CFG: [bool; 32] = {
    let mut t = [false; 32];
    let on = [2, 3, 6, 7, 10, 11, 14, 15, 26, 27, 30, 31];
    let mut i = 0;
    while i < on.len() {
        t[on[i]] = true;
        i += 1;
    }
    t
};

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct System {
    #[serde(with = "crate::snap::boxbytes")]
    pub ram: Box<[u8; 0x10000]>,
    #[serde(skip, default = "crate::snap::zeros")]
    pub basic: Box<[u8; 0x2000]>,
    #[serde(skip, default = "crate::snap::zeros")]
    pub kernal: Box<[u8; 0x2000]>,
    #[serde(skip, default = "crate::snap::zeros")]
    pub chargen: Box<[u8; 0x1000]>,
    #[serde(with = "crate::snap::boxbytes")]
    pub color: Box<[u8; 0x400]>,
    pub port: Port,
    pub vic: Vic,
    pub cia1: Cia,
    pub cia2: Cia,
    /// SID (reSID port) as VICE's sound system drives it.
    pub sid: crate::audio::SidAudio,
    pub clk: u64,
    // interrupt bookkeeping (VICE interrupt_cpu_status_t)
    irq_sources: u8,
    irq_clk: u64,
    irq_delay: u64,
    irq_released_clk: u64,
    nmi_sources: u8,
    nmi_pending: bool,
    nmi_clk: u64,
    nmi_delay: u64,
    /// Clock of the last opcode fetch (after any BA stall), for traces.
    pub fetch_clk: u64,
    /// Opcode currently executing (VICE special-cases SEI in steals).
    cur_opcode: u8,
    pub stolen_cycles: u64,
    /// Keyboard matrix: row bytes, bit set = key down. Index = column (PA bit).
    pub keys: [u8; 8],
    /// Joysticks [port 1, port 2]: bit 0 up, 1 down, 2 left, 3 right, 4 fire (set = pressed).
    pub joy: [u8; 2],
    pub restore_down: bool,
    // debug
    #[serde(skip, default = "crate::snap::zeros")]
    watch: Box<[u8; 0x10000]>,
    pub watch_any: bool,
    pub watch_hits: Vec<WatchHit>,
    pub watch_stop: bool,
    pub cur_pc: u16,
    /// x64sc's reg_pc as the VIC-II sees it (FLI-bug colour source)
    #[serde(skip)]
    pub vic_pc: u16,
    /// 1541 on device 8 (true drive emulation), if enabled.
    pub drive: Option<Box<Drive>>,
    /// a cartridge in the expansion port
    pub cart: Option<Box<crate::cart::Cart>>,
    /// a RAM Expansion Unit at $DF00
    #[serde(default)]
    pub reu: Option<Box<crate::reu::Reu>>,
    /// a GeoRAM: a page of it at $DE00, its registers from $DF80
    pub georam: Option<Box<crate::georam::GeoRam>>,
    /// mouse and paddles on the control ports
    pub ports: crate::controlport::ControlPorts,
    /// a second SID (stereo) and its address: $D420-$D7E0 or $DE00-$DFE0
    pub sid2: Option<Box<crate::audio::SidAudio>>,
    pub sid2_addr: u16,
    /// the REU's transfer starts at the CPU's next read (VICE MAINCPU_BA_LOW_REU)
    #[serde(default)]
    reu_pending: bool,
    /// an RMW's dummy write to $FF00 started the transfer: its real write is lost
    #[serde(default)]
    reu_skip_write: bool,
    /// cycles were stolen during a CLI (VICE maincpu_steal_cycles, case 0x58)
    #[serde(default)]
    cli_steal: bool,
    /// the Datasette on the cassette port
    #[serde(default)]
    pub tape: crate::tape::Datasette,
    /// what is plugged into the user port
    #[serde(default)]
    pub userport: Userport,
    /// VICE c64pla old_port_data_out: $01 bit 5 (driven) as last seen by the motor
    #[serde(default)]
    old_port_motor: u8,
    /// ... and old_port_write_bit: the write line (bit 3, an input reads 1)
    #[serde(default)]
    old_port_write: u8,
    /// inside a VIC-II or REU steal: x64sc dispatches no alarms there
    #[serde(skip)]
    stealing: bool,
    pub iec: Iec,
    old_cia2_pa: u8,
    /// Catch the drive up after every C64 instruction (no extra disk
    /// rotation, so timing stays identical to VICE). Used for drive breakpoints.
    pub drive_lockstep: bool,
    /// VICE's debug cartridge (-debugcart): a write to $D7FF in I/O space lands here
    pub debugcart: bool,
    pub debugcart_hit: Option<u8>,
}

impl System {
    fn mem_config(&self) -> u8 {
        self.port.data_read & 7
    }

    fn update_port(&mut self) {
        let p = &mut self.port;
        p.data_out = (p.data_out & !p.dir) | (p.data & p.dir);
        let pullup = 0x17u8;
        p.data_read = (p.data | !p.dir) & (p.data_out | pullup);
        if p.dir & 0x20 == 0 {
            p.data_read &= 0xdf;
        }
        if self.tape.sense && p.dir & 0x10 == 0 {
            p.data_read &= 0xef;
        }
    }

    /// VICE c64pla_config_changed's motor line: $01 bit 5 driven high stops it.
    fn tape_port(&mut self) {
        let m = (self.port.dir & self.port.data) & 0x20;
        if m != self.old_port_motor {
            self.old_port_motor = m;
            self.tape.set_motor(m == 0, self.clk);
        }
        let w = (!self.port.dir | self.port.data) & 0x08;
        if w != self.old_port_write {
            self.old_port_write = w;
            self.tape.toggle_write_bit(w != 0, self.clk);
        }
    }

    /// The datasette's alarm, dispatched at the current clock.
    fn tape_due(&mut self) {
        while let Some(t) = self.tape.alarm {
            if self.clk < t {
                break;
            }
            let sense = self.tape.sense;
            let clk = self.clk;
            if self.tape.fire(clk, self.sid.clock) {
                self.cia1.set_flag(clk);
                self.update_irq_lines();
            }
            if self.tape.sense != sense {
                self.update_port();
            }
        }
    }

    /// Press a datasette key.
    pub fn tape_control(&mut self, mode: crate::tape::Mode) {
        let clk = self.clk;
        self.tape.control(mode, clk);
        self.update_port();
        self.tape_port();
    }

    /// Insert (or with `None` eject) a tape.
    pub fn tape_insert(&mut self, image: Option<crate::tape::TapImage>) {
        let clk = self.clk;
        self.tape.set_image(image, clk);
        self.update_port();
        self.tape_port();
    }

    fn port_write(&mut self, addr: u16, v: u8) {
        let clk = self.clk;
        if addr == 0 {
            // bits switching from output to input start the capacitor fade
            let p = &mut self.port;
            if p.dir & 0x40 != 0 && v & 0x40 == 0 {
                p.bit6_falloff = Some(clk + 350_000);
            }
            if p.dir & 0x80 != 0 && v & 0x80 == 0 {
                p.bit7_falloff = Some(clk + 350_000);
            }
            p.dir = v;
        } else {
            self.port.data = v;
        }
        let p = &mut self.port;
        if p.dir & 0x40 != 0 {
            p.bit6 = p.data & 0x40;
            p.bit6_falloff = None;
        }
        if p.dir & 0x80 != 0 {
            p.bit7 = p.data & 0x80;
            p.bit7_falloff = None;
        }
        self.update_port();
        self.tape_port();
        // the RAM cell under the port gets what the VIC-II last put on the bus
        self.ram[addr as usize] = self.vic.last_read_phi1;
    }

    fn port_read(&mut self, addr: u16) -> u8 {
        if addr == 0 {
            return self.port.dir;
        }
        let clk = self.clk;
        let p = &mut self.port;
        if let Some(t) = p.bit6_falloff {
            if t < clk {
                p.bit6 = 0;
                p.bit6_falloff = None;
            }
        }
        if let Some(t) = p.bit7_falloff {
            if t < clk {
                p.bit7 = 0;
                p.bit7_falloff = None;
            }
        }
        let mut v = p.data_read;
        if p.dir & 0x40 == 0 {
            v = (v & !0x40) | p.bit6;
        }
        if p.dir & 0x80 == 0 {
            v = (v & !0x80) | p.bit7;
        }
        v
    }

    fn vic_bank(&self) -> u16 {
        3 - (self.cia2.pa_out() & 3) as u16
    }

    /// Control port `p`'s five joystick lines, bit set = pulled low: the
    /// joystick, and the buttons of a mouse or paddles.
    #[inline]
    fn joy_lines(&self, p: usize) -> u8 {
        (self.joy[p] | self.ports.port[p].lines()) & 0x1f
    }

    #[inline]
    fn is_sid2(&self, addr: u16) -> bool {
        self.sid2.is_some() && addr & 0xffe0 == self.sid2_addr
    }

    /// A read of the first SID: with a mouse or paddles plugged in, POT X/Y
    /// are theirs (VICE sid_read_chip); otherwise the EXT IN feed's level or $FF.
    fn sid_read(&mut self, addr: u16) -> u8 {
        let a = addr & 0x1f;
        if (a == 0x19 || a == 0x1a) && self.ports.active() {
            let frame = self.vic.model.cycles_per_frame();
            let (x, y) = self.ports.read(self.clk, self.cia1.pa_out() >> 6, frame);
            let v = if a == 0x19 { x } else { y };
            self.sid.last_read = v;
            return v;
        }
        self.sid.read(addr, self.clk)
    }

    /// Plug in a second SID at `addr` (or with `None` take it out).
    pub fn set_sid2(&mut self, at: Option<(u16, crate::sid::ChipModel)>) -> Result<(), String> {
        let clk = self.clk;
        self.sound_run(clk);
        match at {
            None => self.sid2 = None,
            Some((addr, model)) => {
                let ok = addr & 0x1f == 0 && ((0xd420..=0xd7e0).contains(&addr) || (0xde00..=0xdfe0).contains(&addr));
                if !ok {
                    return Err(format!("second SID at ${:04X}: $D420-$D7E0 or $DE00-$DFE0, in steps of $20", addr));
                }
                self.sid2 = Some(Box::new(self.sid.twin(model)));
                self.sid2_addr = addr;
            }
        }
        Ok(())
    }

    /// Clock the SID (both, in stereo) up to `clk`.
    pub fn sound_run(&mut self, clk: u64) {
        self.sid.run(clk);
        if let Some(s) = self.sid2.as_mut() {
            s.run(clk);
        }
    }

    /// Keep samples from here on (or stop); what was kept is dropped.
    pub fn sound_collect(&mut self, on: bool) {
        let clk = self.clk;
        self.sound_run(clk);
        for s in std::iter::once(&mut self.sid).chain(self.sid2.as_deref_mut()) {
            s.samples.clear();
            s.collect = on;
        }
    }

    /// The samples kept so far, up to now.
    pub fn take_sound(&mut self) -> crate::audio::Sound {
        let clk = self.clk;
        self.sound_run(clk);
        crate::audio::Sound { left: self.sid.take_samples(), right: self.sid2.as_mut().map(|s| s.take_samples()) }
    }

    /// Switch the live player's tap, and empty it.
    pub fn sound_live(&mut self, on: bool) {
        let clk = self.clk;
        self.sound_run(clk);
        for s in std::iter::once(&mut self.sid).chain(self.sid2.as_deref_mut()) {
            s.live.clear();
            s.live_on = on;
        }
    }

    pub fn take_live(&mut self) -> crate::audio::Sound {
        crate::audio::Sound { left: std::mem::take(&mut self.sid.live), right: self.sid2.as_mut().map(|s| std::mem::take(&mut s.live)) }
    }

    /// Sound emulation on or off (off = VICE's +sound).
    pub fn sound_enable(&mut self, on: bool) {
        self.sid.enabled = on;
        if let Some(s) = self.sid2.as_mut() {
            s.enabled = on;
        }
    }

    fn update_keyboard(&mut self) {
        // columns driven low on PA select rows read on PB (and the reverse)
        let pa = self.cia1.pa_out();
        let pb = self.cia1.pb_out();
        let mut rows = 0u8;
        let mut cols = 0u8;
        for c in 0..8 {
            if pa & (1 << c) == 0 {
                rows |= self.keys[c];
            }
            for r in 0..8 {
                if self.keys[c] & (1 << r) != 0 && pb & (1 << r) == 0 {
                    cols |= 1 << c;
                }
            }
        }
        // joystick 1 shares CIA1 port B with the keyboard rows, joystick 2 port A
        self.cia1.pb_in = !rows & !self.joy_lines(0);
        self.cia1.pa_in = !cols & !self.joy_lines(1);
    }

    /// VICE cia1_internal_lightpen_check: the light pen line is PB4 as the
    /// keyboard, joystick 1 and the port drive it, checked when a CIA1 port changes.
    fn light_pen_check(&mut self) {
        let msk = self.cia1.pa_out() & !self.joy_lines(1);
        let mut val = 0xffu8;
        for i in 0..8 {
            if msk & (1 << i) == 0 {
                val &= !self.keys[i];
            }
        }
        let m = val & self.cia1.pb_out() & !self.joy_lines(0);
        let clk = self.clk;
        self.vic.set_light_pen(clk, m & 0x10 == 0);
    }

    /// Bits 6/7 of CIA2 port A as the IEC bus drives them (VICE iecbus).
    fn iec_read_bits(&mut self) -> u8 {
        let clk = self.clk;
        match self.drive.as_mut() {
            Some(d) => d.cpu_read(clk, &mut self.iec),
            None => {
                // no devices: only the C64 pulls the lines
                self.iec.cpu_port = self.iec.cpu_bus & 0xff;
                self.iec.cpu_port
            }
        }
    }

    /// After a CIA2 PRA/DDRA write: VICE store_ciapa -> iecbus write.
    fn cia2_pa_changed(&mut self) {
        let byte = self.cia2.pa_out();
        if byte != self.old_cia2_pa {
            self.old_cia2_pa = byte;
            let data = !byte;
            let clk = self.clk + 1;
            match self.drive.as_mut() {
                Some(d) => d.cpu_write(data, clk, &mut self.iec),
                None => {
                    self.iec.cpu_bus = ((data << 2) & 0x80) | ((data << 2) & 0x40) | ((data << 1) & 0x10);
                }
            }
        }
    }

    fn io_read(&mut self, addr: u16) -> u8 {
        if self.is_sid2(addr) {
            let clk = self.clk;
            return self.sid2.as_mut().unwrap().read(addr, clk);
        }
        match addr >> 8 {
            0xd0..=0xd3 => self.vic.read(addr),
            0xd4..=0xd7 => self.sid_read(addr),
            0xd8..=0xdb => (self.color[(addr & 0x3ff) as usize] & 0x0f) | (self.vic.last_read_phi1 & 0xf0),
            0xdc => {
                self.update_keyboard();
                let v = self.cia1.read(addr, self.clk);
                if addr & 0x0f == 0x0d {
                    // reading the ICR drops IRQ at this clock (VICE: maincpu_set_irq_clk at rclk)
                    self.update_irq_lines();
                }
                v
            }
            0xdd => {
                if addr & 0x0f == 1 && self.userport != Userport::None {
                    // a sampler drives PB0-7 (VICE userport read_pbx, on CIA 2's port B read)
                    self.cia2.pb_in = self.userport_pb();
                }
                if addr & 0x0f == 0 {
                    let bits = self.iec_read_bits();
                    let v = self.cia2.read(addr, self.clk);
                    (v & 0x3f) | (bits & 0xc0)
                } else {
                    let v = self.cia2.read(addr, self.clk);
                    if addr & 0x0f == 0x0d {
                        self.update_irq_lines();
                    }
                    v
                }
            }
            0xde if self.georam.is_some() => self.georam.as_ref().unwrap().read(addr),
            0xde => {
                let clk = self.clk;
                let open = self.vic.last_read_phi1;
                self.cart.as_mut().and_then(|c| {
                    c.bus = open;
                    c.io1_read(addr, clk)
                }).unwrap_or(open)
            }
            0xdf => {
                let open = self.vic.last_read_phi1;
                if let Some(v) = self.reu.as_mut().and_then(|r| r.read(addr)) {
                    self.update_irq_lines();
                    return v;
                }
                self.cart.as_mut().and_then(|c| c.io2_read(addr)).unwrap_or(open)
            }
            _ => self.vic.last_read_phi1,
        }
    }

    fn io_write(&mut self, addr: u16, v: u8) {
        if addr == 0xd7ff && self.debugcart {
            self.debugcart_hit = Some(v);
        }
        if self.is_sid2(addr) {
            let clk = self.clk;
            self.sid2.as_mut().unwrap().write(addr, v, clk);
            return;
        }
        match addr >> 8 {
            0xd0..=0xd3 => self.vic.write(addr, v),
            0xd4..=0xd7 => {
                self.sid.write(addr, v, self.clk);
            }
            0xd8..=0xdb => self.color[(addr & 0x3ff) as usize] = v & 0x0f,
            0xde => {
                if let Some(g) = self.georam.as_mut() {
                    g.write(addr, v);
                    return;
                }
                if let Some(c) = self.cart.as_mut() {
                    c.io1_write(addr, v);
                }
            }
            0xdf => {
                if let (Some(g), 0x80..) = (self.georam.as_mut(), addr & 0xff) {
                    g.write_reg(addr, v);
                }
                if let Some(r) = self.reu.as_mut() {
                    if r.write(addr, v) {
                        self.reu_pending = true;
                    }
                }
                if let Some(c) = self.cart.as_mut() {
                    c.io2_write(addr, v);
                }
            }
            0xdc => {
                let (pa, pb) = (self.cia1.pa_out(), self.cia1.pb_out());
                self.cia1.write(addr, v, self.clk);
                if (pa, pb) != (self.cia1.pa_out(), self.cia1.pb_out()) {
                    self.light_pen_check();
                }
            }
            0xdd => {
                self.cia2.write(addr, v, self.clk);
                if addr & 0x0f == 0 || addr & 0x0f == 2 {
                    self.cia2_pa_changed();
                }
            }
            _ => {}
        }
        self.update_irq_lines();
    }

    /// The PLA's 32 maps (VICE c64meminit.c): port bits 0-2, EXROM asserted bit 3, GAME asserted bit 4.
    #[inline]
    fn cart_config(&self, c: &crate::cart::Cart) -> usize {
        (self.port.data_read & 7) as usize | (c.exrom as usize) << 3 | (c.game as usize) << 4
    }

    fn mem_read_cart(&mut self, addr: u16) -> u8 {
        let clk = self.clk;
        let mut c = self.cart.take().unwrap();
        c.tick(clk);
        c.bus = self.vic.last_read_phi1;
        let k = self.cart_config(&c);
        let ultimax = (16..24).contains(&k);
        let v = match addr {
            0x0000 | 0x0001 => {
                self.cart = Some(c);
                return self.port_read(addr);
            }
            0x1000..=0x7fff if ultimax => self.vic.last_read_phi1,
            0x8000..=0x9fff if ROML_CFG[k] => {
                let v = c.roml_read(addr, clk);
                if c.roml_ors_c64_ram() { v | self.ram[addr as usize] } else { v }
            }
            0xa000..=0xbfff if ultimax => c.ultimax_a000_read(addr).unwrap_or(self.vic.last_read_phi1),
            0xa000..=0xbfff if ROMH_A000[k] => c.romh_read(addr, clk),
            0xa000..=0xbfff if matches!(k, 3 | 7 | 11 | 15) => self.basic[(addr & 0x1fff) as usize],
            0xc000..=0xcfff if ultimax => self.vic.last_read_phi1,
            0xd000..=0xdfff if IO_CFG[k] != 0 => {
                self.cart = Some(c);
                return self.io_read(addr);
            }
            0xd000..=0xdfff if CHR_CFG[k] => self.chargen[(addr & 0x0fff) as usize],
            0xe000..=0xffff if ultimax => c.romh_read(addr, clk),
            0xe000..=0xffff if KER_CFG[k] => self.kernal[(addr & 0x1fff) as usize],
            _ => self.ram[addr as usize],
        };
        self.cart = Some(c);
        v
    }

    fn mem_write_cart(&mut self, addr: u16, v: u8) {
        let clk = self.clk;
        let mut c = self.cart.take().unwrap();
        c.tick(clk);
        let k = self.cart_config(&c);
        let ultimax = (16..24).contains(&k);
        match addr {
            0x0000 | 0x0001 => {
                self.cart = Some(c);
                self.port_write(addr, v);
                return;
            }
            0x1000..=0x7fff | 0xc000..=0xcfff if ultimax => {}
            0xa000..=0xbfff if ultimax => c.ultimax_a000_write(addr, v),
            0x8000..=0x9fff if ultimax => c.roml_write(addr, v, clk),
            0xe000..=0xffff if ultimax => c.romh_write(addr, v, clk),
            0xd000..=0xdfff if IO_CFG[k] != 0 => {
                self.cart = Some(c);
                self.io_write(addr, v);
                return;
            }
            // outside Ultimax some cartridges (freezers) take writes under ROML/ROMH too
            0x8000..=0x9fff => {
                if c.roml_shadow_write(addr, v) {
                    self.ram[addr as usize] = v;
                }
            }
            0xa000..=0xbfff if ROMH_A000[k] || c.takes_ramh_writes() => {
                if c.romh_shadow_write(addr, v) {
                    self.ram[addr as usize] = v;
                }
            }
            _ => self.ram[addr as usize] = v,
        }
        self.cart = Some(c);
    }

    /// CPU-visible memory read (no timing).
    fn mem_read(&mut self, addr: u16) -> u8 {
        if self.cart.is_some() {
            return self.mem_read_cart(addr);
        }
        let cfg = self.mem_config();
        match addr {
            0x0000 | 0x0001 => self.port_read(addr),
            0xa000..=0xbfff if cfg & 3 == 3 => self.basic[(addr & 0x1fff) as usize],
            0xd000..=0xdfff if cfg & 3 != 0 => {
                if cfg & 4 != 0 {
                    self.io_read(addr)
                } else {
                    self.chargen[(addr & 0x0fff) as usize]
                }
            }
            0xe000..=0xffff if cfg & 2 != 0 => self.kernal[(addr & 0x1fff) as usize],
            _ => self.ram[addr as usize],
        }
    }

    pub fn mem_write(&mut self, addr: u16, v: u8) {
        if self.cart.is_some() {
            self.mem_write_cart(addr, v);
            return;
        }
        let cfg = self.mem_config();
        match addr {
            0x0000 | 0x0001 => self.port_write(addr, v),
            0xd000..=0xdfff if cfg & 3 != 0 && cfg & 4 != 0 => self.io_write(addr, v),
            _ => self.ram[addr as usize] = v,
        }
    }

    fn peek_io(&self, addr: u16) -> u8 {
        if self.is_sid2(addr) {
            return self.sid2.as_ref().unwrap().regs[(addr & 0x1f) as usize];
        }
        if let (Some(g), 0xde) = (self.georam.as_ref(), addr >> 8) {
            return g.read(addr);
        }
        match addr >> 8 {
            0xd0..=0xd3 => self.vic.peek(addr),
            0xd4..=0xd7 => self.sid.regs[(addr & 0x1f) as usize],
            0xd8..=0xdb => self.color[(addr & 0x3ff) as usize] & 0x0f,
            0xdc => self.cia1.peek(addr),
            0xdd => self.cia2.peek(addr),
            0xdf if self.reu.is_some() => self.reu.as_ref().unwrap().peek(addr),
            _ => self.cart.as_ref().and_then(|c| c.io_peek(addr)).unwrap_or(0xff),
        }
    }

    /// Side-effect free read for debuggers (I/O shows register state).
    pub fn peek(&self, addr: u16) -> u8 {
        if let Some(c) = self.cart.as_ref() {
            let k = self.cart_config(c);
            let ultimax = (16..24).contains(&k);
            match addr {
                0x1000..=0x7fff | 0xa000..=0xbfff | 0xc000..=0xcfff if ultimax => return self.vic.last_read_phi1,
                0x8000..=0x9fff if ROML_CFG[k] => return c.peek_roml(addr),
                0xa000..=0xbfff if ROMH_A000[k] => return c.peek_romh(addr),
                0xd400..=0xdfff if IO_CFG[k] != 0 && self.is_sid2(addr) => return self.peek_io(addr),
                0xde00..=0xdeff if IO_CFG[k] != 0 && self.georam.is_some() => return self.peek_io(addr),
                0xdf00..=0xdfff if IO_CFG[k] != 0 && self.reu.is_some() => return self.reu.as_ref().unwrap().peek(addr),
                0xde00..=0xdfff if IO_CFG[k] != 0 => return c.io_peek(addr).unwrap_or(self.vic.last_read_phi1),
                0xd000..=0xdfff if IO_CFG[k] == 0 && !CHR_CFG[k] => return self.ram[addr as usize],
                0xd000..=0xdfff if CHR_CFG[k] => return self.chargen[(addr & 0x0fff) as usize],
                0xe000..=0xffff if ultimax => return c.peek_romh(addr),
                0xe000..=0xffff if !KER_CFG[k] => return self.ram[addr as usize],
                0xa000..=0xbfff if !matches!(k, 3 | 7 | 11 | 15) => return self.ram[addr as usize],
                _ => {}
            }
            if (0xd000..=0xdfff).contains(&addr) && IO_CFG[k] != 0 {
                return self.peek_io(addr);
            }
        }
        let cfg = self.port.data_read & 7;
        match addr {
            0x0000 => self.port.dir,
            0x0001 => self.port.data_read,
            0xa000..=0xbfff if cfg & 3 == 3 => self.basic[(addr & 0x1fff) as usize],
            0xd000..=0xdfff if cfg & 3 != 0 => {
                if cfg & 4 != 0 {
                    self.peek_io(addr)
                } else {
                    self.chargen[(addr & 0x0fff) as usize]
                }
            }
            0xe000..=0xffff if cfg & 2 != 0 => self.kernal[(addr & 0x1fff) as usize],
            _ => self.ram[addr as usize],
        }
    }

    /// Recompute IRQ/NMI inputs from the chips and record transitions.
    fn update_irq_lines(&mut self) {
        let mut irq = 0u8;
        if self.vic.irq_out() {
            irq |= IRQ_VIC;
        }
        if self.cia1.irq_out {
            irq |= IRQ_CIA1;
        }
        if self.reu.as_ref().is_some_and(|r| r.irq) {
            irq |= IRQ_REU;
        }
        if irq != 0 && self.irq_sources == 0 {
            // a source newly pulls IRQ: VICE (interrupt_set_irq, per source) restarts
            // the delay from here, even when another source already holds the line
            self.irq_clk = self.clk;
            self.irq_delay = 0;
        }
        if irq == 0 && self.irq_sources != 0 {
            self.irq_released_clk = self.clk;
        }
        self.irq_sources = irq;

        let mut nmi = 0u8;
        if self.cia2.irq_out {
            nmi |= NMI_CIA2;
        }
        if self.restore_down {
            nmi |= NMI_RESTORE;
        }
        if self.cart.as_ref().is_some_and(|c| c.nmi) {
            nmi |= NMI_CART;
        }
        if nmi != 0 && self.nmi_sources == 0 && !self.nmi_pending {
            self.nmi_pending = true;
            self.nmi_clk = self.clk;
            self.nmi_delay = 0;
        }
        self.nmi_sources = nmi;
    }

    /// (sources, clk when the line went active, delay cycles counted)
    pub fn irq_state(&self) -> (u8, u64, u64) {
        (self.irq_sources, self.irq_clk, self.irq_delay)
    }
    pub fn nmi_state(&self) -> (bool, u64, u64) {
        (self.nmi_pending, self.nmi_clk, self.nmi_delay)
    }

    fn irq_line_pending(&self) -> bool {
        self.irq_sources != 0 || self.clk < self.irq_released_clk + 3
    }

    /// Advance every chip one cycle (the clock moves to the next cycle).
    #[inline]
    fn chips_cycle(&mut self) {
        // the freeze button's alarms, dispatched like x64sc's: after this cycle's access
        if let Some(c) = self.cart.as_mut() {
            if self.clk >= c.freeze_at {
                c.freeze_tick(self.clk);
            }
        }
        self.clk += 1;
        let bank = self.vic_bank();
        {
            let (romh, romh2) = match self.cart.as_deref() {
                Some(c) => {
                    let u1 = c.vic_ultimax();
                    let u2 = !c.exrom && c.game;
                    (if u1 { Some(c.vic_romh()) } else { None }, if u2 { Some(c.vic_romh()) } else { None })
                }
                _ => (None, None),
            };
            let m = VicMem { ram: &self.ram, chargen: &self.chargen, color: &self.color, bank, cpu_pc: self.vic_pc, ultimax_romh: romh, ultimax_romh_phi2: romh2 };
            self.vic.cycle(&m);
        }
        // a light pen trigger scheduled for this cycle (end of vicii_cycle)
        if self.vic.lp_trigger_clk == self.clk {
            self.vic.trigger_light_pen(false);
        }
        let clk = self.clk;
        self.cia1.tick(clk);
        self.cia2.tick(clk);
        self.update_irq_lines();
        if self.vic.vsync {
            self.vic.vsync = false;
            // VICE sound_flush at vsync: bring the SID up to date when someone
            // is listening (the chip itself is clocked exactly either way), or
            // when external audio is being fed into it (it must keep flowing)
            if self.sid.collect || self.sid.live_on || self.sid.input_active() {
                self.sound_run(clk);
            }
            // the SID EXT IN mailbox: once a frame, only while the C64
            // program's signature is there and a WAV is attached
            if self.sid.input.is_some() {
                crate::mailbox::update(&mut self.ram[..], &self.sid);
            }
            // VICE 3.7.1 drive_vsync_hook (DRIVE_IDLE_NO_IDLE): catch the
            // drive up and rotate the disk once per frame
            if let Some(d) = self.drive.as_mut() {
                d.cycle_hook(clk, &mut self.iec);
            }
        }
    }

    /// VICE CLK_INC: count interrupt delay, then advance.
    #[inline]
    fn clk_inc(&mut self) {
        // VICE interrupt_delay: the alarms first (the datasette's pulse can
        // pull IRQ in time to count in this very cycle)...
        if self.tape.alarm.is_some_and(|t| self.clk >= t) {
            self.tape_due();
        }
        // ... then the count, which goes on after the line drops, so an IRQ
        // acknowledged within 3 cycles of the CPU sampling it is still taken
        if self.irq_line_pending() && self.irq_clk <= self.clk {
            self.irq_delay += 1;
        }
        if self.nmi_pending && self.nmi_clk <= self.clk {
            self.nmi_delay += 1;
        }
        self.chips_cycle();
    }

    /// VICE check_ba/steal: wait while BA is low before a read.
    #[inline]
    fn check_ba(&mut self) {
        if self.vic.ba_low || self.reu_pending {
            let start = self.clk;
            self.stealing = true;
            while self.vic.ba_low {
                self.chips_cycle();
            }
            if self.reu_pending {
                // VICE maincpu_steal_cycles: the VIC-II's steal, then the REU's transfer
                self.reu_pending = false;
                self.reu_dma();
            }
            self.stealing = false;
            // ... and then the alarms that fell due meanwhile
            self.tape_due();
            self.stolen_cycles += self.clk - start;
            if let Some(c) = self.cart.as_mut() {
                c.stall(start, self.clk);
            }
            if self.cur_opcode == 0x58 && self.clk > start {
                self.cli_steal = true;
            }
            if self.cur_opcode != 0x78 && self.irq_line_pending() && self.irq_delay == 0 && self.irq_clk < self.clk {
                self.irq_delay += 1;
            }
            if self.nmi_pending && self.nmi_delay == 0 && self.nmi_clk < self.clk {
                self.nmi_delay += 1;
            }
        }
    }

    #[inline]
    fn watch_check(&mut self, addr: u16, value: u8, write: bool) {
        let w = self.watch[addr as usize];
        let kind = if write { W_WRITE } else { W_READ };
        if w & kind != 0 {
            self.watch_hits.push(WatchHit { addr, value, write, pc: self.cur_pc, clk: self.clk });
            if w & (kind << 4) != 0 {
                self.watch_stop = true;
            }
        }
    }

    /// Set a watchpoint. `stop` = halt after the instruction; otherwise just log.
    pub fn set_watch(&mut self, lo: u16, hi: u16, read: bool, write: bool, stop: bool) {
        for a in lo..=hi {
            let mut w = 0;
            if read {
                w |= W_READ;
                if stop {
                    w |= W_READ << 4;
                }
            }
            if write {
                w |= W_WRITE;
                if stop {
                    w |= W_WRITE << 4;
                }
            }
            self.watch[a as usize] |= w;
            if a == 0xffff {
                break;
            }
        }
        self.watch_any = self.watch.iter().any(|&w| w != 0);
    }
    pub fn clear_watches(&mut self) {
        self.watch.fill(0);
        self.watch_any = false;
    }
}

/// The REU's transfer on the C64's clock (VICE reu.c's x64sc path: one bus
/// cycle per byte, the VIC-II clocked alongside and stopping it with BA).
impl System {
    /// vicii_cycle_reu: one cycle and BA as the REU sees it — the REU still gets
    /// the cycle in which sprite 0's DMA is being turned on (BA is set late there).
    /// VICE tests this before the cycle runs: raster_cycle 53 is the cycle before
    /// PAL cycle 55, sprite 0's first DMA check.
    fn reu_cycle(&mut self) -> bool {
        let v = &self.vic;
        let late = v.raster_cycle == 53 && v.regs[0x15] & 1 != 0 && v.regs[1] == (v.raster_line & 0xff) as u8 && v.sprite_dma & 1 == 0;
        self.chips_cycle();
        self.vic.ba_low && !late
    }
    /// vicii_steal_cycles: run cycles until one has BA high again.
    fn reu_steal(&mut self) {
        loop {
            self.chips_cycle();
            if !self.vic.ba_low {
                break;
            }
        }
    }
    /// reu_clk_inc_post_read: a read cycle; BA low afterwards stops the REU.
    fn reu_post_read(&mut self) {
        if self.reu_cycle() {
            self.reu_steal();
        }
    }
    /// reu_clk_inc_post_write: writes go on for 2 cycles of BA low before the REU stops.
    fn reu_post_write(&mut self, delay: &mut u32, last: &mut bool) {
        if self.reu_cycle() {
            *delay += 1;
        } else {
            *delay = 0;
        }
        *last = *delay > 1;
        if *last {
            self.reu_steal();
            *delay = 0;
        }
    }

    /// The REU's bus access: the C64's memory map, except $00/$01, where the
    /// REU reaches the RAM, not the CPU port (VICE bug 1965, REU/cpuport).
    fn dma_read(&mut self, addr: u16) -> u8 {
        if addr < 2 { self.ram[addr as usize] } else { self.mem_read(addr) }
    }
    fn dma_write(&mut self, addr: u16, v: u8) {
        if addr < 2 { self.ram[addr as usize] = v } else { self.mem_write(addr, v) }
    }

    fn reu_dma(&mut self) {
        let Some(mut r) = self.reu.take() else { return };
        let (mut host, mut ra, hs, rs, mut len, ty) = r.start();
        // the REU's registers don't answer while it runs (it is out of the System meanwhile)
        let (mut delay, mut last) = (0u32, false);
        match ty {
            0 => {
                // C64 -> REU
                let mut v = 0;
                while len > 0 {
                    v = self.dma_read(host);
                    self.reu_post_read();
                    r.store(ra, v);
                    host = host.wrapping_add(hs);
                    ra = r.step_reu(ra, rs);
                    len -= 1;
                }
                r.finish(host, ra, 1, crate::reu::ST_END_OF_BLOCK);
                r.floating = v;
            }
            1 => {
                // REU -> C64
                while len > 0 {
                    let v = r.load(ra);
                    r.floating = v;
                    self.dma_write(host, v);
                    self.reu_post_write(&mut delay, &mut last);
                    host = host.wrapping_add(hs);
                    ra = r.step_reu(ra, rs);
                    len -= 1;
                }
                if last {
                    self.reu_post_read();
                }
                r.finish(host, ra, 1, crate::reu::ST_END_OF_BLOCK);
                r.floating = r.load(ra);
            }
            2 => {
                // swap
                while len > 0 {
                    let from_reu = r.load(ra);
                    let from_c64 = self.dma_read(host);
                    self.reu_post_read();
                    r.store(ra, from_c64);
                    self.dma_write(host, from_reu);
                    self.reu_post_write(&mut delay, &mut last);
                    host = host.wrapping_add(hs);
                    ra = r.step_reu(ra, rs);
                    len -= 1;
                }
                if last {
                    self.reu_post_read();
                }
                r.finish(host, ra, 1, crate::reu::ST_END_OF_BLOCK);
            }
            _ => {
                // verify
                let mut st = 0u8;
                while len > 0 {
                    let from_reu = r.load(ra);
                    let from_c64 = self.dma_read(host);
                    self.reu_post_read();
                    ra = r.step_reu(ra, rs);
                    host = host.wrapping_add(hs);
                    len -= 1;
                    if from_reu != from_c64 {
                        st |= crate::reu::ST_VERIFY_ERROR;
                        // the 17xx takes one more cycle when it stops early
                        if len >= 1 {
                            self.reu_post_read();
                        }
                        break;
                    }
                }
                if len == 0 {
                    len = 1;
                    st |= crate::reu::ST_END_OF_BLOCK;
                } else if len == 1 {
                    // a mismatch on the next-to-last byte: the last is compared too
                    if r.load(ra) == self.dma_read(host) {
                        st |= crate::reu::ST_END_OF_BLOCK;
                    }
                }
                r.finish(host, ra, len, st);
            }
        }
        self.reu = Some(r);
        self.update_irq_lines();
    }
}

impl Bus for System {
    #[inline]
    fn read_stall(&mut self, addr: u16) -> (u8, bool) {
        let before = self.stolen_cycles;
        let v = self.read(addr);
        (v, self.stolen_cycles != before)
    }
    #[inline]
    fn pc_moved(&mut self, pc: u16) {
        self.vic_pc = pc;
    }
    #[inline]
    fn read(&mut self, addr: u16) -> u8 {
        self.check_ba();
        let v = self.mem_read(addr);
        if self.watch_any {
            self.watch_check(addr, v, false);
        }
        self.clk_inc();
        v
    }
    #[inline]
    fn write(&mut self, addr: u16, val: u8) {
        if self.watch_any {
            self.watch_check(addr, val, true);
        }
        // VICE STORE: an RMW whose dummy write to $FF00 started the REU loses its real write
        if self.reu_skip_write {
            self.reu_skip_write = false;
        } else {
            self.mem_write(addr, val);
            if addr == 0xff00 && self.reu.as_mut().is_some_and(|r| r.ff00()) {
                self.reu_pending = true;
            }
        }
        self.clk_inc();
    }
    #[inline]
    fn write_dummy(&mut self, addr: u16, val: u8) {
        if self.watch_any {
            self.watch_check(addr, val, true);
        }
        // VICE STORE_DUMMY
        self.mem_write(addr, val);
        if addr == 0xff00 && self.reu.as_mut().is_some_and(|r| r.ff00()) {
            self.reu_pending = true;
            self.reu_skip_write = true;
        }
        self.clk_inc();
    }
    #[inline]
    fn fetch_opcode(&mut self, addr: u16) -> u8 {
        // x64sc's reg_pc already points here while the CPU waits on BA, and the
        // FLI-bug colour fetch reads the byte at reg_pc (colorfetchbug tests).
        self.cur_pc = addr;
        self.vic_pc = addr;
        self.check_ba();
        self.cli_steal = false;
        self.fetch_clk = self.clk;
        let v = self.mem_read(addr);
        self.cur_opcode = v;
        if self.watch_any {
            self.watch_check(addr, v, false);
        }
        self.clk_inc();
        v
    }
    fn irq_ready(&self, extra: u64) -> bool {
        self.irq_line_pending() && self.irq_delay >= 2 + extra
    }
    fn take_cli_steal(&mut self) -> bool {
        std::mem::take(&mut self.cli_steal)
    }
    fn nmi_ready(&self, extra: u64) -> bool {
        self.nmi_pending && self.nmi_delay >= 2 + extra
    }
    fn nmi_hijack(&self) -> bool {
        self.nmi_pending && self.clk >= self.nmi_clk + 2
    }
    fn nmi_ack(&mut self) {
        self.nmi_pending = false;
    }
}

/// Machine presets (as VICE's -model).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Breadbin C64: 6569 VIC-II, old 6526 CIAs.
    C64,
    /// C64C: 8565 VIC-II, 6526A CIAs (VICE's default).
    C64C,
    /// NTSC breadbin C64: 6567R8 VIC-II (65 cycles, 263 lines), 6526, 6581.
    C64Ntsc,
    /// NTSC C64C: 8562 VIC-II, 6526A, 8580.
    C64CNtsc,
    /// Early NTSC C64: 6567R56A VIC-II (64 cycles, 262 lines), 6526, 6581.
    C64OldNtsc,
    /// PAL-N C64 (Drean, Argentina): 6572 VIC-II (65 cycles, 312 lines), 6526, 6581.
    C64PalN,
}

impl Model {
    pub fn parse(s: &str) -> Option<Model> {
        match s.to_ascii_lowercase().as_str() {
            "c64" | "c64old" | "breadbin" => Some(Model::C64),
            "c64c" | "new" | "pal" => Some(Model::C64C),
            "c64ntsc" | "ntsc" => Some(Model::C64Ntsc),
            "c64cntsc" | "newntsc" | "ntscc" => Some(Model::C64CNtsc),
            "c64oldntsc" | "oldntsc" | "ntscold" => Some(Model::C64OldNtsc),
            "c64paln" | "paln" | "pal-n" | "drean" => Some(Model::C64PalN),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Model::C64 => "c64",
            Model::C64C => "c64c",
            Model::C64Ntsc => "c64ntsc",
            Model::C64CNtsc => "c64cntsc",
            Model::C64OldNtsc => "c64oldntsc",
            Model::C64PalN => "c64paln",
        }
    }
    pub fn ntsc(self) -> bool {
        matches!(self, Model::C64Ntsc | Model::C64CNtsc | Model::C64OldNtsc)
    }
}

/// A complete machine.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct C64 {
    pub cpu: Cpu,
    pub sys: System,
}

#[derive(Debug)]
pub enum RomError {
    Size(&'static str, usize),
    Io(String),
}

impl std::fmt::Display for RomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RomError::Size(c, n) => write!(f, "the {} ROM has {} bytes, not {}", c, n, C64::rom_size(c)),
            RomError::Io(e) => f.write_str(e),
        }
    }
}

impl C64 {
    pub fn new(basic: &[u8], kernal: &[u8], chargen: &[u8]) -> Result<Self, RomError> {
        if basic.len() != 0x2000 {
            return Err(RomError::Size("basic", basic.len()));
        }
        if kernal.len() != 0x2000 {
            return Err(RomError::Size("kernal", kernal.len()));
        }
        if chargen.len() != 0x1000 {
            return Err(RomError::Size("chargen", chargen.len()));
        }
        let mut b = Box::new([0u8; 0x2000]);
        b.copy_from_slice(basic);
        let mut k = Box::new([0u8; 0x2000]);
        k.copy_from_slice(kernal);
        let mut c = Box::new([0u8; 0x1000]);
        c.copy_from_slice(chargen);
        let mut cia2 = Cia::new("CIA2");
        cia2.pa_in = 0xff;
        let sys = System {
            ram: Box::new(default_ram_pattern()),
            basic: b,
            kernal: k,
            chargen: c,
            color: Box::new([0; 0x400]),
            port: Port {
                dir: 0,
                data: 0,
                data_out: 0,
                data_read: 0,
                bit6: 0,
                bit7: 0,
                bit6_falloff: None,
                bit7_falloff: None,
            },
            vic: Vic::new(),
            cia1: Cia::new("CIA1"),
            cia2,
            sid: crate::audio::SidAudio::new(crate::sid::ChipModel::Mos8580),
            clk: 0,
            irq_sources: 0,
            irq_clk: 0,
            irq_delay: 0,
            irq_released_clk: 0,
            nmi_sources: 0,
            nmi_pending: false,
            nmi_clk: 0,
            nmi_delay: 0,
            fetch_clk: 0,
            cur_opcode: 0,
            stolen_cycles: 0,
            keys: [0; 8],
            joy: [0; 2],
            restore_down: false,
            watch: Box::new([0; 0x10000]),
            watch_any: false,
            watch_hits: Vec::new(),
            watch_stop: false,
            cur_pc: 0,
            vic_pc: 0,
            drive: None,
            cart: None,
            reu: None,
            georam: None,
            ports: Default::default(),
            sid2: None,
            sid2_addr: 0xd420,
            reu_pending: false,
            reu_skip_write: false,
            cli_steal: false,
            tape: Default::default(),
            userport: Userport::None,
            old_port_motor: 0,
            old_port_write: 0,
            stealing: false,
            iec: Iec::default(),
            old_cia2_pa: 0xff,
            drive_lockstep: false,
            debugcart: false,
            debugcart_hit: None,
        };
        let mut m = C64 { cpu: Cpu::new(), sys };
        m.sys.update_port();
        m.hard_reset();
        Ok(m)
    }

    /// A machine with the ROMs of a source: a folder, or `open` / `open:DIR`
    /// for the built-in ones (see `openroms`).
    pub fn from_dir(dir: &str) -> Result<Self, RomError> {
        let basic = Self::rom_from_dir(dir, "basic")?;
        let kernal = Self::rom_from_dir(dir, "kernal")?;
        let chargen = Self::rom_from_dir(dir, "chargen")?;
        if crate::openroms::mixed(&basic, &kernal) {
            return Err(RomError::Io(format!("the BASIC and KERNAL in {} are from different ROM sets (one is Open ROMs, the other isn't)", dir)));
        }
        Self::new(&basic, &kernal, &chargen)
    }

    /// The ROM files in a folder that can serve as `chip` (basic, kernal,
    /// chargen, dos1541), best first: the standard names (VICE's first), then
    /// any file starting with the chip's name that has its size (a patched
    /// `kernal-901227-03_VERA.bin`, a JiffyDOS kernal, a 1541-II DOS), in name
    /// order. The first is the one used unless another is picked.
    /// (Of a source `open:DIR`, the files in DIR; the built-in ROMs are not files.)
    pub fn rom_candidates(dir: &str, chip: &str) -> Vec<std::path::PathBuf> {
        let dir = crate::openroms::source(dir).1;
        if dir.is_empty() {
            return Vec::new();
        }
        let (names, prefixes, size): (&[&str], &[&str], u64) = match chip {
            "basic" => (&["basic-901226-01.bin", "basic", "basic.bin"], &["basic"], 0x2000),
            "kernal" => (&["kernal-901227-03.bin", "kernal", "kernal.bin"], &["kernal"], 0x2000),
            "chargen" => (&["chargen-901225-01.bin", "chargen", "chargen.bin"], &["chargen"], 0x1000),
            "dos1541" => (
                &["dos1541-325302-01_901229-05.bin", "dos1541-325302-01+901229-05.bin", "dos1541-901229-05.bin", "dos1541.bin", "dos1541", "1541.bin"],
                &["dos1541", "1541"],
                0x4000,
            ),
            "dos1581" => (&["dos1581-318045-02.bin", "dos1581.bin", "dos1581", "1581.bin"], &["dos1581", "1581"], 0x8000),
            _ => return Vec::new(),
        };
        let mut out: Vec<std::path::PathBuf> = names
            .iter()
            .map(|n| std::path::Path::new(dir).join(n))
            .filter(|p| p.is_file() && p.metadata().is_ok_and(|m| m.len() == size))
            .collect();
        let mut hits: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.file_name().is_some_and(|f| {
                                let f = f.to_string_lossy().to_ascii_lowercase();
                                prefixes.iter().any(|x| f.starts_with(x))
                            })
                            && p.metadata().is_ok_and(|m| m.len() == size)
                    })
                    .collect()
            })
            .unwrap_or_default();
        hits.sort();
        for h in hits {
            if !out.contains(&h) {
                out.push(h);
            }
        }
        out
    }

    /// The size a ROM chip has (0 for an unknown chip name).
    pub fn rom_size(chip: &str) -> usize {
        match chip {
            "basic" | "kernal" => 0x2000,
            "chargen" => 0x1000,
            "dos1541" => 0x4000,
            "dos1581" => 0x8000,
            _ => 0,
        }
    }

    /// The ROM a source gives for `chip`: the built-in one, or the folder's (the first of
    /// `rom_candidates`). With no 1541 DOS in the folder, the built-in one.
    pub fn rom_from_dir(dir: &str, chip: &str) -> Result<Vec<u8>, RomError> {
        let built_in = if chip == "dos1541" { !crate::openroms::dos_from_folder(dir) } else { crate::openroms::source(dir).0 };
        if let (true, Some(d)) = (built_in, crate::openroms::image(chip)) {
            return Ok(d.to_vec());
        }
        match Self::rom_candidates(dir, chip).first() {
            Some(p) => std::fs::read(p).map_err(|e| RomError::Io(format!("{}: {}", p.display(), e))),
            None if chip == "dos1541" => Ok(crate::openroms::DOS1541.to_vec()), // the built-in one
            None => Err(RomError::Io(format!(
                "no {} ROM in {} (looked for the standard names, then {}* files of {} bytes)",
                chip,
                dir,
                chip,
                Self::rom_size(chip)
            ))),
        }
    }

    /// The 1541 ROM in a ROM folder. VICE ships it as
    /// `dos1541-325302-01_901229-05.bin`, but the same chip is seen named with
    /// a `+` or shortened, so try the usual names and then any `dos1541*` file.
    pub fn drive_rom_from_dir(dir: &str) -> Result<Vec<u8>, RomError> {
        Self::rom_from_dir(dir, "dos1541")
    }

    /// The DOS ROM for a kind of drive, with a message that says what is missing.
    pub fn dos_rom(dir: &str, kind: DriveKind) -> Result<Vec<u8>, String> {
        Self::rom_from_dir(dir, kind.rom_chip()).map_err(|_| {
            let f = match kind {
                DriveKind::C1541 => "dos1541-325302-01_901229-05.bin, 16 KB",
                DriveKind::C1581 => "dos1581-318045-02.bin, 32 KB",
            };
            match crate::openroms::source(dir) {
                (true, "") => format!("the {} needs its DOS ROM ({}): put it in a folder called roms, or start with --roms open:FOLDER", kind.name(), f),
                (_, d) => format!("the {} needs its DOS ROM ({}) in {}", kind.name(), f, d),
            }
        })
    }

    /// Power-on/reset: chips reset, then the CPU runs its reset sequence.
    pub fn hard_reset(&mut self) {
        self.sys.vic.reset();
        self.sys.cia1.reset();
        self.sys.cia2.reset();
        self.sys.port.dir = 0;
        self.sys.port.data = 0;
        let old_clk = self.sys.clk;
        self.sys.clk = 0;
        self.sys.tape.reset(old_clk);
        self.sys.update_port();
        // VICE sets the port up before the datasette exists (and a reset
        // leaves it alone), so the motor line's first state starts nothing
        self.sys.old_port_motor = (self.sys.port.dir & self.sys.port.data) & 0x20;
        self.sys.old_port_write = (!self.sys.port.dir | self.sys.port.data) & 0x08;
        self.sys.sid.reset(0);
        if let Some(s) = self.sys.sid2.as_mut() {
            s.reset(0);
        }
        self.sys.ports.reset();
        if let Some(g) = self.sys.georam.as_mut() {
            g.reset();
        }
        self.sys.iec = Iec::default();
        self.sys.old_cia2_pa = 0xff;
        if let Some(c) = self.sys.cart.as_mut() {
            c.reset();
        }
        if let Some(r) = self.sys.reu.as_mut() {
            r.reset();
        }
        self.sys.reu_pending = false;
        self.sys.reu_skip_write = false;
        if let Some(d) = self.sys.drive.as_mut() {
            d.reset(0, &mut self.sys.iec);
        }
        self.cpu = Cpu::new();
        self.cpu.reset(&mut self.sys);
    }

    /// Execute one instruction (or interrupt entry).
    pub fn step(&mut self) -> Event {
        let ev = self.cpu.step(&mut self.sys);
        if self.sys.drive_lockstep {
            let clk = self.sys.clk;
            if let Some(d) = self.sys.drive.as_mut() {
                d.execute(clk, &mut self.sys.iec);
            }
        }
        ev
    }

    /// Enable a drive on device 8: a 1541 or a 1581, by the size of its DOS ROM.
    pub fn enable_drive(&mut self, rom: &[u8]) -> Result<(), String> {
        let mut d = Drive::new(rom)?;
        d.set_machine_clock(self.sys.vic.model.clock());
        d.reset(self.sys.clk, &mut self.sys.iec);
        self.sys.drive = Some(Box::new(d));
        Ok(())
    }

    /// Insert a disk image into the drive that is there.
    pub fn attach_image(&mut self, data: &[u8]) -> Result<(), String> {
        self.sys.drive.as_mut().ok_or("no drive enabled")?.attach_image(data)
    }

    /// Insert a disk image, first making device 8 the drive it needs (a .d81
    /// wants a 1581). `rom` finds a drive's DOS ROM. A drive that changes kind
    /// is a freshly switched-on one; returns true if it did.
    pub fn insert_disk(&mut self, data: &[u8], rom: impl FnOnce(DriveKind) -> Result<Vec<u8>, String>) -> Result<bool, String> {
        let need = DriveKind::for_image(data)?;
        let swap = self.sys.drive.as_ref().is_none_or(|d| d.kind() != need);
        if swap {
            let r = rom(need)?;
            self.enable_drive(&r)?;
        }
        self.attach_image(data)?;
        Ok(swap)
    }

    pub fn clk(&self) -> u64 {
        self.sys.clk
    }

    /// Select the chip set. Takes effect immediately; normally followed by a reset.
    pub fn set_model(&mut self, m: Model) {
        use crate::cia::CiaModel;
        use crate::vic::VicModel;
        use crate::sid::ChipModel;
        let (v, c, sm) = match m {
            Model::C64 => (VicModel::Mos6569, CiaModel::Mos6526, ChipModel::Mos6581),
            Model::C64C => (VicModel::Mos8565, CiaModel::Mos6526A, ChipModel::Mos8580),
            Model::C64Ntsc => (VicModel::Mos6567R8, CiaModel::Mos6526, ChipModel::Mos6581),
            Model::C64CNtsc => (VicModel::Mos8562, CiaModel::Mos6526A, ChipModel::Mos8580),
            Model::C64OldNtsc => (VicModel::Mos6567R56A, CiaModel::Mos6526, ChipModel::Mos6581),
            Model::C64PalN => (VicModel::Mos6572, CiaModel::Mos6526, ChipModel::Mos6581),
        };
        self.sys.cia1.model = c;
        self.sys.cia2.model = c;
        self.set_vic_model(v);
        // VICE SidModel 99: per machine model
        if self.sys.sid.model() != sm || self.sys.sid.clock != v.clock() {
            self.sys.sid.clock = v.clock();
            self.sys.sid.configure(sm);
            self.retune_sid2(Some(sm));
        }
    }

    /// The machine preset matching the current chips.
    pub fn model(&self) -> Model {
        use crate::vic::VicModel;
        match self.sys.vic.model {
            VicModel::Mos6569 => Model::C64,
            VicModel::Mos8565 => Model::C64C,
            VicModel::Mos6567R8 => Model::C64Ntsc,
            VicModel::Mos8562 => Model::C64CNtsc,
            VicModel::Mos6567R56A => Model::C64OldNtsc,
            VicModel::Mos6572 => Model::C64PalN,
        }
    }

    /// After the first SID was set up anew: the second follows its clock and
    /// sample grid (and its model, if given).
    fn retune_sid2(&mut self, model: Option<crate::sid::ChipModel>) {
        if let Some(old) = self.sys.sid2.take() {
            let mut s = self.sys.sid.twin(model.unwrap_or(old.model()));
            s.regs = old.regs;
            for i in 0..=0x18 {
                s.sid.write(i, s.regs[i as usize] as u32);
            }
            self.sys.sid2 = Some(Box::new(s));
        }
    }

    /// Switch only the VIC-II, and with it the machine's video standard:
    /// CPU clock (SID, 1541 sync), TOD mains frequency, raster timing.
    pub fn set_vic_model(&mut self, v: crate::vic::VicModel) {
        let standard_changed = self.sys.vic.model.ntsc() != v.ntsc() || self.sys.vic.model.cycles_per_line() != v.cycles_per_line();
        self.sys.vic.set_model(v);
        self.sys.sid.reset_lag = v.cycles_per_line() as u64;
        self.sys.cia1.set_timing(v.clock(), v.power_freq());
        self.sys.cia2.set_timing(v.clock(), v.power_freq());
        if let Some(d) = self.sys.drive.as_mut() {
            d.set_machine_clock(v.clock());
        }
        if standard_changed && self.sys.sid.clock != v.clock() {
            self.sys.sid.clock = v.clock();
            let sm = self.sys.sid.model();
            self.sys.sid.configure(sm);
            self.retune_sid2(None);
        }
    }
}

/// x64sc 3.7.1's power-on RAM pattern (ram.c ram_init_with_pattern with its
/// C64 defaults: value offset 2, start $00, invert every 4 bytes, pattern
/// invert $FF every 16 KB), without its 1-in-4096 random bit flips so runs
/// stay repeatable: $00 $00 $FF $FF $FF $FF $00 $00 ..., inverted in the
/// second and fourth 16 KB.
pub fn default_ram_pattern() -> [u8; 0x10000] {
    let mut r = [0u8; 0x10000];
    for (i, b) in r.iter_mut().enumerate() {
        let j = if ((i + 2) / 4) & 1 == 1 { 0xff } else { 0x00 };
        let k = if (i / 16384) & 1 == 1 { 0xff } else { 0x00 };
        *b = j ^ k;
    }
    r
}

/// A device on the user port (VICE userport devices).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Userport {
    #[default]
    None,
    /// VICE userport_4bit_sampler: while PA2 is low, the top four bits of an
    /// 8-bit sample on PB4-7 (PB0-3 read 0)
    Sampler4,
    /// VICE userport_8bss, the 8-bit stereo sampler (two ADC0820s): the
    /// sample on PB0-7, PA3 choosing the channel (1 = channel 1). VERA64's
    /// feed is mono, so both channels carry it
    Sampler8,
}

impl Userport {
    pub fn name(self) -> &'static str {
        match self {
            Userport::None => "none",
            Userport::Sampler4 => "sampler4",
            Userport::Sampler8 => "sampler8",
        }
    }
}

impl System {
    /// What the user-port device puts on PB0-7 now ($FF where it drives nothing).
    fn userport_pb(&mut self) -> u8 {
        let clk = self.clk;
        // VICE's sampler with no file: $80 (silence)
        let level = |s: &mut Self| s.sid.input_level(clk).unwrap_or(0x80);
        match self.userport {
            Userport::None => 0xff,
            Userport::Sampler4 => {
                if self.cia2.pa_out() & 0x04 == 0 {
                    level(self) & 0xf0
                } else {
                    0xff
                }
            }
            Userport::Sampler8 => level(self),
        }
    }
}
