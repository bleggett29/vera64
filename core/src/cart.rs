//! Cartridges: .crt images and the banking hardware of the common types,
//! following VICE's c64/cart code.
//!
//! The expansion port's EXROM and GAME lines pick the memory map together with
//! the CPU port (see `System::mem_config`); ROML is $8000-$9FFF, ROMH is
//! $A000-$BFFF (16K) or $E000-$FFFF (Ultimax); IO1/IO2 are $DE00/$DF00.
//
// Copyright (C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
// Licensed under the GNU General Public License v3 or later.

use serde::{Deserialize, Serialize};

/// The CRT hardware types handled here (VICE/CCS64 numbering).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 0: 8K, 16K or Ultimax, no banking (lines from the header)
    Normal,
    /// 4: Simons' BASIC (IO1 read → 8K, IO1 write → 16K)
    SimonsBasic,
    /// 5: Ocean type A/B
    Ocean,
    /// 7: Fun Play / Power Play
    FunPlay,
    /// 8: Super Games
    SuperGames,
    /// 10: Epyx FastLoad (ROM on while the "capacitor" is discharged)
    EpyxFastload,
    /// 15: C64 Game System / System 3
    GameSystem,
    /// 17: Dinamic
    Dinamic,
    /// 19: Magic Desk / Domark / HES Australia
    MagicDesk,
    /// 32: EasyFlash (two 29F040 flash chips, 256 bytes of RAM at $DF00)
    EasyFlash,
    /// 1: Action Replay 4.2/5/6 (freezer: 32 KB ROM, 8 KB RAM)
    ActionReplay,
    /// 9: Atomic Power / Nordic Power (freezer: 32 KB ROM, 8 KB RAM, RAM at $A000)
    AtomicPower,
    /// 36: Retro Replay / Nordic Replay (freezer: 64 KB of its flash ROM, 32 KB RAM)
    RetroReplay,
    /// 3: The Final Cartridge III (and III+): 4 (16) banks of 16 KB, register at $DFFF, freezer
    FinalIII,
    /// 53: Pagefox (64 KB ROM in two EPROMs, 32 KB RAM, 16K game mode,
    /// write-only register at $DE80-$DEFF)
    Pagefox,
}

impl Kind {
    pub fn from_id(id: u16) -> Option<Kind> {
        Some(match id {
            0 => Kind::Normal,
            4 => Kind::SimonsBasic,
            5 => Kind::Ocean,
            7 => Kind::FunPlay,
            8 => Kind::SuperGames,
            10 => Kind::EpyxFastload,
            15 => Kind::GameSystem,
            17 => Kind::Dinamic,
            19 => Kind::MagicDesk,
            32 => Kind::EasyFlash,
            1 => Kind::ActionReplay,
            9 => Kind::AtomicPower,
            36 => Kind::RetroReplay,
            3 => Kind::FinalIII,
            53 => Kind::Pagefox,
            _ => return None,
        })
    }
    pub fn id(self) -> u16 {
        match self {
            Kind::Normal => 0,
            Kind::SimonsBasic => 4,
            Kind::Ocean => 5,
            Kind::FunPlay => 7,
            Kind::SuperGames => 8,
            Kind::EpyxFastload => 10,
            Kind::GameSystem => 15,
            Kind::Dinamic => 17,
            Kind::MagicDesk => 19,
            Kind::EasyFlash => 32,
            Kind::ActionReplay => 1,
            Kind::AtomicPower => 9,
            Kind::RetroReplay => 36,
            Kind::FinalIII => 3,
            Kind::Pagefox => 53,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Normal => "Normal",
            Kind::SimonsBasic => "Simons' BASIC",
            Kind::Ocean => "Ocean",
            Kind::FunPlay => "Fun Play",
            Kind::SuperGames => "Super Games",
            Kind::EpyxFastload => "Epyx FastLoad",
            Kind::GameSystem => "C64 Game System",
            Kind::Dinamic => "Dinamic",
            Kind::MagicDesk => "Magic Desk",
            Kind::EasyFlash => "EasyFlash",
            Kind::ActionReplay => "Action Replay",
            Kind::AtomicPower => "Atomic Power",
            Kind::RetroReplay => "Retro Replay",
            Kind::FinalIII => "Final Cartridge III",
            Kind::Pagefox => "Pagefox",
        }
    }
}

/// VICE's cartridge modes (CMODE_*).
const M8K: u8 = 0;
const M16K: u8 = 1;
const MRAM: u8 = 2;
const MULTIMAX: u8 = 3;

/// One AM29F040B (512 KB) flash chip (see the impl below).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Flash {
    pub data: Vec<u8>,
    state: FlashState,
    base_state: FlashState,
    /// last programmed byte, or the erase status being toggled (DQ6)
    program_byte: u8,
    /// sectors waiting to be erased (8 sectors of 64 KB)
    erase_mask: u8,
    last_read: u8,
    /// when the running erase step finishes (VICE's erase alarm)
    alarm: Option<u64>,
    pub dirty: bool,
    /// which chip: false = AM29F040B (EasyFlash), true = AM29F010 (Retro Replay)
    #[serde(default)]
    f010: bool,
}

/// flash040core.c's states.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum FlashState {
    Read,
    Magic1,
    Magic2,
    Autoselect,
    ByteProgram,
    ByteProgramError,
    EraseMagic1,
    EraseMagic2,
    EraseSelect,
    ChipErase,
    SectorErase,
    SectorEraseTimeout,
    SectorEraseSuspend,
}

/// AM29F040B as VICE models it (FLASH040_TYPE_B): erase timing in CPU cycles.
const ERASE_SECTOR_TIMEOUT: u64 = 50;
const ERASE_SECTOR: u64 = 1_000_000;
const ERASE_CHIP: u64 = 8_000_000;

/// AM29F040B flash chip, ported from VICE's flash040core.c: the command state
/// machine, autoselect, byte programming (instant, as in VICE; DQ7/DQ6/DQ5
/// status when a bit can't be programmed), sector erase with its 50-cycle
/// window for more sectors and 1,000,000 cycles per sector, chip erase in
/// 8,000,000 cycles, erase suspend/resume, and the status read while an
/// erase runs (DQ6 toggling on every read, DQ3 the erase timer).
impl Flash {
    fn new(data: Vec<u8>) -> Flash {
        Flash { data, state: FlashState::Read, base_state: FlashState::Read, program_byte: 0, erase_mask: 0, last_read: 0, alarm: None, dirty: false, f010: false }
    }

    /// An AM29F010 (128 KB, 8 sectors of 16 KB; VICE's FLASH040_TYPE_010).
    #[allow(dead_code)] // for the Retro Replay's flash mode (its jumper), not wired up yet
    fn new_010(data: Vec<u8>) -> Flash {
        Flash { f010: true, ..Flash::new(data) }
    }

    fn magic1(&self, a: usize) -> bool {
        if self.f010 { a & 0x7fff == 0x5555 } else { a & 0x7ff == 0x555 }
    }
    fn magic2(&self, a: usize) -> bool {
        if self.f010 { a & 0x7fff == 0x2aaa } else { a & 0x7ff == 0x2aa }
    }
    fn sector_shift(&self) -> u32 {
        if self.f010 { 14 } else { 16 }
    }
    fn sector_of(&self, a: usize) -> u32 {
        ((a & if self.f010 { 0x1c000 } else { 0x70000 }) >> self.sector_shift()) as u32
    }
    fn t_timeout(&self) -> u64 {
        if self.f010 { 80 } else { ERASE_SECTOR_TIMEOUT }
    }
    fn t_chip(&self) -> u64 {
        if self.f010 { 1_000_000 } else { ERASE_CHIP }
    }

