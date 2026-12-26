//! Klaus Dormann's 6502 functional test on the bare CPU with a flat RAM bus.
//! Set KLAUS_BIN to 6502_functional_test.bin (skipped if unset).

use vera64_core::cpu::{Bus, Cpu};

struct Flat {
    ram: Vec<u8>,
    cycles: u64,
}

impl Bus for Flat {
    fn read(&mut self, a: u16) -> u8 {
        self.cycles += 1;
        self.ram[a as usize]
    }
    fn write(&mut self, a: u16, v: u8) {
        self.cycles += 1;
        self.ram[a as usize] = v;
    }
    fn irq_ready(&self, _: u64) -> bool {
        false
    }
    fn nmi_ready(&self, _: u64) -> bool {
        false
    }
    fn nmi_hijack(&self) -> bool {
        false
    }
    fn nmi_ack(&mut self) {}
}

#[test]
fn functional_test() {
    let Ok(path) = std::env::var("KLAUS_BIN") else {
        eprintln!("KLAUS_BIN not set, skipping");
        return;
    };
    let success: u16 = std::env::var("KLAUS_SUCCESS")
        .ok()
        .and_then(|s| u16::from_str_radix(&s, 16).ok())
        .unwrap_or(0x3469);
    let ram = std::fs::read(path).expect("bin");
    assert_eq!(ram.len(), 65536);
    let mut bus = Flat { ram, cycles: 0 };
    let mut cpu = Cpu::new();
    cpu.pc = 0x0400;
    let mut last = 0xffff;
    let mut n = 0u64;
    loop {
        let pc = cpu.pc;
        cpu.step(&mut bus);
        n += 1;
        if cpu.pc == pc {
            // trapped in a JMP * loop
            assert_eq!(pc, success, "trapped at ${:04x} after {} instructions (last test number ${:02x})", pc, n, bus.ram[0x200]);
            eprintln!("passed: {} instructions, {} cycles", n, bus.cycles);
            break;
        }
        last = pc;
        assert!(n < 200_000_000, "runaway, last pc {:04x}", last);
    }
}
