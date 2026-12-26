//! VERA64 core: a cycle-exact Commodore 64 with a 1541 or 1581 emulator
//! ported from VICE, built to be driven by a debugger.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Derived from VICE, Copyright the VICE Team.
// Licensed under the GNU General Public License v3 or later.

pub mod audio;
pub mod c64;
pub mod openroms;
pub mod cart;
pub mod cia;
pub mod controlport;
pub mod cpu;
pub mod drive;
pub mod drive1581;
pub mod eapi;
pub mod feed;
pub mod georam;
pub mod mailbox;
pub mod reu;
pub mod sid;
pub mod snap;
pub mod snapprg;
pub mod tape;
pub mod vic;
mod vic_tables;

pub use c64::C64;