    /// Is an erase running (or suspended)?
    pub fn busy(&self) -> bool {
        matches!(self.state, FlashState::ChipErase | FlashState::SectorErase | FlashState::SectorEraseTimeout | FlashState::SectorEraseSuspend)
    }

    /// erase_alarm_handler for every alarm due before an access at `clk`. x64sc
    /// dispatches alarms in CLK_INC, after the cycle's access, so one due at c fires
    /// after the access at c, and reschedules from c.
    fn run_alarms(&mut self, clk: u64) {
        self.run_due(clk.saturating_sub(1), None);
    }

    /// The CPU sat out a BA steal and reads at `to`. x64sc's steal loop runs the
    /// clock without dispatching, so alarms due before `from` fired on time, and
    /// those due in from..=to fire at `to`, before the read, rescheduling from `to`.
    pub fn stall(&mut self, from: u64, to: u64) {
        if self.alarm.is_some_and(|t| t <= to) {
            self.run_due(from.saturating_sub(1), None);
            self.run_due(to, Some(to));
        }
    }

    /// Fire alarms due by `limit`; VICE reschedules from maincpu_clk at dispatch,
    /// which is the alarm's own cycle unless `late` says otherwise.
    fn run_due(&mut self, limit: u64, late: Option<u64>) {
        while let Some(due) = self.alarm.filter(|&t| t <= limit) {
            let at = late.unwrap_or(due);
            self.alarm = None;
            match self.state {
                FlashState::SectorEraseTimeout => {
                    self.alarm = Some(at + ERASE_SECTOR);
                    self.state = FlashState::SectorErase;
                }
                FlashState::SectorErase => {
                    if self.erase_mask != 0 {
                        let i = self.erase_mask.trailing_zeros() as usize;
                        let n = self.data.len();
                        let sz = 1usize << self.sector_shift();
                        for b in &mut self.data[(i * sz).min(n)..((i + 1) * sz).min(n)] {
                            *b = 0xff;
                        }
                        self.dirty = true;
                        self.erase_mask &= !(1 << i);
                    }
                    if self.erase_mask != 0 {
                        self.alarm = Some(at + ERASE_SECTOR);
                    } else {
                        self.state = self.base_state;
                    }
                }
                FlashState::ChipErase => {
                    self.data.iter_mut().for_each(|b| *b = 0xff);
                    self.dirty = true;
                    self.state = self.base_state;
                }
                _ => {}
            }
        }
    }

    fn erase_status(&mut self) -> u8 {
        let mut v = self.program_byte;
        self.program_byte ^= 0x40; // DQ6 toggles on every read
        if self.state != FlashState::SectorEraseTimeout {
            v |= 0x08; // DQ3: the erase has started
        }
        v
    }

    fn read(&mut self, a: usize, clk: u64) -> u8 {
        self.run_alarms(clk);
        let v = match self.state {
            FlashState::Autoselect => match a & 0xff {
                0 => 0x01, // AMD
                1 => if self.f010 { 0x20 } else { 0xa4 }, // 29F010 / 29F040
                2 => 0x00, // sector not protected
                _ => self.data.get(a).copied().unwrap_or(0xff),
            },
            FlashState::ByteProgramError => {
                // DQ7 = inverse of the data, DQ6 toggles every 2 cycles, DQ5 = timeout
                ((self.program_byte ^ 0x80) & 0x80) | (((clk & 2) as u8) << 5) | 0x20
            }
            FlashState::SectorEraseSuspend | FlashState::ChipErase | FlashState::SectorErase | FlashState::SectorEraseTimeout => self.erase_status(),
            // a read in the middle of a command sequence doesn't reset it
            _ => self.data.get(a).copied().unwrap_or(0xff),
        };
        self.last_read = v;
        v
    }

    /// The data, with no side effects (debugger).
    pub fn peek(&self, a: usize) -> u8 {
        self.data.get(a).copied().unwrap_or(0xff)
    }

