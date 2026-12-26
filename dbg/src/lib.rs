//! vera64 debugger pieces shared by the CLI and the GUI: the JSON debug
//! server/session, the MCP server and screenshots.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

pub mod ctl;
pub mod cvars;
pub mod mcp;
pub mod server;
pub mod profile;
pub mod shot;
pub mod srcmap;
pub mod test;

/// The ROMs to start with when `--roms` isn't given: the folder in
/// $VERA64_ROMS if that is set, else the built-in Open ROMs. They have no DOS
/// for a drive, so that comes from a folder `roms`, here or by the program.
pub fn default_roms() -> String {
    if let Some(v) = std::env::var("VERA64_ROMS").ok().filter(|v| !v.is_empty()) {
        return v;
    }
    let mut dirs = vec!["roms".to_string()];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        for x in ["roms", "../roms", "../../roms"] {
            dirs.push(d.join(x).to_string_lossy().to_string());
        }
    }
    vera64_core::openroms::default_source(&dirs)
}
