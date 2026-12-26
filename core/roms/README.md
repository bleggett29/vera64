VERA64's built-in ROMs, compiled into the programs (`core/src/openroms.rs`).

| file | what |
|---|---|
| `basic_c64.rom` | BASIC V2, 8 KB |
| `kernal_c64.rom` | KERNAL, 8 KB (BASIC continues in it: use the two together) |
| `chargen_openroms.rom` | character set, 4 KB |
| `dos1541_pascual.rom` | the 1541's DOS, 16 KB |

Built from `open-roms/` in this repository with `tools/build_roms.sh`; `tools/build_roms.sh --check`
says whether they still match the source. They contain no Commodore code.

Open ROMs, (C) Paul Gardner-Stephen, Roman Standzikowski and contributors, LGPL-3.0-or-later; the
BASIC interpreter and part of its math package (C) Microsoft Corporation, MIT; C64 parts of the
interpreter (C) 2026 VERA Labs by Brian Scott. See `open-roms/LICENSE` and `open-roms/CREDITS.md`.

`dos1541_pascual.rom` is built from `dos1541/` by the same script: Pascual Candel Palazón's clean-room DOS, MIT license,
with relative files and the rest finished by VERA Labs (see `dos1541/VERA64.md`).