    fn write(&mut self, a: usize, v: u8, clk: u64) {
        self.run_alarms(clk);
        use FlashState::*;
        match self.state {
            Read => {
                if self.magic1(a) && v == 0xaa {
                    self.state = Magic1;
                }
            }
            Magic1 => self.state = if self.magic2(a) && v == 0x55 { Magic2 } else { self.base_state },
            Magic2 => {
                if self.magic1(a) {
                    match v {
                        0x90 => {
                            self.state = Autoselect;
                            self.base_state = Autoselect;
                        }
                        0xf0 => {
                            self.state = Read;
                            self.base_state = Read;
                        }
                        0xa0 => self.state = ByteProgram,
                        0x80 => self.state = EraseMagic1,
                        _ => self.state = self.base_state,
                    }
                } else {
                    self.state = self.base_state;
                }
            }
            ByteProgram => {
                let old = self.data.get(a).copied().unwrap_or(0xff);
                let new = old & v; // programming only clears bits
                self.program_byte = v;
                if let Some(b) = self.data.get_mut(a) {
                    *b = new;
                }
                self.dirty = true;
                // the byte program time is short enough to ignore (VICE)
                self.state = if new == v { self.base_state } else { ByteProgramError };
            }
            EraseMagic1 => self.state = if self.magic1(a) && v == 0xaa { EraseMagic2 } else { self.base_state },
            EraseMagic2 => self.state = if self.magic2(a) && v == 0x55 { EraseSelect } else { self.base_state },
            EraseSelect => {
                if self.magic1(a) && v == 0x10 {
                    self.state = ChipErase;
                    self.program_byte = 0;
                    self.alarm = Some(clk + self.t_chip());
                } else if v == 0x30 {
                    self.erase_mask |= 1 << self.sector_of(a);
                    self.program_byte = 0;
                    self.state = SectorEraseTimeout;
                    self.alarm = Some(clk + self.t_timeout());
                } else {
                    self.state = self.base_state;
                }
            }
            SectorEraseTimeout => {
                if v == 0x30 {
                    // another sector, inside the 50-cycle window
                    self.erase_mask |= 1 << self.sector_of(a);
                } else {
                    self.state = self.base_state;
                    self.erase_mask = 0;
                    self.alarm = None;
                }
            }
            SectorErase => {
                if v == 0xb0 {
                    self.state = SectorEraseSuspend;
                    self.alarm = None;
                }
            }
            SectorEraseSuspend => {
                if v == 0x30 {
                    self.state = SectorErase;
                    self.alarm = Some(clk + ERASE_SECTOR);
                }
            }
            ByteProgramError | Autoselect => {
                if self.magic1(a) && v == 0xaa {
                    self.state = Magic1;
                }
                if v == 0xf0 {
                    self.state = Read;
                    self.base_state = Read;
                }
            }
            ChipErase => {}
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Cart {
    pub kind: Kind,
    pub name: String,
    /// 8 KB banks for ROML and ROMH (bank n at n * $2000)
    roml: Vec<u8>,
    romh: Vec<u8>,
    banks: usize,
    bank_l: usize,
    bank_h: usize,
    /// lines as the cartridge drives them: true = asserted (low)
    pub exrom: bool,
    pub game: bool,
    /// the header's lines, for type 0
    hdr_exrom: bool,
    hdr_game: bool,
    reg: u8,
    reg2: u8,
    latched: bool,
    epyx_until: u64,
    io2_ram: Vec<u8>,
    flash_l: Option<Flash>,
    flash_h: Option<Flash>,
    /// ROMH data mirrors ROML (Ocean type A)
    romh_is_roml: bool,
    /// the header's hardware revision (Retro Replay: 1 = Nordic Replay)
    revision: u8,
    /// freezers: the cartridge's RAM ("export RAM"), RAM at ROML / at $A000
    ram: Vec<u8>,
    export_ram: bool,
    ram_a000: bool,
    /// freezers: registers still writable (cleared by the "disable" bit)
    active: bool,
    /// Retro Replay: frozen until bit 6 of $DE00 acknowledges it
    frozen: bool,
    /// the mode the VIC-II sees in phi1 (CMODE); freezers differ from the CPU's
    phi1: u8,
    /// the cartridge pulls NMI (freeze)
    pub nmi: bool,
    /// Retro Replay $DE01: written once, AllowBank (2), NoFreeze, REU map (0x40)
    write_once: bool,
    allow_bank: u8,
    no_freeze: bool,
    reu_mapping: u8,
    /// Retro Replay's GAME/EXROM mode (CMODE)
    cmode: u8,
    /// the freeze button: stage (1 = pressed, waiting; 2 = NMI on, switching) and when
    freeze_step: u8,
    pub freeze_at: u64,
    /// Retro Replay reports the button held for a while
    button_until: u64,
    /// what the VIC-II last put on the bus (open-bus reads), set before each access
    #[serde(skip)]
    pub bus: u8,
}

/// VICE's cartridge RAM power-on pattern (ram_init_with_pattern with start $FF,
/// value_invert 2, value_offset 1, pattern_invert $100), as AR, AP, RR and
/// EasyFlash use it.
fn cart_ram_pattern(n: usize) -> Vec<u8> {
    (0..n)
        .map(|o| {
            let j = if ((o + 1) / 2) & 1 != 0 { 0xff } else { 0 };
            let k = if (o / 0x100) & 1 != 0 { 0xff } else { 0 };
            0xffu8 ^ j ^ k
        })
        .collect()
}

/// VICE pagefox.c's RAM init (start $FF, invert every 2 bytes from offset 1,
/// pattern invert $FF every 256 bytes, no random bits).
fn pagefox_ram_pattern() -> Vec<u8> {
    (0..0x8000usize)
        .map(|i| {
            let j = if ((i + 1) / 2) & 1 == 1 { 0xff } else { 0x00 };
            let k = if (i / 0x100) & 1 == 1 { 0xff } else { 0x00 };
            0xff ^ j ^ k
        })
        .collect()
}

fn be16(d: &[u8], o: usize) -> usize {
    (d[o] as usize) << 8 | d[o + 1] as usize
}
fn be32(d: &[u8], o: usize) -> usize {
    (d[o] as usize) << 24 | (d[o + 1] as usize) << 16 | (d[o + 2] as usize) << 8 | d[o + 3] as usize
}

impl Cart {
    /// Read a .crt image.
    pub fn from_crt(d: &[u8]) -> Result<Cart, String> {
        if d.len() < 0x40 || &d[..16] != b"C64 CARTRIDGE   " {
            return Err("not a .crt file (no \"C64 CARTRIDGE\" header)".into());
        }
        let hlen = be32(d, 0x10).max(0x40);
        let id = be16(d, 0x16) as u16;
        let kind = Kind::from_id(id).ok_or(format!("cartridge type {} isn't supported yet", id))?;
        let exrom_line = d[0x18];
        let game_line = d[0x19];
        let name: String = d[0x20..0x40].iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
        let mut chips = Vec::new();
        let mut o = hlen;
        while o + 0x10 <= d.len() {
            if &d[o..o + 4] != b"CHIP" {
                return Err(format!("bad CHIP packet at offset {}", o));
            }
            let plen = be32(d, o + 4);
            let bank = be16(d, o + 0x0a);
            let load = be16(d, o + 0x0c);
            let size = be16(d, o + 0x0e);
            let data = d.get(o + 0x10..o + 0x10 + size).ok_or("CHIP packet runs past the end of the file")?;
            chips.push((bank, load, data.to_vec()));
            if plen < 0x10 {
                return Err("bad CHIP packet length".into());
            }
            o += plen;
        }
        if chips.is_empty() {
            return Err("the .crt has no CHIP packets".into());
        }
        let maxbank = chips.iter().map(|c| if kind == Kind::FunPlay { ((c.0 >> 3) & 7) | ((c.0 & 1) << 3) } else { c.0 }).max().unwrap_or(0);
        let banks = match kind {
            Kind::EasyFlash => 64,
            _ => (maxbank + 1).next_power_of_two(),
        };
        let mut roml = vec![0xff; banks * 0x2000];
        let mut romh = vec![0xff; banks * 0x2000];
        for (bank, load, data) in &chips {
            // Fun Play's CRT files number banks like its register bits
            let bank = if kind == Kind::FunPlay { ((bank >> 3) & 7) | ((bank & 1) << 3) } else { *bank };
            let b = bank % banks;
            match (*load, data.len()) {
                (0x8000, 0x4000) => {
                    roml[b * 0x2000..b * 0x2000 + 0x2000].copy_from_slice(&data[..0x2000]);
                    romh[b * 0x2000..b * 0x2000 + 0x2000].copy_from_slice(&data[0x2000..]);
                }
                (0x8000, n) if n <= 0x2000 => roml[b * 0x2000..b * 0x2000 + n].copy_from_slice(data),
                (0xa000, n) | (0xe000, n) if n <= 0x2000 => {
                    // Ultimax carts with 4 KB at $F000
                    let off = if *load == 0xe000 && n == 0x1000 { 0x1000 } else { 0 };
                    romh[b * 0x2000 + off..b * 0x2000 + off + n].copy_from_slice(data)
                }
                (0xf000, n) if n <= 0x1000 => romh[b * 0x2000 + 0x1000..b * 0x2000 + 0x1000 + n].copy_from_slice(data),
                (l, n) => return Err(format!("CHIP bank {} at ${:04X} size ${:X} doesn't fit a {} cartridge", bank, l, n, kind.name())),
            }
        }
        let mut c = Cart {
            kind,
            name,
            roml,
            romh,
            banks,
            bank_l: 0,
            bank_h: 0,
            exrom: exrom_line == 0,
            game: game_line == 0,
            hdr_exrom: exrom_line == 0,
            hdr_game: game_line == 0,
            reg: 0,
            reg2: 0,
            latched: false,
            epyx_until: 0,
            io2_ram: cart_ram_pattern(256),
            flash_l: None,
            flash_h: None,
            romh_is_roml: false,
            revision: d[0x1a],
            ram: match kind {
                Kind::ActionReplay | Kind::AtomicPower => cart_ram_pattern(0x2000),
                Kind::RetroReplay => cart_ram_pattern(0x8000),
                Kind::Pagefox => pagefox_ram_pattern(),
                _ => Vec::new(),
            },
            export_ram: false,
            ram_a000: false,
            active: true,
            frozen: false,
            phi1: M8K,
            nmi: false,
            write_once: false,
            allow_bank: 0,
            no_freeze: false,
            reu_mapping: 0,
            cmode: M8K,
            freeze_step: 0,
            freeze_at: u64::MAX,
            button_until: 0,
            bus: 0,
        };
        if matches!(kind, Kind::ActionReplay | Kind::AtomicPower) {
            // VICE copies the ROM to both ROML and ROMH banks
            c.romh_is_roml = true;
        }
        if kind == Kind::EasyFlash {
            let l = std::mem::take(&mut c.roml);
            let mut h = std::mem::take(&mut c.romh);
            // like VICE: a cartridge carrying EAPI gets VICE's AM29F040 driver in its place
            if &h[0x1800..0x1804] == b"eapi" {
                h[0x1800..0x1b00].copy_from_slice(&crate::eapi::EAPI_AM29F040);
            }
            c.flash_l = Some(Flash::new(l));
            c.flash_h = Some(Flash::new(h));
        }
        if kind == Kind::Ocean {
            // type A (up to 256 KB) runs in 16K mode with ROMH = the ROML bank; type B (512 KB) in 8K
            c.romh_is_roml = true;
            // 256 KB images may give banks 16-31 as $A000 chips: fold them into the ROML list
            let mut any_a000 = false;
            for (bank, load, data) in &chips {
                if *load == 0xa000 {
                    any_a000 = true;
                    let b = *bank % banks;
                    c.roml[b * 0x2000..b * 0x2000 + data.len()].copy_from_slice(data);
                }
            }
            let _ = any_a000;
        }
        c.reset();
        Ok(c)
    }

    /// Size of the ROM in KB.
    pub fn size_kb(&self) -> usize {
        self.banks * if self.romh.iter().any(|&b| b != 0xff) || self.flash_h.is_some() { 16 } else { 8 }
    }

    fn mode(&mut self, m: u8) {
        let (e, g) = match m {
            M8K => (true, false),
            M16K => (true, true),
            MULTIMAX => (false, true),
            _ => (false, false),
        };
        self.exrom = e;
        self.game = g;
    }

    /// The cartridge's power-on state (also on the C64's reset line).
    /// The CPU waited out a BA steal from `from` and reads at `to` (flash alarms).
    #[inline]
    pub fn stall(&mut self, from: u64, to: u64) {
        if let Some(f) = self.flash_l.as_mut() {
            f.stall(from, to);
        }
        if let Some(f) = self.flash_h.as_mut() {
            f.stall(from, to);
        }
    }

    pub fn reset(&mut self) {
        self.bank_l = 0;
        self.bank_h = 0;
        self.reg = 0;
        self.reg2 = 0;
        self.latched = false;
        self.epyx_until = 0;
        match self.kind {
            Kind::Normal => {
                self.exrom = self.hdr_exrom;
                self.game = self.hdr_game;
            }
            Kind::SimonsBasic => self.mode(M16K),
            Kind::Ocean => self.mode(if self.banks * 8 >= 512 { M8K } else { M16K }),
            Kind::FunPlay | Kind::GameSystem | Kind::Dinamic | Kind::MagicDesk => self.mode(M8K),
            Kind::SuperGames => self.mode(M16K),
            Kind::EpyxFastload => self.mode(MRAM),
            Kind::EasyFlash => {
                // jumper off, mode register 0: Ultimax, so the cart's reset vector boots
                self.mode(MULTIMAX);
                // the flash chips aren't reset (VICE: an erase carries on through a reset)
            }
            Kind::ActionReplay | Kind::AtomicPower | Kind::RetroReplay => self.freezer_reset(),
            // VICE pagefox_config_init: register = 0 (on, EPROM "79", bank 0)
            Kind::Pagefox => self.pagefox_write(0),
            Kind::FinalIII => {
                // VICE final_v3_config_init: 16K, register visible
                self.active = true;
                self.nmi = false;
                self.freeze_step = 0;
                self.freeze_at = u64::MAX;
                self.config(M16K, M16K, 0, false, false);
            }
        }
    }

    /// Called before every access: the Epyx capacitor charging up.
    #[inline]
    pub fn tick(&mut self, clk: u64) {
        if self.kind == Kind::EpyxFastload && self.exrom && clk >= self.epyx_until {
            self.mode(MRAM);
        }
    }

    fn epyx_touch(&mut self, clk: u64) {
        self.epyx_until = clk + 512;
        self.mode(M8K);
    }

    pub fn roml_read(&mut self, addr: u16, clk: u64) -> u8 {
        let a = self.bank_l * 0x2000 + (addr & 0x1fff) as usize;
        match self.kind {
            Kind::ActionReplay | Kind::AtomicPower | Kind::RetroReplay => self.freezer_roml(addr),
            Kind::EasyFlash => self.flash_l.as_mut().map(|f| f.read(a, clk)).unwrap_or(0xff),
            Kind::EpyxFastload => {
                self.epyx_touch(clk);
                self.roml[(addr & 0x1fff) as usize]
            }
            Kind::Pagefox if self.pagefox_ram_on() => self.ram[self.pagefox_ram_index(addr, 0)],
            _ => self.roml.get(a).copied().unwrap_or(0xff),
        }
    }

    pub fn romh_read(&mut self, addr: u16, clk: u64) -> u8 {
        let a = self.bank_h * 0x2000 + (addr & 0x1fff) as usize;
        match self.kind {
            Kind::AtomicPower | Kind::RetroReplay => self.freezer_romh(addr),
            Kind::EasyFlash => self.flash_h.as_mut().map(|f| f.read(a, clk)).unwrap_or(0xff),
            Kind::Pagefox if self.pagefox_ram_on() => self.ram[self.pagefox_ram_index(addr, 0x2000)],
            _ if self.romh_is_roml => self.roml.get(self.bank_l * 0x2000 + (addr & 0x1fff) as usize).copied().unwrap_or(0xff),
            _ => self.romh.get(a).copied().unwrap_or(0xff),
        }
    }

    /// What the VIC-II sees of ROMH in Ultimax mode ($x000-$xFFF with A12/A13 set → ROMH $1000-$1FFF).
    pub fn vic_romh(&self) -> &[u8] {
        match self.kind {
            Kind::EasyFlash => {
                let f = self.flash_h.as_ref().unwrap();
                &f.data[self.bank_h * 0x2000..self.bank_h * 0x2000 + 0x2000]
            }
            _ if self.romh_is_roml || self.kind == Kind::RetroReplay => {
                let b = (self.bank_l * 0x2000).min(self.roml.len().saturating_sub(0x2000));
                &self.roml[b..b + 0x2000]
            }
            _ => &self.romh[self.bank_h * 0x2000..self.bank_h * 0x2000 + 0x2000],
        }
    }

    /// Does the VIC-II see Ultimax mode (phi1)? Freezers set it apart from the CPU's map.
    pub fn vic_ultimax(&self) -> bool {
        match self.kind {
            Kind::ActionReplay | Kind::AtomicPower | Kind::RetroReplay | Kind::FinalIII => self.phi1 == MULTIMAX,
            _ => !self.exrom && self.game,
        }
    }

    /// Writes to $8000-$9FFF in Ultimax mode (in 8K/16K mode they go to RAM).
    pub fn roml_write(&mut self, addr: u16, v: u8, clk: u64) {
        if let (Kind::EasyFlash, Some(f)) = (self.kind, self.flash_l.as_mut()) {
            f.write(self.bank_l * 0x2000 + (addr & 0x1fff) as usize, v, clk);
        }
        if self.export_ram {
            // AR/AP/RR in Ultimax: the cartridge RAM takes the write (VICE *_roml_store)
            let i = self.ram_index(addr);
            self.ram[i] = v;
        }
    }

    /// Writes to $E000-$FFFF (and $A000 in 16K Ultimax use) in Ultimax mode.
    pub fn romh_write(&mut self, addr: u16, v: u8, clk: u64) {
        if let (Kind::EasyFlash, Some(f)) = (self.kind, self.flash_h.as_mut()) {
            f.write(self.bank_h * 0x2000 + (addr & 0x1fff) as usize, v, clk);
        }
    }

    /// IO1 ($DE00-$DEFF) read; None = nothing drives the bus.
    pub fn io1_read(&mut self, addr: u16, clk: u64) -> Option<u8> {
        let a = (addr & 0xff) as usize;
        match self.kind {
            Kind::SimonsBasic => {
                self.mode(M8K);
                None
            }
            Kind::EpyxFastload => {
                self.epyx_touch(clk);
                None
            }
            Kind::GameSystem => {
                self.bank_l = 0;
                self.mode(M8K);
                None
            }
            Kind::Dinamic => {
                if a < 16 {
                    self.bank_l = a % self.banks;
                    self.bank_h = self.bank_l;
                }
                None
            }
            Kind::EasyFlash => None,
            Kind::ActionReplay | Kind::AtomicPower => {
                // R/W isn't decoded: a read writes the register with what was on the bus
                if self.active {
                    let v = self.bus;
                    self.io1_write(addr, v);
                }
                None
            }
            Kind::RetroReplay => self.rr_io1_read(addr, clk),
            // IO1 and IO2 mirror the last two pages of the ROML bank
            Kind::FinalIII => Some(self.rom_l(self.bank_l, 0x1e00 | a as u16)),
            _ => None,
        }
    }

    pub fn io1_write(&mut self, addr: u16, v: u8) {
        let a = (addr & 0xff) as usize;
        match self.kind {
            Kind::SimonsBasic => self.mode(M16K),
            Kind::Ocean => {
                self.reg = v;
                self.bank_l = (v & 0x3f) as usize % self.banks;
            }
            Kind::MagicDesk => {
                self.reg = v;
                self.bank_l = (v & 0x7f) as usize % self.banks;
                if v & 0x80 != 0 {
                    self.mode(MRAM);
                } else {
                    self.mode(M8K);
                }
            }
            Kind::GameSystem => {
                self.bank_l = (a & 0x3f) % self.banks;
                self.mode(M8K);
            }
            Kind::FunPlay => {
                self.reg = v;
                // bits 5-3 and 0 give the bank (VICE funplay.c)
                let bank = (((v >> 3) & 7) | ((v & 1) << 3)) as usize;
                self.bank_l = bank % self.banks;
                if v & 0xc6 == 0x00 {
                    self.mode(M8K);
                } else if v & 0xc6 == 0x86 {
                    self.mode(MRAM);
                }
            }
            // the register sits at $DE80 with mirrors to $DEFF; reads are open bus
            Kind::Pagefox if a >= 0x80 => self.pagefox_write(v),
            Kind::ActionReplay => self.ar_write(v),
            Kind::AtomicPower => self.ap_write(v),
            Kind::RetroReplay => self.rr_io1_write(addr, v),
            Kind::EasyFlash => {
                if a & 2 == 0 {
                    self.reg = v & 0x3f;
                } else {
                    self.reg2 = v & 0x87;
                    // jumper off: bit2 = mode, bit1 = !exrom, bit0 = game (VICE easyflash_memconfig)
                    const MEM: [u8; 8] = [MULTIMAX, MULTIMAX, M16K, M16K, MRAM, MULTIMAX, M8K, M16K];
                    let m = MEM[(self.reg2 & 7) as usize];
                    self.mode(m);
                }
                self.bank_l = self.reg as usize;
                self.bank_h = self.reg as usize;
            }
            _ => {}
        }
    }

    pub fn io2_read(&mut self, addr: u16) -> Option<u8> {
        let a = (addr & 0xff) as usize;
        match self.kind {
            Kind::EasyFlash => Some(self.io2_ram[a]),
            Kind::EpyxFastload => Some(self.roml[0x1f00 + a]),
            Kind::ActionReplay | Kind::AtomicPower | Kind::RetroReplay => self.freezer_io2(addr),
            Kind::FinalIII => Some(self.rom_l(self.bank_l, 0x1f00 | a as u16)),
            _ => None,
        }
    }

    pub fn io2_write(&mut self, addr: u16, v: u8) {
        let a = (addr & 0xff) as usize;
        match self.kind {
            Kind::EasyFlash => self.io2_ram[a] = v,
            Kind::ActionReplay | Kind::AtomicPower | Kind::RetroReplay => self.freezer_io2_write(addr, v),
            Kind::FinalIII => self.fc3_write(addr, v),
            Kind::SuperGames => {
                if !self.latched {
                    self.reg = v;
                    self.bank_l = (v & 3) as usize % self.banks;
                    self.bank_h = self.bank_l;
                    if v & 4 != 0 {
                        self.mode(MRAM);
                    } else {
                        self.mode(M16K);
                    }
                    if v & 8 != 0 {
                        self.latched = true;
                    }
                }
            }
            _ => {}
        }
    }

    /// Debugger peek of IO1/IO2 (no side effects).
    pub fn io_peek(&self, addr: u16) -> Option<u8> {
        if self.kind == Kind::FinalIII {
            return Some(self.rom_l(self.bank_l, 0x1e00 | (addr & 0x1ff)));
        }
        if self.is_freezer() {
            return self.freezer_io_peek(addr);
        }
        let a = (addr & 0xff) as usize;
        match (self.kind, addr >> 8) {
            (Kind::EasyFlash, 0xdf) => Some(self.io2_ram[a]),
            (Kind::EpyxFastload, 0xdf) => Some(self.roml[0x1f00 + a]),
            (Kind::EasyFlash, 0xde) => Some(if a & 2 == 0 { self.reg } else { self.reg2 }),
            (Kind::Ocean | Kind::MagicDesk | Kind::FunPlay, 0xde) => Some(self.reg),
            _ => None,
        }
    }

    pub fn peek_roml(&self, addr: u16) -> u8 {
        if self.is_freezer() {
            return self.freezer_roml(addr);
        }
        let a = self.bank_l * 0x2000 + (addr & 0x1fff) as usize;
        match self.kind {
            Kind::EasyFlash => self.flash_l.as_ref().map(|f| f.peek(a)).unwrap_or(0xff),
            Kind::EpyxFastload => self.roml[(addr & 0x1fff) as usize],
            Kind::Pagefox if self.pagefox_ram_on() => self.ram[self.pagefox_ram_index(addr, 0)],
            _ => self.roml.get(a).copied().unwrap_or(0xff),
        }
    }

    pub fn peek_romh(&self, addr: u16) -> u8 {
        let a = self.bank_h * 0x2000 + (addr & 0x1fff) as usize;
        match self.kind {
            Kind::AtomicPower | Kind::RetroReplay => self.freezer_romh(addr),
            Kind::EasyFlash => self.flash_h.as_ref().map(|f| f.peek(a)).unwrap_or(0xff),
            Kind::Pagefox if self.pagefox_ram_on() => self.ram[self.pagefox_ram_index(addr, 0x2000)],
            _ if self.romh_is_roml => self.roml.get(self.bank_l * 0x2000 + (addr & 0x1fff) as usize).copied().unwrap_or(0xff),
            _ => self.romh.get(a).copied().unwrap_or(0xff),
        }
    }

    /// The flash chips' states, for the debugger: (ROML chip, ROMH chip).
    pub fn flash_state(&self) -> Option<(String, String)> {
        let d = |f: &Option<Flash>| f.as_ref().map(|f| format!("{:?}{}", f.state, f.alarm.map(|a| format!(" until cycle {}", a)).unwrap_or_default())).unwrap_or_default();
        self.flash_l.as_ref().map(|_| (d(&self.flash_l), d(&self.flash_h)))
    }

    /// The banks now visible (ROML, ROMH) and the mode, for the debugger.
    pub fn state(&self) -> (usize, usize, &'static str) {
        let m = match (self.exrom, self.game) {
            (true, false) => "8K",
            (true, true) => "16K",
            (false, true) => "Ultimax",
            (false, false) => "off",
        };
        (self.bank_l, self.bank_h, m)
    }

    /// Flash written since attach (EasyFlash)?
    pub fn dirty(&self) -> bool {
        self.flash_l.as_ref().is_some_and(|f| f.dirty) || self.flash_h.as_ref().is_some_and(|f| f.dirty)
    }

    /// The image as a .crt again, with whatever was written to flash.
    pub fn to_crt(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"C64 CARTRIDGE   ");
        out.extend_from_slice(&0x40u32.to_be_bytes());
        out.extend_from_slice(&[0x01, 0x00]);
        out.extend_from_slice(&self.kind.id().to_be_bytes());
        out.push(if self.hdr_exrom { 0 } else { 1 });
        out.push(if self.hdr_game { 0 } else { 1 });
        out.push(self.revision);
        out.extend_from_slice(&[0; 5]);
        let mut nm = [0u8; 32];
        for (i, b) in self.name.bytes().take(32).enumerate() {
            nm[i] = b;
        }
        out.extend_from_slice(&nm);
        let chip = |out: &mut Vec<u8>, ty: u16, bank: usize, load: u16, data: &[u8]| {
            out.extend_from_slice(b"CHIP");
            out.extend_from_slice(&(0x10 + data.len() as u32).to_be_bytes());
            out.extend_from_slice(&ty.to_be_bytes());
            out.extend_from_slice(&(bank as u16).to_be_bytes());
            out.extend_from_slice(&load.to_be_bytes());
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
            out.extend_from_slice(data);
        };
        match self.kind {
            Kind::EasyFlash => {
                for b in 0..64 {
                    for (f, load) in [(self.flash_l.as_ref().unwrap(), 0x8000u16), (self.flash_h.as_ref().unwrap(), 0xa000)] {
                        let d = &f.data[b * 0x2000..b * 0x2000 + 0x2000];
                        if d.iter().any(|&x| x != 0xff) {
                            chip(&mut out, 2, b, load, d);
                        }
                    }
                }
            }
            _ => {
                let ultimax = !self.hdr_exrom && self.hdr_game && self.kind == Kind::Normal;
                for b in 0..self.banks {
                    let l = &self.roml[b * 0x2000..b * 0x2000 + 0x2000];
                    let h = &self.romh[b * 0x2000..b * 0x2000 + 0x2000];
                    if l.iter().any(|&x| x != 0xff) || !h.iter().any(|&x| x != 0xff) {
                        chip(&mut out, 0, b, 0x8000, l);
                    }
                    if h.iter().any(|&x| x != 0xff) && !self.romh_is_roml {
                        chip(&mut out, 0, b, if ultimax { 0xe000 } else { 0xa000 }, h);
                    }
                }
            }
        }
        out
    }
}

/// Freezer cartridges: Action Replay, Atomic Power, Retro Replay (VICE
/// actionreplay.c, atomicpower.c, retroreplay.c and the c64cartmem.c hooks).
impl Cart {
    fn is_freezer(&self) -> bool {
        matches!(self.kind, Kind::ActionReplay | Kind::AtomicPower | Kind::RetroReplay)
    }

    /// VICE cart_config_changed: phi1 (VIC) and phi2 (CPU) modes, bank, export RAM,
    /// release freeze (stop pulling NMI).
    fn config(&mut self, phi1: u8, phi2: u8, bank: usize, export: bool, release: bool) {
        self.mode(phi2);
        self.bank_l = bank;
        self.bank_h = bank;
        self.export_ram = export;
        self.phi1 = phi1;
        if release {
            self.nmi = false;
        }
    }

    fn freezer_reset(&mut self) {
        self.active = true;
        self.frozen = false;
        self.reg = 0;
        self.ram_a000 = false;
        self.nmi = false;
        self.freeze_step = 0;
        self.freeze_at = u64::MAX;
        self.cmode = M8K;
        // (a reset leaves the Retro Replay's $DE01 write-once bits alone, as in
        // VICE retroreplay_reset; power-on clears them: the Cart is new)
        self.config(M8K, M8K, 0, false, false);
    }

    /// Index into the cartridge RAM for an access at addr: AR/AP have 8 KB; the
    /// Retro Replay's 32 KB are banked by bits 0-1 of the bank.
    fn ram_index(&self, addr: u16) -> usize {
        let o = (addr & 0x1fff) as usize;
        if self.kind == Kind::RetroReplay { o + ((self.bank_l & 3) << 13) } else { o }
    }

    fn rom_l(&self, bank: usize, addr: u16) -> u8 {
        self.roml.get((bank << 13) + (addr & 0x1fff) as usize).copied().unwrap_or(0xff)
    }

    /// $8000-$9FFF (ROML selected).
    fn freezer_roml(&self, addr: u16) -> u8 {
        let off = (addr & 0x1fff) as usize;
        match self.kind {
            Kind::RetroReplay => {
                if self.frozen {
                    return self.bus;
                }
                if self.export_ram {
                    return self.ram[self.ram_index(addr)];
                }
                if self.revision > 0 && self.ram_a000 {
                    return self.rom_l(self.bank_l, addr);
                }
                if self.cmode == M16K {
                    return self.bus;
                }
                self.rom_l(self.bank_l, addr)
            }
            _ => {
                if self.export_ram {
                    self.ram[off]
                } else {
                    self.rom_l(self.bank_l, addr)
                }
            }
        }
    }

    /// Action Replay in mode $22: C64 RAM and cartridge RAM both drive ROML (the CPU sees them ORed).
    pub fn roml_ors_c64_ram(&self) -> bool {
        self.kind == Kind::ActionReplay && self.reg & 0x23 == 0x22
    }

    /// ROMH: $A000-$BFFF in 16K mode, $E000-$FFFF in Ultimax (AP and RR; AR's ROMH mirrors ROML).
    fn freezer_romh(&self, addr: u16) -> u8 {
        let off = (addr & 0x1fff) as usize;
        match self.kind {
            Kind::AtomicPower => {
                if self.ram_a000 {
                    self.ram[off]
                } else {
                    self.rom_l(self.bank_h, addr)
                }
            }
            Kind::RetroReplay => {
                let ab = self.allow_bank != 0;
                if self.revision > 0 && self.ram_a000 {
                    if self.frozen {
                        let b = if ab { self.bank_l } else { self.bank_l & !3 };
                        return self.rom_l(b, addr);
                    }
                    return self.ram[if ab { self.ram_index(addr) } else { off }];
                }
                if ab || !self.export_ram {
                    self.rom_l(self.bank_l, addr)
                } else {
                    // RAM selected without AllowBank: bank bits 0-1 don't select ROMH
                    self.rom_l(self.bank_l & !3, addr)
                }
            }
            _ => self.rom_l(self.bank_h, addr),
        }
    }

    /// A write to $8000-$9FFF outside Ultimax (VICE roml_no_ultimax_store /
    /// raml_no_ultimax_store); true when C64 RAM takes it too.
    /// Pagefox register (VICE pagefox_io1_store): bit 1 bank select, bits
    /// 2-3 chip select (0 = EPROM "79", 1 = "ZS3", 2 = RAM, 3 = empty),
    /// bit 4 = 1 turns the cartridge off.
    fn pagefox_write(&mut self, v: u8) {
        self.reg = v & 0x1e;
        let bank = ((((v >> 2) & 3) << 1) | ((v >> 1) & 1)) as usize & 3;
        self.bank_l = bank;
        self.bank_h = bank;
        self.mode(if v & 0x10 == 0 { M16K } else { MRAM });
    }
    fn pagefox_ram_on(&self) -> bool {
        (self.reg >> 2) & 3 == 2
    }
    fn pagefox_ram_index(&self, addr: u16, half: usize) -> usize {
        half + (addr & 0x1fff) as usize + (((self.reg >> 1) & 1) as usize) * 0x4000
    }
    /// Pagefox takes writes to $8000-$BFFF only in 16K mode, as VICE does
    /// (the real board also takes them while "off": VICE's FIXME).
    fn pagefox_store(&mut self, addr: u16, half: usize, v: u8) {
        if self.exrom && self.game && self.pagefox_ram_on() {
            let i = self.pagefox_ram_index(addr, half);
            self.ram[i] = v;
        }
    }
    /// True if writes to $A000-$BFFF reach the cartridge even where ROMH
    /// isn't visible (VICE ramh_no_ultimax_store).
    pub fn takes_ramh_writes(&self) -> bool {
        self.kind == Kind::Pagefox && self.exrom && self.game
    }

    pub fn roml_shadow_write(&mut self, addr: u16, v: u8) -> bool {
        match self.kind {
            Kind::ActionReplay | Kind::AtomicPower => {
                if self.export_ram {
                    self.ram[(addr & 0x1fff) as usize] = v;
                }
            }
            Kind::RetroReplay => {
                if self.revision > 0 && self.export_ram {
                    let i = self.ram_index(addr);
                    self.ram[i] = v;
                }
            }
            Kind::Pagefox => self.pagefox_store(addr, 0, v),
            _ => {}
        }
        true
    }

    /// A write to $A000-$BFFF with ROMH selected (16K mode, VICE
    /// romh_no_ultimax_store); true when C64 RAM takes it.
    pub fn romh_shadow_write(&mut self, addr: u16, v: u8) -> bool {
        let off = (addr & 0x1fff) as usize;
        match self.kind {
            Kind::AtomicPower if self.ram_a000 => {
                self.ram[off] = v;
                false
            }
            Kind::RetroReplay if self.revision > 0 && self.ram_a000 && !self.frozen => {
                let i = if self.allow_bank != 0 { self.ram_index(addr) } else { off };
                self.ram[i] = v;
                false
            }
            Kind::Pagefox => {
                self.pagefox_store(addr, 0x2000, v);
                true
            }
            _ => true,
        }
    }

    /// $A000-$BFFF in Ultimax mode (Nordic Replay's RAM while frozen); None = open bus.
    pub fn ultimax_a000_read(&self, addr: u16) -> Option<u8> {
        if self.kind == Kind::RetroReplay && self.revision > 0 && self.ram_a000 && self.frozen {
            let off = (addr & 0x1fff) as usize;
            return Some(self.ram[if self.allow_bank != 0 { self.ram_index(addr) } else { off }]);
        }
        None
    }
    pub fn ultimax_a000_write(&mut self, addr: u16, v: u8) {
        if self.kind == Kind::RetroReplay && self.revision > 0 && self.ram_a000 && self.frozen {
            let off = (addr & 0x1fff) as usize;
            let i = if self.allow_bank != 0 { self.ram_index(addr) } else { off };
            self.ram[i] = v;
        }
    }

    /// Action Replay $DE00 (VICE actionreplay_io1_store).
    fn ar_write(&mut self, v: u8) {
        if !self.active {
            return;
        }
        self.reg = v;
        let bank = ((v >> 3) & 3) as usize;
        let release = v & 0x40 != 0;
        let export = v & 0x20 != 0;
        if v & 4 != 0 {
            self.active = false;
        }
        if v & 0x23 == 0x22 {
            // the original AR's broken mode $22: RAM at ROML in 8K mode
            self.config(M8K, M8K, bank, export, release);
        } else {
            self.config(v & 3, v & 3, bank, export, release);
        }
    }

    /// Atomic Power $DE00 (VICE atomicpower_io1_store): the VIC-II always sees RAM mode.
    fn ap_write(&mut self, v: u8) {
        if !self.active {
            return;
        }
        self.reg = v;
        let bank = ((v >> 3) & 3) as usize;
        let mut mode = v & 3;
        let (mut release, mut export) = (false, false);
        if v & 0xe7 == 0x22 {
            mode = M16K;
            self.ram_a000 = true;
        } else {
            self.ram_a000 = false;
            release = v & 0x40 != 0;
            export = v & 0x20 != 0;
        }
        if v & 4 != 0 {
            self.active = false;
        }
        self.config(MRAM, mode, bank, export, release);
    }

    fn rr_status(&self, clk: u64) -> u8 {
        let b = self.bank_l as u8;
        ((b & 3) << 3) | ((b & 4) << 5) | ((b & 8) << 2) | self.allow_bank | self.reu_mapping | if clk < self.button_until { 4 } else { 0 }
    }

    fn rr_io1_read(&mut self, addr: u16, clk: u64) -> Option<u8> {
        if !self.active {
            return None;
        }
        let a = (addr & 0xff) as usize;
        match a {
            0 | 1 => Some(self.rr_status(clk)),
            _ => {
                if self.reu_mapping != 0 && !self.frozen {
                    if self.export_ram || self.ram_a000 {
                        let i = 0x1e00 + a + if self.allow_bank != 0 { (self.bank_l & 3) << 13 } else { 0 };
                        return Some(self.ram[i]);
                    }
                    if self.cmode != MULTIMAX && self.cmode != M16K {
                        return Some(self.rom_l(self.bank_l, 0xde00 | a as u16));
                    }
                }
                None
            }
        }
    }

    fn rr_io1_write(&mut self, addr: u16, v: u8) {
        if !self.active {
            return;
        }
        let a = (addr & 0xff) as usize;
        match a {
            0 => {
                let bank = (((v >> 3) & 3) | ((v >> 5) & 4)) as usize;
                self.cmode = v & 3;
                let (mut release, mut export) = (false, false);
                if self.revision > 0 && v & 0x67 == 0x22 {
                    self.cmode = M16K;
                    self.ram_a000 = true;
                } else {
                    self.ram_a000 = false;
                    if v & 0x40 != 0 {
                        release = true;
                        self.frozen = false;
                    }
                    export = v & 0x20 != 0;
                    if self.revision == 0 && v & 0x67 == 0x22 {
                        self.ram_a000 = true;
                        self.cmode = MRAM;
                    }
                }
                // after a freeze, bits 0-1 do nothing until bit 6 acknowledges it
                if self.frozen {
                    self.cmode = MULTIMAX;
                }
                let cm = self.cmode;
                self.config(M8K, cm, bank, export, release);
                if v & 4 != 0 {
                    self.active = false;
                }
            }
            1 => {
                if !self.write_once {
                    self.allow_bank = v & 2;
                    self.no_freeze = v & 4 != 0;
                    self.reu_mapping = v & 0x40;
                    self.write_once = true;
                }
                let bank = (((v >> 3) & 3) | ((v >> 5) & 4)) as usize;
                self.bank_l = bank;
                self.bank_h = bank;
            }
            _ => {
                if self.reu_mapping != 0 && !self.frozen && (self.export_ram || (self.revision > 0 && self.ram_a000)) {
                    let i = 0x1e00 + a + if self.allow_bank != 0 { (self.bank_l & 3) << 13 } else { 0 };
                    self.ram[i] = v;
                }
            }
        }
    }

    fn freezer_io2(&self, addr: u16) -> Option<u8> {
        if !self.active {
            return None;
        }
        let a = (addr & 0xff) as usize;
        match self.kind {
            Kind::RetroReplay => {
                if self.reu_mapping == 0 && !self.frozen {
                    if self.export_ram || self.ram_a000 {
                        let i = 0x1f00 + a + if self.allow_bank != 0 { (self.bank_l & 3) << 13 } else { 0 };
                        return Some(self.ram[i]);
                    }
                    if self.cmode != MULTIMAX && self.cmode != M16K {
                        return Some(self.rom_l(self.bank_l, 0xdf00 | a as u16));
                    }
                }
                None
            }
            _ => {
                if self.export_ram || (self.kind == Kind::AtomicPower && self.ram_a000) {
                    Some(self.ram[0x1f00 + a])
                } else {
                    Some(self.rom_l(self.bank_l, 0xdf00 | a as u16))
                }
            }
        }
    }

    fn freezer_io2_write(&mut self, addr: u16, v: u8) {
        if !self.active {
            return;
        }
        let a = (addr & 0xff) as usize;
        match self.kind {
            Kind::RetroReplay => {
                if self.reu_mapping == 0 && !self.frozen && (self.export_ram || (self.revision > 0 && self.ram_a000)) {
                    let i = 0x1f00 + a + if self.allow_bank != 0 { (self.bank_l & 3) << 13 } else { 0 };
                    self.ram[i] = v;
                }
            }
            _ => {
                if self.export_ram || (self.kind == Kind::AtomicPower && self.ram_a000) {
                    self.ram[0x1f00 + a] = v;
                }
            }
        }
    }

    /// Debugger view of the freezer's IO1/IO2.
    fn freezer_io_peek(&self, addr: u16) -> Option<u8> {
        if addr >> 8 == 0xdf {
            return self.freezer_io2(addr);
        }
        match self.kind {
            Kind::RetroReplay if self.active && addr & 0xfe == 0 => Some(self.rr_status(0)),
            _ => None,
        }
    }

    /// Can this cartridge be frozen now?
    pub fn can_freeze(&self) -> bool {
        (self.is_freezer() || self.kind == Kind::FinalIII) && !(self.kind == Kind::RetroReplay && self.no_freeze)
    }

    /// Press the freeze button: like VICE, the cartridge pulls NMI at `at` and
    /// switches its map 3 cycles later (the CPU reads the NMI vector from it).
    pub fn press_freeze(&mut self, at: u64) -> Result<(), String> {
        if !self.is_freezer() && self.kind != Kind::FinalIII {
            return Err(format!("a {} cartridge has no freeze button", self.kind.name()));
        }
        self.freeze_step = 1;
        self.freeze_at = at;
        Ok(())
    }

    /// Called when clk reaches freeze_at; true when the NMI line changed.
    pub fn freeze_tick(&mut self, clk: u64) -> bool {
        match self.freeze_step {
            1 => {
                if self.kind == Kind::RetroReplay {
                    // VICE keeps the button "held" for 30 frames
                    self.button_until = clk + 312 * 65 * 30;
                }
                if self.can_freeze() {
                    self.nmi = true;
                    self.freeze_step = 2;
                    self.freeze_at = clk + 3;
                    return true;
                }
                self.freeze_step = 0;
                self.freeze_at = u64::MAX;
                false
            }
            2 => {
                self.freeze_step = 0;
                self.freeze_at = u64::MAX;
                self.active = true;
                match self.kind {
                    Kind::FinalIII => {
                        // VICE final_v3_freeze: Ultimax for the CPU, RAM for the VIC-II, same bank
                        self.active = true;
                        let b = self.bank_l;
                        self.config(MRAM, MULTIMAX, b, false, false);
                    }
                    // AR, AP and RR freeze into bank 0 (VICE's mode carries no bank bits)
                    Kind::RetroReplay => {
                        self.frozen = true;
                        self.cmode = MULTIMAX;
                        self.config(MULTIMAX, MULTIMAX, 0, false, false);
                    }
                    _ => self.config(MULTIMAX, MULTIMAX, 0, true, false),
                }
                false
            }
            _ => {
                self.freeze_at = u64::MAX;
                false
            }
        }
    }

    /// Freezer state for the debugger.
    pub fn freezer_state(&self) -> Option<String> {
        if !self.is_freezer() {
            return None;
        }
        Some(format!(
            "register ${:02X}, {}{}{}{}{}",
            self.reg,
            if self.active { "active" } else { "disabled" },
            if self.export_ram { ", RAM at ROML" } else { "" },
            if self.ram_a000 { ", RAM at $A000" } else { "" },
            if self.nmi { ", NMI pulled (frozen)" } else { "" },
            if self.frozen { ", frozen until $DE00 bit 6" } else { "" }
        ))
    }
}

/// The Final Cartridge III (VICE final3.c).
impl Cart {
    /// $DFFF: bit 7 hides the register, bit 6 = 0 pulls NMI, bit 5 GAME and bit 4
    /// EXROM (0 = asserted), bits 0-1 (0-3 on the III+) the bank.
    fn fc3_write(&mut self, addr: u16, v: u8) {
        self.reg = v;
        if self.active && addr & 0xff == 0xff {
            self.active = v & 0x80 == 0;
            let release = v & 0x40 != 0;
            if !release {
                self.nmi = true;
            }
            let mode = ((v >> 3) & 2) | (((v >> 5) & 1) ^ 1);
            let bank = (v as usize) & (self.banks - 1);
            self.config(mode, mode, bank, false, release);
        }
    }
}
