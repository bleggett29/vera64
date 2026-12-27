# VERA64 reference (stage 34)

File paths in this document are relative to the repository root.

A cycle-exact Commodore 64 emulator in Rust, ported from VICE (x64sc), with a
debug server built for an agent rather than a human at a monitor prompt.

(C) 2026 VERA Labs by Brian Scott. Derived from VICE, (C) the VICE Team.
Licensed under the GNU GPL v3 or later (see `COPYING`). The built-in C64 ROMs are
Open ROMs (GNU LGPL v3 or later, in part MIT; see `core/roms/README.md`); built with
them, the programs as a whole are under the GPL v3 or later. No Commodore ROMs are included.

## What stages 1–34 cover

| Part | Status |
|---|---|
| 6510 CPU | Cycle-exact, all 256 opcodes (undocumented ones and JAM included), real dummy reads / RMW double writes, VICE's IRQ/NMI delay rules (incl. branch delay, CLI/SEI/PLP poll, BA-steal counting, NMI hijack); SHA/SHX/SHY/SHS/ANE under DMA and page crosses as x64sc |
| Memory | 64 KB RAM, BASIC/KERNAL/CHARGEN, PLA banking via $00/$01 (incl. the bit 6/7 capacitor and RAM under the port), color RAM with open-bus high nibble, open I/O1/I/O2 |
| CIA ×2 | Port of VICE's per-cycle timer state machine and IFR pipeline; 6526A (VICE default) and old 6526; timers A/B, B counting A, one-shot, force load, PB6/PB7, ICR quirks incl. the 6526 timer-B bug, the serial shift register (output mode, its interrupt timing, including VICE's "strange extra SDR flags"), TOD with VICE's digit-by-digit counting, 3-bit 50/60 Hz divider and alarm, keyboard matrix on CIA1, IEC lines (no devices yet) on CIA2 |
| VIC-II (PAL 8565 / 6569, NTSC 8562 / 6567R8 / 6567R56A, PAL-N 6572) | Port of VICE viciisc cycle logic, driven by VICE's own per-cycle tables for each chip (63, 65 or 64 cycles a line, 312, 263 or 262 lines): raster counter, bad lines, BA (matrix and sprite DMA), the 3-cycle BA prefetch ($FF / PC-byte fetches), VC/VCBASE/RC, idle state, sprite DMA/MC/MCBASE/expansion, raster IRQ, border flip-flops, register read masks |
| Video output | Port of VICE's per-pixel pipeline (vicii-draw-cycle.c): all graphics modes incl. invalid ones, X scroll, mid-line mode/colour changes, 6569 colour latency or 8565 grey dots, border unit (CSEL 38/40, opened borders), 8 sprites with X/Y expansion, multicolour, priority, sprite-sprite and sprite-background collisions with their IRQs and clear-on-read timing |
| Built-in ROMs | BASIC V2, KERNAL and character set (Open ROMs) and a clean-room 1541 DOS, compiled in and used unless others are selected, so VERA64 boots and runs disks with no files; source in `open-roms/` and `dos1541/`; Commodore's from a folder with `--roms DIR` — see "The built-in ROMs" below |
| 1541 drive | True drive emulation ported from VICE: its own 6502 (same cycle-exact core), 2 KB RAM, DOS ROM 325302-01/901229-05, two 6522 VIAs (VICE viacore: timers, latches, IFR/IER, CA/CB handshakes, power-on register state), stepper motor with half tracks, speed zones, motor, LED, write protect, SYNC detect, BYTE READY on the SO pin (V flag polled at BVC/BVS/PHP and cleared by ADC/SBC/ARR/BIT/CLV exactly where VICE's drive core does) |
| 1581 drive | The 3.5" drive, ported from VICE (cia1581d.c, wd1770.c, fdd.c): the same 6502 core at 2 MHz, 8 KB RAM, DOS ROM 318045-02, a CIA (timers, ATN on /FLAG, serial bus, motor, side, LED, disk change), the WD1772 controller with every command (seeks, read/write sector and track, read address, force interrupt) and its spin-up, step and settling times, and MFM tracks built from the image, so formatting works. Device 8 becomes a 1581 when a `.d81` goes in, and a 1541 again for a `.d64`/`.g64` |
| Disk | `.d81` (80 tracks, 800 KB) for the 1581, written back sector by sector; `.d64` (35/40 tracks) converted to GCR the way VICE does (gaps 9/12/17/8, 9-byte header gap, 5-byte syncs, track-to-track skew, 0x55 fill, zeroed half tracks) and `.g64` read as-is, half tracks included. Both of VICE's read/write models, bit for bit: the fast "simple" one for clean D64s, and the flux-level one (16 MHz reference clock, UE7/UF4 counters, 2.5 µs flux filter, random flux reversals on empty stretches, delayed BYTE READY, 14-cycle bus read delay) used for G64s and from the first write on. Writes go back into the image the way VICE does it (on head step, detach or save): G64 tracks as GCR, D64 tracks decoded back into sectors |
| IEC bus | ATN / CLK / DATA between CIA2 port A and VIA1 port B with VICE's formulas (incl. the ATN-acknowledge XOR gate and ATN on VIA1 CA1); the drive catches up on every bus access and once per frame, like x64sc |
| SID | Port of reSID 1.0 as built into VICE 3.7.1 (with its new 8580 filter, VICE's default), plus trunk's later fixes to what the oscillators read back: waveform generators with the sampled combined waveforms, noise LFSR with write-back and fade-out, test bit, ring/sync, 8580 OSC3 pipeline, floating DAC output; the ADSR with its state pipelines; the 6581 and 8580 filter models with every lookup table built as reSID builds it; external filter; data bus with its fade time; all four sampling modes. 6581 on `c64`, 8580 on `c64c`, as VICE picks them |
| Audio | VICE's sound path: the chip is clocked up to the current cycle on every access and at each frame end; 48 kHz mono, resampling FIR (passband 21.6 kHz, gain 97 %); WAV output; external audio input into the SID's EXT IN pin: WAV files (PCM 8/16/24/32-bit or float, 1–8 channels, any rate) are streamed from disk a chunk at a time, resampled to 48 kHz and mixed to mono, and feed one sample per output sample — a playlist: files queue behind the one playing and the next carries on without a gap, looping for ever or playing once; level 0–2. Track tags come from the file (LIST/INFO `INAM`/`IART`/`IPRD`, an `id3 ` chunk, or ID3v1; the file name is the title when there are none), a peak level meter runs over the gain-scaled output, and the feed writes the SID EXT IN mailbox at `$C900` each frame — see "EXTIN.PRG and the track-info mailbox" below. It goes through the chip: `$D417` bit 3 (FILTEX) routes it into the filter sum and the `$D418` mix bit passes it straight out, while the `$D418` volume and the filter modes apply inside the SID; detached is exactly zero input — `audio input\|queue\|loop\|level\|input_off` over the debug server / MCP, File > Audio in (WAV)…, Queue audio in (WAV)…, loop and level in the GUI, or `--audio-in FILE` (repeatable), `--audio-once`, `--audio-level X` |
| User port | VICE's user-port samplers, hearing the same audio feed: the 8-bit stereo sampler (`$DD01` reads the feed as an 8-bit sample, silence `$80`; PA3 picks the channel, both carry the mono feed) and the 4-bit sampler (PB4–7 carry the top four bits while PA2 is driven low) — the real-hardware way to sample into a C64 — `userport` over the debug server / MCP, Machine → User port in the GUI, `userport sampler8` in scripts |
| Debug server | JSON lines over TCP — see below; drive state, memory, disassembly, breakpoints and an event log; SID state and audio recording |
| MCP server | The same debugger as Model Context Protocol tools (61 tools), over stdio or Streamable HTTP, so an agent (or any MCP client) drives the emulator directly — see "MCP" below |
| GUI | `vera64-gui`: the machine in a window with sound, keyboard, joystick, disk/PRG autostart, drag and drop, snapshots, screenshots, sound recording, audio in (WAV) into the SID, a debugger panel, drive LED — and a built-in MCP server so an agent can drive the machine you are watching — see "GUI" below |
| Source-level debugging | cc65 (`ld65 --dbgfile`, C and assembler lines) and KickAssembler (`-debugdump`) debug info: `file.c:120` wherever an address goes, the source line and function at the PC, source listings, step into / over / finish by source line, overlays told apart; C variables by name (parameters, locals, local and file statics, globals, with their types and values; struct and union members, enums, bit-fields and paths like `p->next->hp`) and the C call stack; in the debug server, the MCP tools, the test scripts and the GUI's debugger panel — see "Source-level debugging" below |
| Profiler | Cycle profiler: every instruction's cycles charged to its address, to the running routine (calls and interrupts followed by the stack pointer) and to the beam position — routines by self / inclusive time with raster lines per frame (average and worst), interrupt raster time, hot source lines and instructions, a frame map picture (every raster line × every cycle, by routine), folded stacks for flame graphs; about 5 % slower while on — see "Profiler" below |
| Snapshots | the whole machine (C64, 1541 with its disk, SID, cartridge) to a `.v64s` file and back, carrying on cycle for cycle; and a runnable PRG from any moment that carries on from there on a real C64 or any emulator — see "Snapshots" below |
| Cartridges | `.crt` images: Normal 8K / 16K / Ultimax, Ocean, Magic Desk, EasyFlash (with flash programming and saving), Simons' BASIC, Fun Play, Super Games, Epyx FastLoad, C64 Game System, Dinamic, and the freezers Action Replay, Atomic / Nordic Power, Retro / Nordic Replay and The Final Cartridge III, and Pagefox, with their RAM and the freeze button — the full 32-map PLA, IO1/IO2, the VIC-II seeing ROMH in Ultimax (phi1 and phi2 apart, as freezers need) — see "Cartridges" below |
| REU | RAM Expansion Unit at $DF00, ported from VICE: 1700 (128 KB), 1764 (256 KB), 1750 (512 KB) and the bigger ones up to 16 MB; stash, fetch, swap and verify, autoload, fixed addresses, the $FF00 trigger (including an RMW's dummy write), the wrap-arounds, interrupts; the transfer runs on the C64's clock one byte per cycle, giving way to the VIC-II's DMA exactly as x64sc's REU does — see "REU" below |
| Datasette | `.tap` (versions 0, 1, 2) played, rewound, fast-forwarded and recorded, ported from VICE's datasette: the motor with its 32,000-cycle start and stop delays, pulses on CIA 1's FLAG line, the sense line on `$01` bit 4, VICE's tape wobble and speed tuning, long gaps, the real rewind/fast-forward speeds; SAVE onto a blank tape; `.t64` files copied into memory — see "Datasette" below |
| Light pen | the VIC-II's light pen latch ($D013/$D014) and interrupt, triggered from CIA1 port B / joystick port 1 as in VICE |
| Tests | `vera64 test`: C64 test scripts (`.v64t`) — boot a disk, type, press keys and the joystick, wait for text, then check screen text, memory, registers, colours, the drive, a screenshot against a golden PNG (with a diff picture when it fails) and the sound against a golden WAV; JUnit XML for CI — see "Tests" below |
| NTSC | the three NTSC machines VICE has (`ntsc`, `newntsc`, `oldntsc`): their VIC-II timing and 384×247 screen, the 1,022,730 Hz clock (SID resampling, 1541 sync), 60 Hz TOD clocks — instruction, pixel and sample identical to VICE — see "NTSC" below |
| Web | `vera64-web`: the same core built to WebAssembly (691 KB) with a single-page front end — sound, keyboard, joystick, D64/G64/PRG/TAP/T64 autostart, the datasette keys, snapshots, disk and tape saving — see "Web" below |

Machine presets (as VICE's `-model`): `c64c` = 8565 + 6526A + 8580 (VICE's
default and ours), `c64` = breadbin 6569 + old 6526 + 6581, `ntsc` = 6567R8 +
6526 + 6581, `newntsc` = 8562 + 6526A + 8580, `oldntsc` = 6567R56A + 6526 + 6581,
`drean` = 6572 + 6526 + 6581.

Not done: RAM expansions other than the REU and GeoRAM, the MOS8580 digi-boost
model, `.p64` flux images, the D64 error-byte table, growing a D64 past its
track count, the 1571 and the other drive models, a second drive, and the VSP bug.
While an EXT IN feed is active the feed's level appears on POT X as an 8-bit
unsigned sample with silence at $80 (a VERA64 extra, not hardware). See "VICE's
test programs" for what else differs.

## Real hardware: what a program built here needs

VERA64 is a dev tool first; what you build in it is meant for a real C64.

**Only in the emulator:** inspecting chips and memory with no side effects
(breakpoints, watchpoints, cycle stepping); history, rewind and snapshots
at any cycle; the profiler and C source-level debugging; repeatable runs
(on hardware the power-on RAM, ANE's magic value, the SID's noise fade
time and small VIC-II/CIA timing details vary from chip to chip); warp
speed, headless runs and lockstep with VICE; the debug server and MCP;
instant swaps of SID model, PAL/NTSC and ROMs; the EXT IN track-info
mailbox at $C900 and POT X following the audio level.

**Needs extra hardware:**

| Feature | On a real C64 |
|---|---|
| `.d64` / `.g64` disks | a 1541 and a transfer cable (ZoomFloppy), or a Pi1541; an SD2IEC runs no drive code, only the fast loaders its firmware knows |
| `.d81` disks | a 1581 (or a homemade 1581 replica), with the image written to a 3.5" double-density disk; or an Ultimate II+ / Ultimate 64 (firmware 3.10 or later emulates a 1581). A Pi1541 emulates one too. An SD2IEC reads `.d81` files, with the same limit on fast loaders. A program that runs its own code in the drive needs a loader that supports the 1581 |
| `.tap` / `.t64` tapes | a datasette with the program on tape, a TAPuino, or an Ultimate 64 (Ultimate II+ with its tape adapter); a tapecart loads programs, not `.tap` recordings |
| GeoRAM | a GeoRAM or a clone of it (NeoRAM), or an Ultimate II+ / Ultimate 64; not together with a REU |
| mouse, paddles | a 1351 (or a USB/PS/2 adapter that acts as one); Commodore paddles, or Atari ones, whose value runs out about halfway round |
| second SID | a stereo SID board or cartridge set to the address the program uses, or an Ultimate 64 |
| REU | 1700/1764/1750 up to 512 KB (about 2 MB modified); 2-16 MB and `.reu` images need an Ultimate II+ / Ultimate 64 or a Turbo Chameleon |
| `pack` audio / video | an REU big enough for the image (in practice an Ultimate with a 2-16 MB REU) |
| cartridges, EasyFlash saves, freezers, Pagefox | the real cartridge, or EasyFlash 3 / Kung Fu Flash / Ultimate (no board runs every type; the guide's Cartridges section says which) |
| user-port samplers | the sampler board and an audio source |
| EXT IN audio | a cable into AUDIO IN on the audio/video socket (pin 5, which goes to SID pin 26), 0.6 V at most |
| the built-in ROMs | two EPROMs in place of BASIC and KERNAL (one 16 KB chip on the short C64C board), or an Ultimate 64, which loads them as files; always both. Not tried on a real C64 yet |
| the built-in 1541 DOS | in place of the 1541's DOS: one 16 KB chip (27128 type) in a 1541-II, its two 8 KB halves in 2364 adapters in an older 1541; an Ultimate or a Pi1541 loads the file. Not tried on a real drive yet |
| custom or picked ROMs | burned EPROMs and a switcher board, or an Ultimate 64 |
| 6581 vs 8580, PAL vs NTSC vs PAL-N | a different SID chip; a different machine (PAL-N: a Drean C64 from Argentina) |

The one box that covers the most is an Ultimate 64 / Ultimate II+.

## Verified against VICE 3.7.1

All checks use the same ROMs (KERNAL 901227-03, BASIC 901226-01, CHARGEN
901225-01) and VICE's own power-on RAM dump (VICE flips random RAM bits, so its
RAM is saved at reset and loaded into vera64).

* **Boot**: 983,039 instructions from power-on through `READY.` and the
  keyboard loop with 60 Hz IRQs — every PC, A, X, Y, SP, flag and the exact
  clock of every opcode fetch match VICE's `chis` history.
* **VIC/IRQ stress test** (`tests/vicstress.s`): 8 sprites with Y-expansion and
  enables changing mid-frame, a raster IRQ chain changing $D011 Y-scroll /
  DEN / ECM / raster bit 8, `INC $D019` acks, CIA1 timer IRQs, CIA2 NMIs every
  9871 cycles and a one-shot timer — 499,999 instructions (2.35 M cycles,
  597 IRQs, 238 NMIs) match VICE exactly.
* **Screen**: the `READY.` screen at cycle 2,948,402 is pixel-identical to
  VICE's screenshot (104,448 of 104,448 pixels, by colour index).
* **Graphics test** (`tests/gfxtest.s`): raster-IRQ bands of standard text, MC
  text with X scroll, ECM, hires and MC bitmap, an opened top/bottom border,
  8 sprites (hires/MC, X/Y-expanded, overlapping, mixed priorities, some in the
  border), mid-line `$D021` changes and collision registers read every loop.
  Pixel-identical to VICE at three different cycles for both `c64c` (8565) and
  `c64` (6569), and 1,499,999 instructions match VICE's trace in both models —
  including 48,293 reads of `$D01E`/`$D01F`, so collision timing is exact.
* **Klaus Dormann 6502 functional test**: passes (30,646,177 instructions,
  96,241,367 cycles).
* **Wolfgang Lorenz test suite 2.15** (the original files): 246 of 263 pass
  with the old 6526 CIA (the suite's CIA tests were written for it), the same
  as x64sc 3.7.1. The 17 `trap` tests stop at the same ANE ($8B) with the same
  values in both: they run ANE while badlines can steal the operand fetch,
  and since stage 26 VERA64 uses x64sc's ANE constants ($EF, or $EE in the
  RDY cycle) instead of $EE always. VICE's testbench copies of the suite,
  which move ANE into separate `trapNane` programs, all pass (the "general"
  row below). With the 6526A the 9 CIA/IRQ timing tests that depend on
  old-CIA timing fail as well, as expected.

* **1581** (`tools/vice_drive_ref.sh` and `tools/vice_cp.py` with a `.d81`):
  the same `LOAD"*",8` from a 1581 matches VICE for all 1,999,999 C64 and
  5,768,294 drive instructions, registers and clocks (VICE's history buffer
  loses the drive's first 5.5 million cycles, which the C64 side covers).
  Formatting a disk, writing and reading back a sequential file, SAVE,
  scratch and validate (`tests/d81.bas`) match at all 750 checkpoints over
  30 M instructions, and the `.d81` afterwards is byte-identical to VICE's;
  300 of 300 on NTSC and on the Drean.
* **1541 true-drive LOAD** (`tools/vice_drive_ref.sh`, run by `check.sh` on a
  freshly made `.d64`): `LOAD"*",8` typed at `READY.`, from the drive's own
  reset through spin-up, head steps 18→19→18, sync and header searches, the
  block reads and the IEC handshake back to `READY.` — all 3,233,271 drive
  instructions and all 1,999,999 C64 instructions match VICE's two
  histories, every register and every clock.
* **20 KB file** (`LOAD"BIG",8,1`): after 6 M instructions both machines are
  at the same instruction on the same clock (24,573,523), with the same
  bytes loaded so far.
* **G64, flux-level path**: the same `LOAD"*",8` from a `.g64` — all 3,230,620
  drive and 1,999,999 C64 instructions match.
* **Disk write**: a BASIC program writes a 300-line SEQ file (`tests/writelog.bas`)
  to a D64. Checkpoints every 40,000 instructions for 20 M instructions — the
  write switches the drive to the flux-level path mid-run — match VICE on
  both CPUs, and the saved `.d64` is byte-identical to the one VICE wrote.
* **Fast-loader game** (Krill loader): `LOAD"*",8,1`, `RUN`, the loader install,
  the loading picture and every block up to the title menu, 16 M
  instructions. All 800 checkpoints (every 20,000 instructions: C64 and
  drive registers and clocks) match VICE — from the `.d64`, and from a
  `.g64` of it, where the loader runs on the flux-level model.
  With the current disk the C64 matches at all 800 and the drive at 799: at one it
  is caught an instruction apart, at an interrupt, and the next one matches again.
  `tools/vice_cp.py` says so when it happens.

* **SID**: `tests/sidtest.s` plays all three voices through every waveform,
  ring/sync/test bit, gate timing, ADSR, filter routing/cutoff/resonance and
  volume changes, while reading OSC3, ENV3, POTX and write-only registers
  (the data bus) on nearly every pass. 1,499,999 instructions match VICE's
  trace and all 387,456 output samples (8 s) are identical to VICE's WAV —
  for the 8580 (`c64c`) and the 6581 (`c64`).
* **Fast-loader game with sound**: boot to the title menu and 26 s of its title music
  (20 M instructions): 1000 checkpoints match and all 3,556,352 samples are
  identical to VICE's recording.
* **reSID itself**: `vera64 sidtest` replays register streams through the
  SID; on random streams (with reads) every sample of every sampling mode and
  both models matches reSID compiled from VICE's own source.

* **NTSC** (all three models, `tools/check.sh` stage 11): power-on boot
  (983,039 instructions), the VIC/IRQ stress test (499,999) and the graphics
  test (1,499,999) match VICE's traces instruction for instruction; the
  graphics test's screens at two cycle counts are pixel-identical (94,848 of
  94,848); the SID test's 48 kHz output is sample-identical on `ntsc` and
  `newntsc` (375,680 samples); a 1541 LOAD matches with both CPUs in lockstep
  (3.1 M drive instructions); and a fast-loader game boots through its loader with
  all 800 checkpoints matching VICE on `ntsc`.

* **Datasette** (`tools/vice_cp.py --tape`, run by `check.sh` stage 21): a
  KERNAL `LOAD` from a `.tap` (version 1 and version 0, made by
  `tools/prg2tap.py`), with the 1541 on the bus, then `RUN`: all 1,100
  checkpoints (every 20,000 instructions, 22 M instructions) match VICE on the
  C64 — the header and data blocks, both copies each, and the motor stopping
  and starting around `FOUND`. With no PLAY at first (`PRESS PLAY ON TAPE`),
  then PLAY, the load, STOP, REWIND to the start, STOP, FAST FORWARD to the
  end, STOP and PLAY: all 3,100 checkpoints match (31 M instructions). And
  VICE's `tape/tap204060` test programs, which write pulses with the
  cassette's write line: the `.tap` VERA64 records is byte-identical to the
  one VICE records (11,360 bytes for the main one). (The 1541's last
  instruction differed from VICE's at 3 (v1) and 5 (v0) of 1,100 checkpoints in the LOAD runs,
  while the drive sits idle: a sampling artifact of when each emulator
  catches the drive up, not a divergence — the next checkpoints match again.)
* **Commercial tapes with their own loaders** (`tools/tape_games.sh`, run by
  `check.sh` with `TAPES=` a folder holding them; the tapes aren't part of
  VERA64): from power-on through the load to the title screen, with no
  drive, every checkpoint matches VICE on the C64 — Ghostbusters (Activision,
  KERNAL header then its own loader, 120 M instructions: 800 of 800), The
  Great Giana Sisters (Time Warp's loader with its two SPACE stops, 300 M:
  2,000 of 2,000) and Airwolf 2 (Novaload, 450 M: 1,500 of 1,500). The SPACE
  the Time Warp loader waits for (it reads the keyboard matrix itself, so the
  keyboard buffer won't do) is given the same way in both: CIA 1 port B bit 4
  driven low through its DDR (`vice_cp.py --poke-at N:dc03=10,dc01=00`, then
  `dc03=00` to let go).

One VICE quirk is reproduced on purpose: after a reset, x64sc's SID clock base
sits one raster line (63 cycles; 65 or 64 on NTSC) ahead of the CPU clock. The CPU can't see it
(the idle envelope counter period divides 63), but every sound is 63 cycles
earlier against the sample grid, so the audio only matches with it.

Speed: about 15–18× real time on one core when nothing plays, 7–8× while the SID
is producing audio, about 13× with the drive on a D64 (release build).

The reference VICE is the Ubuntu x64sc 3.7.1 build. Where 3.7.1 differs from
VICE trunk — the wobble formula (5000/2000, float maths) and running the drive
from the vsync hook rather than after every instruction — vera64 follows 3.7.1,
because the disk position depends on both to the bit.

## Build and run

```
cargo build --release
./target/release/vera64 boot --frames 150 --png ready.png
./target/release/vera64 serve --port 6510
```

The C64 and the 1541 have their ROMs built in, and those are used unless others are selected. A
folder called `roms` is a list of choices, and the place for the 1581's ROM (`dos1581-318045-02.bin`), which
`.d81` disks need. Fast loaders mostly need Commodore's 1541 DOS: put `dos1541-325302-01_901229-05.bin` there and
select it (see "The built-in ROMs").

A guide for driving VERA64 (from an agent or by hand) is in
`docs/vera64-guide.html`; print it from a browser for a PDF.

Other commands:

* `vera64 trace --roms D [--model c64c|c64|ntsc|newntsc|oldntsc] [--ram VICE_RAM] [--skip N] [--pad C] [--load PRG] [--pc HEX] --n N --out F`
  writes one line per instruction: `pc a x y sp flags clk`.
  With `--until-clk C --png F` it instead runs to the first instruction
  boundary after clock C (like VICE's `-limitcycles`) and saves a screenshot.
* `vera64 lorenz --roms D --dir SUITE [--only NAME] [--cia-old]` runs the Lorenz suite.
* Drive options for `trace`: `--d64 FILE` (turns on the 1541 and inserts the
  disk), `--drive` (drive with no disk), `--dtrace FILE` (drive instruction
  trace), `--poke ADDR=HEX,...` (e.g. type into the keyboard buffer),
  `--last K` (write only the last K instructions), `--dump-ram FILE`,
  `--lockstep` (catch the drive up after every C64 instruction).

  `--at N:ADDR=HEX,...` pokes after N instructions (type `RUN` later),
  `--checkpoint K` writes one line every K instructions with the C64's and
  the drive's last instruction (for long runs), `--save-image FILE` writes
  the disk image with any writes.
* Sound for `trace`/`boot`: `--wav FILE` records the SID output from power-on;
  `--no-sound` behaves like VICE with `+sound` (SID not emulated; reads give
  VICE's fallback values); `--sid-log FILE` writes every SID register write.
* External audio input: `--audio-in FILE` feeds a WAV into the SID's EXT IN pin;
  repeat it to queue a playlist, `--audio-once` plays it once instead of
  looping, `--audio-level X` sets the gain (0–2, 1 = unity); `serve`, `mcp` and
  `boot` take them as well. Files are streamed from disk — not loaded whole —
  and resampled and mixed down as they play, so a short file can loop for ever
  and the queue carries straight into the next file. Over the debug server /
  MCP: `audio` with `input`, `queue`, `loop`, `level`, `input_off`; in the GUI:
  File > Audio in (WAV)…, Queue audio in (WAV)…, Loop, Stop audio in and the
  level slider. The feed is outside the machine: a power cycle or reset starts
  an active feed over, a snapshot load keeps it going, and detaching it leaves
  exactly zero input.
* EXTIN.PRG and the track-info mailbox: `EXTIN.PRG` (in `projects/c64-extin`)
  is a tiny C64 control panel for the feed and a live track-info screen.
  Volume 15 throughout; F switches the filter in and out (FILTEX); M cycles
  the filter mode LOW, BAND, HIGH, NOTCH (low+high), LOW+BAND through `$D418`
  bits 4–6, written only when the mode really changes; R and SHIFT+R move the
  resonance 0–15 (`$D417` top half, FILTEX kept); W cycles an auto-wah (OFF,
  SLOW, MEDIUM, FAST, FOLLOW — the cutoff sweeps once a frame, or tracks the
  mailbox level); D restores the defaults (filter off, LOW, resonance 0,
  cutoff 2047, wah off); K toggles the KICK preset (filter on, LOW, cutoff 32,
  resonance 0, wah off — pressed again it restores what was set before, and R
  still tunes resonance on top) with `KICK` shown while it is on; + / - and
  CRSR UP/DOWN step the cutoff by 32, `,` and `.` by 4; RUN/STOP quits.
  Filter off is always the clean bypass. The screen shows the mode, resonance
  and wah beside the cutoff bar. VERA64 writes the feed's
  state into a 148-byte mailbox at `$C900` once per frame, but only while the
  program's signature `V64MAIL1` is at `$C900` and a WAV is attached: no
  signature, no writes. The block carries a 16-bit sequence at `+8` (written
  odd while updating, even when valid, so a reader can retry without ever
  seeing a half-written update), flags (`+10`: playing, finished, loop, tags
  used), gain (`+11`), a 0–255 level meter (`+12`), layout version 1 (`+13`),
  elapsed and total seconds (`+14`/`+16`) and 32 screen-code characters each
  for title (`+20`), artist (`+52`), album (`+84`) and next in queue (`+116`).
  Text is uppercased, accents stripped to plain letters, curly quotes,
  dashes, ellipses and stray symbols swapped for sensible C64 glyphs, and
  long fields cut with `..`. The on-screen meter is a peak envelope over the
  gained output with a 60 dB range. Without the mailbox (or once its updates
  stop for 45 jiffy ticks) EXTIN shows `NO TRACK INFO` and its controls still
  work. The feed code is `core/src/mailbox.rs`; `tests/scripts/mailbox.v64t`
  checks that nothing is written without the signature, the sequence
  protocol, tag and file-name fields, elapsed time and detaching;
  `tests/scripts/extin.v64t` drives EXTIN.PRG's keys and checks the SID
  registers and screen without a mailbox.
* `vera64 sidtest MODEL METHOD EVENTS OUT READS` replays a register stream
  through the SID alone (for comparing with reSID).
* `vera64 convert IN.d64 OUT.g64` writes the GCR that VICE (and vera64) build
  from a D64 as a G64.
* `vera64 pack audio IN.wav OUT.bin [--rate HZ]` packs a WAV into a REUAUDIO
  format-3 REU image (4-bit, 16 kHz default): DC removal, a 161-tap Blackman
  sinc low-pass at 0.42 * rate, linear resample, peak +/-7.2 around 7.5, 10 ms
  fades; 32-byte `REUR` header, then two samples per byte (high nibble first),
  $88 padding to a 256-byte page, zeros to a 4096-byte file multiple.
* `vera64 pack video --raw IN.raw --fps 24 --out OUT.reu [--audio WAV] [--size BYTES]
  [--cap N] [--hyst N] [--rawframes FILE] [--audiodata FILE] [--no-verify]`
  packs 320x200 8-bit gray frames and 8 kHz 4-bit audio into a BDV2 REU image
  for the BDVIDEO player: Bayer 8x8 dither with hysteresis (default 16),
  per-frame merge choice, token and data streams, 12-byte frame table, 16 KB
  zero block, audio at the end. Defaults: cap 200, size 16 MiB. Verify
  (default) decodes the finished image back and compares every frame.
* `vera64 pack art OUTDIR IMG.png ... [--cap N]` converts art
  sources into the in-game 128x80 cell art (16x10 cells of 8x8 hires pixels,
  one colour per cell from the palette minus yellow and light red, tiles
  shared through a pool capped at 80): writes `arts.bin`, `art_off.bin`,
  `art/N.rec` (with the two dummy load-address bytes), `art.h` and a
  `name_preview.png` per art. `--only-preview SRC.png OUT.png` converts one
  picture.
* `vera64 pack plate SRC.png OUT.bin [--preview OUT.png] [--bg N]` converts a
  plate into a multicolour picture (160x200 fat pixels, three of the
  16 VIC-II colours per 8x8 cell plus the background, 2x2 line/dot-swap
  ordered dither): `[bg]` + bitmap 8,000 + screen matrix 1,000 + colour RAM
  1,000.
* `vera64 pack screen SRC.png OUT.prg [--preview OUT.png] [--bg N]` writes the
  same picture as the boot loading screen: $A000 load address + bitmap +
  screen matrix + colour RAM (10,002 bytes), the output of the loading-screen
  converter.
  Input for the three image commands is PNG (RGB, RGBA, grayscale, palette or
  16-bit), BMP (8/24/32-bit) or binary PPM/PGM; crop, Lanczos resize, the 0.5
  blur and the float scoring follow the Python tools, so the outputs
  are byte-identical to what the original Python tools write
  (checked on photos and drawings of several sizes; the test script
  `packimg.v64t` compares every output with the Python tools' files for its
  picture). The debug server / MCP `pack` tool takes them as kind `art`
  (`images`, `out` folder, `cap`, or `preview` for one picture), `plate` and
  `screen` (`in`, `out`, `preview`, `bg`; `screen` with `load:true` goes into
  RAM at $A000); the GUI's Tools → Convert media… has Plate, Loading screen
  and Cell art beside the REU audio and video; test steps
  `pack art DIR IMG...`, `pack plate IMG OUT [preview P] [bg N]`,
  `pack screen IMG OUT [load]`.
  The packers live in their own crate, `pack/` (`vera64-pack`, nothing from
  the emulator; `lib.rs` has the audio and video, `img.rs` the image
  converters), which the CLI, the debug server (`pack`, also an MCP tool, with
  `load` to put the image straight into the REU) and the GUI (Tools → Convert
  media to an REU image…, which runs on a thread of its own) call; they replace
  the earlier Python packing scripts (`mkpack.py`, `encode.py`, `mkart.py`,
  `mc16.py`, `mkloadmc.py`) with byte-identical output.

The 1541 ROM goes in `ROMDIR` as `dos1541-325302-01_901229-05.bin` (VICE's name); `dos1541-325302-01+901229-05.bin`, `dos1541-901229-05.bin`, `dos1541.bin`, `1541.bin` or any other `dos1541*` file works too. The 1581's (`dos1581-318045-02.bin`, 32 KB, or any `dos1581*`) is only needed for `.d81` disks.

`--d64` (or `--disk`) and the server's `attach` take `.d64`, `.g64` or `.d81` files
(told apart by their contents) and make device 8 the drive the image needs.
`--drive 1581` starts with an empty 1581.

Checks: `tools/check.sh ROMDIR TESTDIR` (Klaus, Lorenz, and the VICE lockstep
checks when `x64sc` is installed; supplying a game disk to
`tools/check.sh` adds the boot check on D64 and G64). `tools/vice_cp.py` runs any disk against VICE in
checkpoint mode (add `--sound` to compare the audio too: VICE then runs in real
time), e.g.
`tools/vice_cp.py --roms R --disk game.d64 --keys '0:LOAD"*",8,1\r' --keys '1000000:RUN\r' --n 16000000`. `tools/vice_ref.sh` records a VICE
reference trace and `tools/vice_shot.sh` a VICE screenshot at a cycle (set
`VICE_ARGS="-model c64"` for the breadbin); `tools/cmptrace.py` and
`tools/cmpshot.py` compare. Set `VICE_WAV=file.wav` for `vice_ref.sh` to record
VICE's sound (it then runs without warp); `tools/cmpwav.py` compares two WAVs
sample by sample.

## The built-in ROMs

BASIC, KERNAL and the character set are Open ROMs
(<https://github.com/MEGA65/open-roms>, commit ad178db), with the BASIC finished
for VERA64 and a number of KERNAL fixes. The images are in `core/roms/` and compiled into the
CLI, the GUI and the web page; the complete source is in `open-roms/`.
`tools/build_roms.sh` builds them and copies them over; `--check` says whether they match.

| `--roms` | BASIC, KERNAL, characters | 1541 DOS | 1581 DOS |
|---|---|---|---|
| not given | built in | built in | from `./roms`, or a `roms` folder by the program |
| `open` | built in | built in | none |
| `open:DIR` | built in | from DIR | from DIR |
| `DIR` (or `$VERA64_ROMS`) | from DIR | from DIR | from DIR |

The built-in ROMs win unless others are selected: by naming a folder as above, with
`{"cmd":"roms","dos1541":"folder"}` (`"folder"`: the ROM folder's, `"open"`: the built-in one, a file path, or `"default"`),
or in the GUI's ROMs window, which remembers it. A named folder without a `dos1541*` file leaves the built-in DOS.
Inside VERA64 the "not given" source reads `open?FOLDER`.

A ROM folder is matched by name: `basic-901226-01.bin`, `kernal-901227-03.bin`,
`chargen-901225-01.bin` (or `basic`/`kernal`/`chargen`, `.bin` optional); failing those, any
`basic*` or `kernal*` file of 8 KB and any `chargen*` file of 4 KB (the first in
name order), so a patched or renamed ROM works as it is.

`{"cmd":"roms"}` shows what is in use and the choices; give a chip `"open"`, a file path or
`"default"`. BASIC goes on in the KERNAL's chip, so the two work only as a pair: change
one and the other follows (`note` in the reply), or the change is refused when there is nothing
to match it. `--roms DIR` with a mixed pair is an error.

BASIC is Microsoft's 6502 BASIC (MIT license) converted for this ROM, with new C64 parts; see
`open-roms/src/basic_v2/README.md`. `tests/openroms/` compares it with Commodore's as a black
box, on two folders of ROMs: BASIC sessions, disk files, STOP, vectors and chained
programs, and random expressions.

KERNAL fixes over that commit: PRINT# sent zero bytes; CHKIN and CKOUT used the
file number instead of the secondary address; CLOSE never reached the drive; a missing device wasn't
reported in the status byte (Krill's loader and others look for drives that way); UNTALK waited
for an answer; GETIN with no key and CLOSE of a file that isn't open returned an error; no
input from the screen; π and CHR$(224)–CHR$(255); typing went to the CMD file; shifted letters
came back as $61–$7A instead of $C1–$DA; and LOAD from tape never found the data block. Stage 34: CLALL
cleared the status byte, so a loader that closes its file before looking for the EOI waited forever; TALK gave the drive 3 ms to
take over the bus, too short for a 1541 now and then; and an interrupt between pulling ATN and CLK could end in a
false "device not present".

Known limits: no SAVE, VERIFY or data files on tape, no RS-232; programs that jump into
undocumented places of Commodore's KERNAL can fail (Airwolf 2's tape loader does);
Ghostbusters' tape isn't found (its leader is unusually short).

A `.v64s` snapshot taken with other ROMs that are at hand (built in, or in the ROM folder) switches
to them on loading. A runnable PRG taken on the built-in ROMs carries on only with the same ROMs
if the program was in, or returns to, the KERNAL or BASIC; the reply warns.

Comparing with VICE (`trace`, `testprog`, `lorenz`, `tools/check.sh`) needs the ROMs VICE runs: `--roms DIR`.

### The 1541's built-in DOS

`core/roms/dos1541_pascual.rom` is Pascual Candel Palazón's clean-room DOS (MIT license). It was taken
through direct access, memory commands and COPY; stage 32 finished it: relative files, directories of any size with
patterns, `LOAD"*"`, `OPEN 1,8,0`, placing blocks as the real drive does, and a faster disk codec. The source
is in `dos1541/`, with the list of changes in `dos1541/VERA64.md`; `tools/build_roms.sh` builds it too.

It was written from documentation and by watching a real DOS from the outside, never from a disassembly.
`tests/dos1541/` does the watching: the same BASIC programs on both, then screens and files are compared.

    export CBM_ROMS=/path/to/roms            # a folder with Commodore's C64 ROMs and 1541 DOS
    python3 tests/dos1541/rel.py cmp         # relative files, case by case
    python3 tests/dos1541/everyday.py        # LOAD, SAVE, directories, commands, direct access, full disk
    python3 tests/dos1541/dirbytes.py        # the directory's exact bytes
    python3 tests/openroms/bus.py $CBM_ROMS  # thousands of short TALKs: the built-in KERNAL with Commodore's DOS
    python3 tests/dos1541/soak.py 1 10       # random disk work: seed, number of programs
    python3 tests/dos1541/speed.py           # how long common jobs take

(`$DOS_ROMS` is what is compared, by default the built-in one.) Expected differences: the start-up message
(`73,PASCUAL DOS 1541`); the block count of a new relative file (0 on the original until it is written) and after an
append (one too many on the original); bytes left over after a file's end; and a relative record the original now and then loses
when `P` is sent once, a known bug of it.

What it can't do: fast loaders and copy protection that use the inside of Commodore's DOS. Krill's loader reads the
drive's ID at $E5C6 of that ROM, calls this one generic and falls back to the KERNAL: slower, but it loads. The program has to
be ready for it (see below). One `#`
channel at a time and not next to a file being written, one file written at a time (70 NO CHANNEL), no COPY of relative files.

**A KERNAL fallback needs the interrupt under control.** The KERNAL's serial routines allow interrupts again (CLI) before they return,
on Commodore's ROM as on this one. A program that loads with `$01` = `$35` and no handler at `$FFFE` crashes at the first
timer interrupt, on any generic drive (SD2IEC and others too). Switch the timer interrupt off before the first load
(`LDA #$7F : STA $DC0D : LDA $DC0D`) or set `$FFFE/$FFFF` first. Some commercial games have this problem in their boot code; with those
instructions in, it loads, plays, saves and restores on the built-in ROMs. From RUN to the title takes a bit over two minutes that way, under one with Commodore's
DOS and the fast loader.

A `.v64s` snapshot carries on with the DOS it was taken with, if that is built in or in the ROM folder.

## ctl: driving a running VERA64 from a shell

`vera64 ctl` sends one command to a running `vera64 serve` (127.0.0.1:6510)
or, with `--mcp`, to an MCP endpoint over HTTP (`vera64 mcp --http`, or the
GUI's `--mcp`; 127.0.0.1:6464), and prints the answer as text (or JSON with
`--json`). Over SSH that's the easy way in: no JSON to write, the same
commands on a headless server and on the machine on screen.

```
vera64 serve --port 6510 &
vera64 ctl wait READY.
vera64 ctl type 'LOAD"*",8,1\r'      # \r RETURN, \xNN PETSCII
vera64 ctl run 5s                    # or N frames, Nc cycles
vera64 ctl screen
vera64 ctl peek $0801 32             # hex dump
vera64 ctl poke $d020 02             # (--io: through the I/O map)
vera64 ctl break $0810               # then: run, step 3, regs, dis
vera64 ctl --mcp regs                # the GUI's machine (vera64-gui --mcp)
vera64 ctl call vic                  # any command / tool: call NAME key=value ...
vera64 ctl raw '{"cmd":"sid"}'
vera64 ctl batch script.txt          # one command a line, one connection
```

Commands: `regs`, `peek ADDR [LEN]`, `poke ADDR BYTE...`, `dis [ADDR] [N]`,
`screen`, `shot FILE [SCALE]`, `type TEXT`, `paste TEXT`, `run [N|Nf|Nc|Ns]`,
`step [N]`, `wait TEXT [FRAMES]`, `break ADDR [COND]`, `breaks`,
`unbreak ID|all`, `reset [soft]`, `load FILE`, `disk FILE`,
`tape FILE|play|stop|rewind|forward|record|eject|state`, `call`, `raw`,
`batch`, `help`. Addresses take `$hex`, `0xhex`, decimal or a symbol.
`$VERA64_PORT`, `$VERA64_MCP` (HOST:PORT) and `$VERA64_TOKEN` set the
defaults, so two instances (say 6510/6464 and 6610/6564) are one variable
apart. `tools/ctl_smoke.sh` (run by `check.sh`) checks it against a fresh
server.

## Debug server

TCP on 127.0.0.1, one JSON object per line in, one per line out. Every reply has
`"ok": true` or `"ok": false, "error": "..."`. Addresses may be numbers or
strings: `"$d020"`, `"0xd020"`, `"53280"`, or a symbol name after `symbols`.
`tools/v64.py` is a 15-line Python client.

```
{"cmd":"run","frames":120}                       boot to READY
{"cmd":"paste","text":"LOAD\"*\",8,1\r"}         fast text via the keyboard buffer
{"cmd":"type","text":"RUN\r"}                    real key presses, frame-timed
{"cmd":"keys","keys":["STOP","RESTORE"],"frames":3}
```

| Command | Arguments | What it does |
|---|---|---|
| `regs` / `info` | | PC, A, X, Y, SP, P, flags, clk, raster line, cycle, frame, IRQ/NMI state |
| `set_regs` | `pc a x y sp p` | set any registers |
| `step` | `n` | run n instructions |
| `run` | `cycles` / `frames` / `steps` / `until` | run until a limit, `until` PC, a breakpoint or a stop-watchpoint; returns `stop` = `breakpoint`, `watchpoint`, `until`, `cycles`, `frames`, `steps`, `jam`. Defaults to a 60 s limit |
| `break_add` | `pc`, `cond`, `log`, `capture` | breakpoint before the instruction at `pc`. `cond`: `a==$40 && mem[$d012]>=$80 \|\| x<3` (terms: `a x y sp p pc raster cycle clk mem[addr]`, ops `== != < <= > >= &`). `log:true` records and continues; `capture:[["$fb","$fc"]]` adds memory to the log entry |
| `break_list` / `break_del` / `break_clear` | `id` | |
| `watch_add` | `lo`, `hi`, `read`, `write`, `log` | watch a range; stops after the instruction unless `log:true` |
| `watch_clear` | | |
| `log` | `max` | drain logged breakpoint and watch hits (each with PC, clk, value) |
| `mem` | `addr`, `len`, `bank:"ram"` | hex dump; default is the CPU view without side effects |
| `mem_write` | `addr`, `hex`, `io` | write RAM (also under ROM and I/O); `io:true` writes through the memory map instead, so `$d020` is the VIC's border register |
| `disasm` | `addr`, `n` | disassembly with symbol names |
| `screen_text` | `offset` | the text screen decoded to ASCII (follows VIC bank and $D018); `offset:32` decodes a game font laid out as ASCII − 32 |
| `screenshot` | `path` | PNG (384×272, Pepto palette) |
| `type` / `paste` / `keys` | see above | keyboard input; `keys` also takes the joysticks as `JOY1_UP` … `JOY2_FIRE` (`UP DOWN LEFT RIGHT FIRE`); `paste` passes bytes 128–255 through as PETSCII |
| `snapshot_save` / `snapshot_load` / `snapshot_list` | `name`, `path` | full machine state in memory (`name`) or a `.v64s` file (`path`): branch and retry from any point |
| `snapshot_prg` | `path` | a runnable PRG of the machine now (see "Snapshots") |
| `cart` | `attach`, `detach`, `save` | the expansion port (see "Cartridges") |
| `tape` | `insert`, `autostart`, `key`, `new`, `save`, `seek`, `eject` | the datasette (see "Datasette") |
| `pack` | `kind` (audio/video), `in` or `raw`, `out`, `rate`, `fps`, `audio`, `size`, `cap`, `hyst`, `rawframes`, `audiodata`, `verify`, `load` | the converters (vera64-pack, as `vera64 pack`): a WAV into a REUAUDIO image, frames into a BDV2 image; `load` puts it straight into the REU; returns the report lines |
| `userport` | `device`: `sampler8`, `sampler4`, `none` | the user port: VICE's 8-bit stereo sampler or 4-bit sampler, hearing the audio feed (see "Audio in") |
| `roms` | `basic`, `kernal`, `chargen`, `dos1541`, `dos1581` (a path or `"default"`), `apply` | the ROMs in use and the folder's files that fit each chip; pick one, then a power cycle (the disk stays in) |
| `load_prg` | `path`, `basic` | load a PRG into RAM (sets BASIC end pointers unless `basic:false`) |
| `symbols` | `path` | load cc65 `ld65 -Ln` labels (or VICE `al C:xxxx .name` files) |
| `profile` / `profile_report` / `profile_map` | `on` / `top`, `sort`, `folded` / `path`, `scale` | the cycle profiler (see "Profiler") |
| `debuginfo` | `path`, `breakpoints` | load cc65 or KickAssembler debug info (see "Source-level debugging"); KickAssembler `.break`s become breakpoints unless `breakpoints:false` |
| `where` | `addr` | the C and assembler line (with text), function, segment of an address (default PC) |
| `source` | `file`, `line`, `n` | source lines around the PC (or file:line) with their addresses and current / breakpoint marks |
| `step_line` / `finish` | `over`, `level`, `max` | step by source line (into, or over calls) / run until the function returns |
| `trace` | `on`, `max` / `n` | instruction ring buffer; read the last n |
| `vic` / `cia` | `n` = 1 or 2 | chip state and models |
| `sprites` | | all 8 sprites: x, y, enabled, DMA, pointer, colour, MC/expand/priority, collision registers |
| `reset` | `hard`, `keep_drive`, `keep_cart`, `model` = `c64c`/`c64`/`ntsc`/`newntsc`/`oldntsc`, `cia` = `6526`/`6526a` | power cycle (keeps the model unless one is given, and a cartridge in its slot unless `keep_cart:false`; `keep_drive:true` also keeps the drive and its disk, as the GUI does) |
| `drive` | `enable`, `type` = `1541`/`1581`, `attach` = path, `save` = path, `detach` | turn on the drive / make device 8 that drive (switched on fresh, no disk) / insert a `.d64`, `.g64` or `.d81`, bringing the drive it needs / write the image with anything the drive wrote / remove the disk; returns the image type, whether it was written to, whether the flux-level path is active, drive CPU registers, clk, track/half track, head offset, motor, LED, both VIAs (a 1581: side, disk change, CIA, WD1772) and the IEC lines |
| `drive_mem` / `drive_disasm` | `addr`, `len` / `n` | drive memory (RAM, VIAs, ROM) without side effects; disassembly from the drive PC |
| `drive_break_add` / `drive_break_del` / `drive_break_list` | `pc` | drive breakpoints; `run` stops with `stop:"drive_breakpoint"` and the drive registers. While any are set the drive is caught up after every C64 instruction, which does not change timing (the disk only turns when the drive touches it) |
| `sid` | | SID state without side effects: model, registers, per voice frequency/pulse/waveform/gate/ADSR/envelope level and state/accumulator/noise register, filter, OSC3, ENV3, data bus, output |
| `audio` | `record`, `save` = path, `rate` = Hz, `bits` = 8 or 16, `input` = path, `queue` = path or list, `loop`, `level`, `input_off` | start/stop collecting 48 kHz samples; write them as a WAV — `rate` (1000–48000 Hz) and `bits` (8 or 16) box-average the capture down for a longer, smaller file (8 kHz 8-bit: 21 s per 1541 disk); feed a WAV into the SID's EXT IN pin (streamed from disk, looping unless `loop:false`), `queue` names a file or a list to play next, `level` 0–2 (default 1), `input_off` detaches it (exactly zero input again); returns the feed: attached, active, finished, file, files, index, queued, loop, level, seconds, duration, rate, channels, bits, title, artist, album, tags, next, vu, fed, error |
| `drive_log` | `on`, `clear`, `n` | event log with drive clocks: motor on/off, head steps (half tracks), speed zone, ATN asserted/released |
| `quit` | | stop the server |

Typical loop for chasing a bug:

```
{"cmd":"symbols","path":"game.lbl"}
{"cmd":"break_add","pc":"game_loop","cond":"mem[$d012]>$f0"}
{"cmd":"watch_add","lo":"$c000","hi":"$c0ff","write":true,"log":true}
{"cmd":"run","frames":600}
{"cmd":"log"}
{"cmd":"snapshot_save","name":"before_fight"}
```

Watching a load from the drive side:

```
{"cmd":"drive","attach":"game.d64"}
{"cmd":"run","frames":150}
{"cmd":"drive_log","on":true}
{"cmd":"type","text":"LOAD\"*\",8,1\r"}
{"cmd":"drive_break_add","pc":"$f3c1"}          DOS reads a sector header
{"cmd":"run","frames":600}
{"cmd":"drive"}                                  track, head offset, VIA state
{"cmd":"drive_log","n":20}
```

## GUI

```
cargo build --release -p vera64-gui
vera64-gui [--roms DIR] [--model c64c|c64|ntsc|newntsc|oldntsc] [--dbg game.dbg] [--mcp 127.0.0.1:6464 [--token T]] [game.d64|game.g64|game.d81|game.prg]
```

It starts on the built-in ROMs, unless `--roms DIR` or `$VERA64_ROMS` names a folder. The
last ROM folder used, or a `roms` folder here or next to the program, gives the drive's DOS
ROMs and the choices in Machine → ROMs…. A disk or PRG
on the command line, dropped on the window or opened with File → Autostart is
started the way you would by hand: reset, `LOAD"*",8,1` on the real 1541, `RUN`.

* **Screen**: the full PAL frame with borders, integer-scaled (View → PAL pixel
  aspect for the real 0.94 pixel shape).
* **Sound**: the SID through the default output device (cpal), resampled from
  48 kHz to the device rate. The machine runs on the wall clock at PAL speed
  (50.12 frames/s), nudged by the sound queue so picture and sound never drift.
* **Keyboard**: letters, digits, Space, Return, cursor keys, F1–F8, Backspace
  (DEL), Insert (INST), Home, Esc (RUN/STOP), Page Up (RESTORE), Tab/Ctrl
  (CTRL), Alt (C=) by key; punctuation by the character your keyboard types, so
  `"`, `$`, `*` etc. come out right on any layout. Quick taps are held for at
  least 3 frames so programs see them. View → Keyboard help shows the map.
* **Drive**: device 8 follows the disk image (`.d64`/`.g64` a 1541, `.d81` a
  1581); Machine → Drive 8 picks one by hand, empty. A power cycle or a change
  of machine model keeps the drive and the disk in it.
* **Joystick**: Machine → cursor keys + Space as joystick, port 2 or 1.
* **Host keys**: F9 pause, F10 warp, F11 debugger, F12 reset, Shift+F12 power cycle.
* **Menus**: insert/eject/save disk images (writes are kept: "Save disk image
  as…"), load a PRG, the Tape menu (insert or autostart a `.tap`/`.t64`, PLAY,
  STOP, REWIND, FAST FORWARD, RECORD, a blank tape, save, eject; the menu title
  shows the key down and the counter), the REU (Create REU at a size, Load REU
  image… — with no REU, or a smaller one, one big enough for the image goes in —
  Save REU image as…, Remove REU), Machine → ROMs… (a KERNAL, BASIC, character
  ROM and drive DOS for each: the built-in ones, the ROM folder's files that fit the chip, such as
  several kernals side by side, or any file of the right size by Browse; one button takes
  all of the folder's C64 ROMs; Apply
  power cycles with them and keeps the disk in; the picks are remembered, and
  the ROM folder can be changed there), Tools → Convert media to an REU
  image… (audio or video, the packers' options, Convert or Convert and load
  into the REU, the report in the window), About (version, credits, licence, the
  ROMs and machine in use), screenshot, record sound to WAV, audio in for the
  SID's EXT IN pin (File → Audio in (WAV)…, Queue audio in (WAV)…, File →
  Stop audio in; a Loop checkbox and a level slider, 0–2; the status row shows
  the file and its seconds of duration and how many are queued), quick
  snapshot save/load, C64 or C64C, PAL or NTSC (and the early 6567R56A),
  reset/power cycle.
* **Debugger panel** (F11): run/pause/step/frame, registers, disassembly at
  PC, breakpoints (a hit pauses the machine and opens the panel), memory view,
  1541 and SID state; with debug info loaded (File → Load debug info, or
  `--dbg`), the source around the PC (click a line for a breakpoint) and
  Step line / Next line / Finish.
* **MCP server**: `--mcp ADDR` or the GUI's Start MCP server serves the running
  machine as MCP tools over HTTP. The agent and you share one C64: it can load,
  type, set breakpoints and take `frame`s while you watch; the status bar shows
  the agent is driving while one of its calls has the machine.

Linux needs the ALSA development package to build (`libasound2-dev`); Windows
and macOS need nothing extra.

## MCP

`vera64 mcp` runs one emulator and serves it as MCP tools.

```
vera64 mcp [--roms DIR | --roms open:DIR] [--d64 game.d64] [--model c64c|c64|ntsc|newntsc|oldntsc]           # stdio
vera64 mcp --http 127.0.0.1:6464                          # Streamable HTTP at /mcp
vera64 mcp --http 0.0.0.0:6464 --token SECRET             # on the LAN, with a bearer token
```

Client configuration (the usual `mcpServers` form; Claude Code,
Claude Desktop and most clients take this):

```json
{
  "mcpServers": {
    "vera64": {
      "command": "/path/to/vera64",
      "args": ["mcp", "--roms", "/path/to/roms"]
    }
  }
}
```

Claude Code: `claude mcp add vera64 -- /path/to/vera64 mcp --roms /path/to/roms`.
Over the network either use HTTP (`"url": "http://host:6464/mcp"` with an
`Authorization: Bearer SECRET` header) or run the stdio server through SSH:
`"command": "ssh", "args": ["host", "/path/to/vera64", "mcp", "--roms", "/path/to/roms"]`.

The HTTP transport answers POSTs with plain JSON (no SSE stream), refuses
requests whose `Origin` isn't a local page (DNS-rebinding guard), and checks
the token when one is set. It binds wherever `--http` says; keep it on
127.0.0.1 unless you set a token.

Tools — every debug-server command (same arguments, see the table above:
`regs`, `run`, `step`, `reset`, breakpoints, watches, `mem`, `disasm`,
`type`/`keys`/`paste`, snapshots, `vic`/`sprites`/`cia`/`sid`, `audio`, all
`drive*` commands, …) plus three made for agents:

| Tool | What it does |
|---|---|
| `load_disk` | reset, insert a `.d64`/`.g64`/`.d81`, wait for `READY.`, type `LOAD"*",8,1` (or `file`), wait for the load, `RUN` |
| `frame` | the current frame as an image (PNG, 1–4× scale) plus the decoded text screen and the registers — the way to see games with their own fonts or bitmaps |
| `run_until_text` | run until the text screen shows a string (KERNAL-font text screens) |

five for source-level debugging: `debuginfo`, `where`, `source`,
`step_line`, `finish` (see "Source-level debugging"), and three for the
profiler: `profile`, `profile_report`, `profile_map` (see "Profiler").

Tool errors (bad address, no drive, …) come back as MCP tool errors with the
reason, so the agent can correct itself. `tools/mcp_smoke.py` is a
dependency-free check; the official MCP Python SDK client also works with both
transports (checked with `mcp` 2.3: initialize, list, call, images, errors).

## NTSC

```
{"cmd":"reset","model":"ntsc"}       # C64 NTSC: 6567R8, 6526, 6581
{"cmd":"reset","model":"newntsc"}    # C64C NTSC: 8562, 6526A, 8580
{"cmd":"reset","model":"oldntsc"}    # early NTSC: 6567R56A
{"cmd":"vic"}                        # standard, cycles per line, lines, clock, frame rate, screen size
```

| | PAL (`c64c`, `c64`) | NTSC (`ntsc`, `newntsc`) | old NTSC (`oldntsc`) |
|---|---|---|---|
| cycles per line × lines | 63 × 312 | 65 × 263 | 64 × 262 |
| cycles per frame | 19,656 | 17,095 | 16,768 |
| CPU clock | 985,248 Hz | 1,022,730 Hz | 1,022,730 Hz |
| frames per second | 50.12 | 59.83 | 60.99 |
| screen (VICE normal borders) | 384 × 272, lines 16–287 | 384 × 247, lines 28–262 then 0–11 | the same |
| TOD clocks | 50 Hz | 60 Hz | 60 Hz |

The VIC-II's cycle tables (which cycle fetches what, when BA goes low for
each sprite, where the borders are checked, the X position of each cycle,
including the NTSC chips' cycles that repeat X $184) are generated from VICE's
`vicii-chip-model.c` (`scripts/gen_cycletab.py` → `core/src/vic_tables.rs`) and
turned into per-cycle flags the way `vicii_chip_model_set` does, so all six
chips run through the same cycle code. The NTSC screen shows the first lines
of the next frame (0–11) below line 262, as VICE does, and the frame is
complete (vsync) after line 11. The 1541's catch-up sync factor, the SID's
resampling FIR and the SID's reset lag follow the clock; the KERNAL works out
PAL/NTSC itself ($02A6 = 0 on NTSC).

A power cycle keeps the model. Snapshots carry it: a `.v64s` taken on NTSC
loads into a PAL session as an NTSC machine (the SID's FIR is rebuilt for its
clock). The profiler, the frame map, test-script durations (`3s` is about 179 NTSC
frames), the GUI's frame pacing and pixel aspect (0.75 on NTSC) and the web
page's canvas all follow the machine. `tests/scripts/ntsc.v64t` boots all three,
checks the KERNAL's flag and the screen, and round-trips an NTSC snapshot
through a PAL session.

In the GUI: Machine → C64C/C64 PAL, C64C/C64 NTSC, early C64 NTSC. In the web
page: the model button cycles through the five. CLI: `--model ntsc` etc. for
`trace`, `boot`, `mcp` and the GUI.

## PAL-N: the Drean C64

`{"cmd":"reset","model":"drean"}` (or `paln`; `--model drean`): the C64 made
in Argentina, with the 6572 VIC-II, 6526 CIAs and a 6581. It has NTSC's
65-cycle line and PAL's 312 lines: 20,280 cycles a frame at 1,023,440 Hz,
50.47 frames a second, the 384 × 272 PAL screen and 50 Hz TOD clocks. The
KERNAL takes it for a PAL machine ($02A6 = 1), so programs that count 63
cycles a line on PAL go wrong here: a good test for raster code. As in VICE
it runs the NTSC cycle table over 312 lines. Checked by `check.sh` like the
NTSC models: boot, VIC-II stress, two screenshots, SID trace and audio, and
a 1541 load all match `x64sc -model drean`.

## Snapshots

```
{"cmd":"snapshot_save","path":"game.v64s"}      # the whole machine to a file
{"cmd":"snapshot_load","path":"game.v64s"}      # … and back, exactly
{"cmd":"snapshot_prg","path":"game.prg"}        # a PRG that carries on from here, on any C64
```

**Snapshot files** (`.v64s`) hold everything VERA64 emulates: the CPU, RAM,
colour RAM, the VIC-II, both CIAs, the SID (reSID's whole state), the 1541
with its own CPU, VIAs, head position and the disk with whatever was written
to it, and the cartridge with its banks, RAM and flash. Loading one carries on
cycle for cycle — a snapshot taken in the middle of a disk load (Krill's
loader, drive busy) and loaded into a fresh VERA64 gives the same frames,
registers and sound samples as the run it was taken from. They are about
70–150 KB (deflate-compressed). The ROMs are not stored, only checksums: the
loading machine supplies its own and is warned if they differ. The format
carries a version number; a file from another format version is refused.

**Runnable PRGs** (`snapshot_prg`) are the same idea as a freezer cartridge's
"save to disk", but the result is an ordinary PRG: LOAD and RUN it on a real
C64, in VICE or in VERA64 and the program carries on where the snapshot was
taken (checked in VICE 3.7.1 with California Games). The PRG
(loads at $0801, ends below $D000) holds all 64 KB of RAM compressed, colour
RAM, the VIC-II, SID and CIA registers (timers with their counters and
latches, TOD, interrupt masks), $00/$01 and the CPU registers. Its loader
puts colour RAM back, moves the compressed RAM to the top of memory and its
restore code into a stretch of the snapshot's RAM that repeats (one byte, or
a short pattern like the power-on $00/$FF blocks), unpacks all of RAM — zero
page and stack included; the unpacker uses neither — sets the chips, refills
its own stretch and RTIs into the program. Unpacking takes about 4–5 seconds.

What a PRG can't bring back: the 1541 (it warns if the drive was busy), a
cartridge (it warns), the SID's envelopes and oscillator phases (its registers
are set, so notes start again), pending interrupts and collision latches, and
the exact raster position. Two small leftovers stay in memory: the last
50–200 bytes of the restore code (inside the repeating stretch, which the
program wasn't using) and the three stack bytes just below SP used for the
RTI; the reply says where.

In the GUI: Snapshot → Save snapshot file / Load snapshot file / Save as
runnable PRG (and dropping a `.v64s` loads it). In the web page: Save
snapshot, Save as PRG, and opening a `.v64s`. In tests: `save snapshot FILE`,
`load snapshot FILE`, `save prg FILE` (`tests/scripts/snapshot.v64t` saves a
PRG while a raster interrupt runs, starts over, RUNs the PRG and checks the
interrupt, the main loop and a marker in memory are all back).

## Cartridges

```
{"cmd":"cart","attach":"game.crt"}     # insert and reset
{"cmd":"cart"}                         # type, mode (8K / 16K / Ultimax / off), banks
{"cmd":"cart","save":"game.crt"}       # write it back, with what was written to its flash
{"cmd":"cart","detach":true}
```

`.crt` images of these types, ported from VICE's cartridge code:

| Type | What it does |
|---|---|
| 0 Normal | 8K (ROML at $8000), 16K (ROMH at $A000 in place of BASIC) or Ultimax (ROMH at $E000, no KERNAL, RAM only at $0000-$0FFF), from the header's EXROM/GAME |
| 5 Ocean | 128/256 KB in 16K mode with ROMH mirroring the ROML bank, 512 KB in 8K mode; bank in $DE00 |
| 19 Magic Desk | 8 KB banks at $8000; bit 7 of $DE00 turns the cartridge off |
| 32 EasyFlash | 64 banks of ROML and ROMH in two AM29F040B flash chips (a cartridge carrying EAPI gets VICE's own AM29F040 driver at ROMH bank 0 $1800 on attach, as VICE does); $DE00 bank, $DE02 mode (Ultimax at power-on, so the cartridge's reset vector boots it); 256 bytes of RAM at $DF00; the flash chips are VICE's flash040core.c: unlock sequences, autoselect (ID $01/$A4), byte programming (instant, as in VICE; programming a 1 over a 0 gives the DQ7/DQ5 error status until $F0), sector erase with its 50-cycle window for more sectors and 1,000,000 cycles (about a second) per 64 KB sector, chip erase in 8,000,000, erase suspend/resume, and the status reads while an erase runs (DQ6 toggles on every read, DQ3 set once it has started). The erase steps fire when x64sc's alarms do: after the CPU's access in the same cycle, or — when the cycle was stolen by the VIC-II — just before the CPU's next read, rescheduling from there. Saved back with `save` |
| 4 Simons' BASIC | 16K; reading IO1 switches to 8K, writing to 16K |
| 7 Fun Play | banks and on/off in $DE00 |
| 8 Super Games | banks and mode in $DF00, with the latch bit |
| 10 Epyx FastLoad | the ROM is on while its "capacitor" is discharged by IO1 or ROML reads, off 512 cycles after the last; the last page of the ROM at IO2 |
| 15 C64 Game System | bank from the IO1 address written; reading IO1 selects bank 0 |
| 17 Dinamic | bank from the IO1 address read |

The memory map is the PLA's full 32-entry table (CPU port bits with EXROM and
GAME, as VICE's c64meminit.c), IO1/IO2 reads that no cartridge drives give the
VIC-II's last bus value as on the real machine, and in Ultimax mode the VIC-II
fetches from ROMH (its $3000-$3FFF is ROMH's last 4 KB) and sees no character
ROM. Snapshots keep the cartridge.

**Freezers**, ported from VICE's actionreplay.c, atomicpower.c,
retroreplay.c and final3.c with the c64cartmem.c hooks they rely on:

| Type | What it does |
|---|---|
| 1 Action Replay 4.2/5/6 | 32 KB ROM in 4 banks, 8 KB RAM; $DE00: GAME/EXROM, bank, RAM at ROML and $DF00, disable, release freeze; a read of $DE00 writes the register with the bus value (R/W isn't decoded); the broken mode $22 (cartridge RAM ORed with C64 RAM at ROML) |
| 9 Atomic Power / Nordic Power | as AR, plus RAM at $A000 in mode $22 ("Nordic Power mode"); the VIC-II always sees RAM mode |
| 36 Retro Replay / Nordic Replay | 64 KB of ROM in 8 banks, 32 KB RAM in 4 banks; $DE01 written once (AllowBank, NoFreeze, the REU-compatible map); the frozen state that ignores the mode bits until bit 6 acknowledges it; Nordic Replay (header revision 1) with RAM at $A000; the freeze button's status in $DE00 bit 2. Flash mode (the jumper) and the clock port aren't done |
| 3 The Final Cartridge III (and III+) | 4 (16) banks of 16 KB, IO1/IO2 mirroring the bank's last two pages, the register at $DFFF (bank, GAME, EXROM, NMI, hide) |
| 53 Pagefox | 64 KB ROM (two EPROMs) and 32 KB RAM in 16K mode; the write-only register at $DE80-$DEFF (bank select, chip select: EPROM "79", "ZS3", RAM, empty; off); writes to $8000-$BFFF go to the RAM (when selected) and C64 RAM both, as in VICE |

Writes under ROML and ROMH outside Ultimax go where VICE sends them (to the
cartridge RAM and C64 RAM both, or only one). The VIC-II sees a freezer's map
in phi1 apart from the CPU's: the Retro Replay, say, keeps the VIC-II out of
Ultimax unless frozen, while its screen-matrix fetches (phi2) follow the CPU.

**The freeze button** (`{"cmd":"cart","freeze":true}`, the `freeze` test
step, Cartridge → Freeze in the GUI, Freeze in the web page) works as in
VICE: the cartridge pulls NMI, and 3 cycles later maps itself in as Ultimax
(Action Replay, Atomic Power and Retro Replay in bank 0, the Final Cartridge
III in its current bank), so the CPU takes the NMI vector from its ROM. VICE
presses the button at a random moment within the next frame; VERA64 presses
it `delay` cycles from now (default 1), so a freeze is repeatable.

`tests/scripts/data/carts/` has ten test cartridges with their sources
(`build.sh` makes them with cc65 and `tools/mkcrt.py`): 8K, 16K, Ultimax
(with its own font in ROMH, which the VIC-II displays), Ocean 128 KB, Magic
Desk 64 KB, EasyFlash (banking, its RAM, programming a flash byte) and an
EasyFlash save slot (`efsave`: erasing a sector while polling the toggle bit
— 47,550 polls, a second of C64 time — programming 16 bytes with data
polling, erasing two sectors in one command, the chip ID, a programming
error), an Action Replay and a Retro Replay with the same freezer test ROM
(`freezer.s`: boots, switches itself off, and its freeze handler at $FF00
writes and reads back the cartridge RAM, marks the screen and returns
through RAM), and a Final Cartridge III (`fc3.s`: banks through $DFFF,
read back through ROML and the IO2 mirror, and a freeze). Each
boots instruction for instruction like VICE 3.7.1 for 983,039 instructions
(`tools/check.sh`), with the same screen pixel for pixel, and
`tests/scripts/carts.v64t` checks what each reports, saves the EasyFlash
image with the programmed byte, re-inserts it, and round-trips a snapshot with
the cartridge in.

In the GUI: File → Attach cartridge / Save cartridge image / Detach cartridge
(or drop a `.crt`), with the type and mode in the status bar. In the web page:
open or drop a `.crt`, Remove cart, Save cart. With the CLI: `--cart game.crt`
for `trace` and `boot`.

## REU

```
{"cmd":"reu","size":512}           # plug in a 1750 (128 = 1700, 256 = 1764, 1024 ... 16384)
{"cmd":"reu"}                      # its registers, addresses, length, status, IRQ
{"cmd":"reu","save":"ram.reu"}     # its RAM to a file (and "load" back)
{"cmd":"reu","detach":true}
```

The REC (VICE reu.c): status (the 256K-chips bit, end of block, verify
error, interrupt; bits 5-7 clear on read), command (execute, autoload, the
$FF00 trigger), C64 and REU addresses with their autoload shadows, the
length (0 = 64 KB), interrupt mask, address control (fixed C64 / fixed REU
address); the unused bits read as 1; registers $DF0B-$DF1F read $FF and
mirror through IO2. The four transfers: C64 → REU, REU → C64, swap and
verify (stopping at the first difference, with the 17xx's odd last-byte
behaviour). The REC's 19-bit address wraps at 512 KB (the 1700 at 128 KB);
bigger REUs have the upper bank bits as a latch on the DRAM's address lines;
addresses past the fitted DRAM read what the REU's bus latch last held. The
REU can't reach the CPU port at $00/$01 (its DMA sees the RAM there).

Timing is x64sc's: writing the command (or $FF00, when armed — also by the
first, unmodified write of an RMW instruction, whose real write is then
lost) pulls BA, and the transfer runs before the CPU's next read, one bus
cycle per byte, the VIC-II clocked alongside. When the VIC-II pulls BA the
REU waits; writes go on for the two cycles BA is low before AEC, reads stop
at once, and the REU gets the cycle in which sprite 0's DMA is being
switched on. The CIAs, the drive and everything else run on during the
transfer, and the IRQ delay after it counts as one stolen stretch.

`--reu KB` for `trace`, `boot` and `testprog`; `reu 512` / `reu off` in test
scripts (`tests/scripts/reu.v64t`: every transfer type, autoload, a fixed
address and the $FF00 trigger); Cartridge → REU in the GUI; the REU menu in
the web page. A power cycle keeps the REU plugged in, with its RAM back in
the power-on pattern VICE uses; snapshots carry it with all its RAM.

## GeoRAM

```
{"cmd":"georam","size":512}        # plug one in (KB: 64 ... 4096; the original is 512)
{"cmd":"georam"}                   # size, page, block, the window's offset
{"cmd":"georam","save":"g.bin"}    # its RAM to a file (and "load" back)
{"cmd":"georam","detach":true}
```

Paged RAM without DMA (VICE georam.c): 256 bytes of it show at $DE00-$DEFF,
$DFFE (and every even address from $DF80) picks one of 64 pages in a 16 KB
block, $DFFF (odd addresses) the block. The registers are write-only and wrap
at the size. A reset goes back to page 0 and keeps the RAM; a power cycle
fills it with VICE's pattern. A GeoRAM and a REU answer at the same
addresses, so plugging one in takes the other out. `--georam KB`;
`georam 512` / `georam off` in test scripts; File → GeoRAM in the GUI.
VICE's GeoRAM tests pass (4 of 4).

## Mouse and paddles

```
{"cmd":"port","port":1,"device":"mouse"}            # a 1351; "paddles"; "none"
{"cmd":"port","port":1,"move":[20,-8]}              # counts (two a pixel in most drivers), dy down
{"cmd":"port","port":1,"left":true}                 # hold the left button (false lets go)
{"cmd":"port","port":2,"device":"paddles","x":100,"y":200,"left":true}
{"cmd":"port"}                                      # both ports, and the pots as last sampled
```

Read as VICE reads them: the SID samples POT X/Y every 512 cycles from the
port CIA 1 PA6/7 select; both ports at once put the two pots in parallel;
none selected reads $FF. The 1351 gives its position modulo 128 plus $40 (up
counts up), left button = fire, right = up. The paddles' buttons are left (X)
and right (Y). Movement is fed in at most 62 counts a frame, because a driver
that looks once a frame takes a change of 64 or more for a move the other
way; a long move carries on over the next frames. That pacing is VERA64's
own (VICE spreads host movement over real time). With a mouse in either port,
idle, a program reading both pots and $DC01 under all four port settings
matches VICE instruction for instruction. While a mouse or paddles are in,
the pots are theirs and the EXT IN level isn't on POT X.

CLI `--port1 mouse`, `--port2 paddles,100,200`; test steps `mouse 1`,
`mouse 1 move 20 -8`, `mouse 1 left` / `left up`, `paddles 2 100 200`. In the
GUI, Machine → Control ports: click the picture to give the C64 the mouse,
Alt+M or a middle click to get it back; paddles follow the pointer over the
picture.

## Stereo: a second SID

```
{"cmd":"sid","second":"$D420"}                 # $D420-$D7E0 or $DE00-$DFE0, steps of $20
{"cmd":"sid","second":"$DE00","model":"6581"}  # a different chip from the first
{"cmd":"sid","n":2}                            # its state
{"cmd":"sid","second":"off"}
```

Both chips run on the same clock and sample grid. Recordings (`audio save`,
`--wav`) and the GUI's sound are stereo, left the SID at $D400, right the
second; `"mono":true` (or `--wav-mono`) mixes them as VICE does. The EXT IN
feed goes to the first SID only. `--sid2 d420[,6581|8580]`; `sid2 $d420` /
`sid2 off` and `expect audio left|right silent|nonsilent` in test scripts;
Machine → Second SID in the GUI. The web page plays both, mixed, when a
snapshot has two. Checked against x64sc with `tests/stereotest.s`, which
plays both chips and reads both back: the CPU trace and every sample of the
stereo recording match with the second SID at $D420 and $DE00 (8580) and
$D420 (6581), and so does the mono mix.

## Datasette

```
{"cmd":"tape","insert":"game.tap"}      # a .tap in the datasette (a .t64: its first file, or "file":N, goes into memory)
{"cmd":"tape","autostart":"game.tap"}   # ... and PLAY, LOAD, RUN
{"cmd":"tape","key":"play"}             # play, stop, rewind, forward, record
{"cmd":"tape","new":"blank"}            # a blank tape to SAVE onto (then key record)
{"cmd":"tape","save":"out.tap"}         # the tape, with anything recorded, as a .tap
{"cmd":"tape","seek":12000}             # move to byte 12000 of the pulse data at once (a debugger convenience)
{"cmd":"tape"}                          # key, motor, sense, position, counter and length in seconds, pulses sent
```

Ported from VICE's datasette.c with its default settings. The keys pull the
sense line, which the C64 reads as `$01` bit 4 (0 = a key is down); the
motor runs while `$01` bit 5 is driven low, starting and stopping 32,000
cycles after the line changes. Each pulse on the tape pulls CIA 1's FLAG
line (`$DC0D` bit 4). TAP version 0 reads a zero byte as 20,000 cycles,
versions 1 and 2 as a 24-bit length; every short gap gets VICE's one cycle
of speed tuning and VICE's tape wobble (amplitude 1000, frequency 1000);
gaps over 100,000 cycles are cut into pieces. Rewind and fast forward run at
the real tape speed (faster as the reel fills), and the keys pop up at
either end of the tape. Recording writes one TAP byte (or a long gap) per
rising edge of the write line (`$01` bit 3), as VICE does; SAVE in BASIC
and anything that writes the cassette port directly work.

As on a real C64, the KERNAL itself turns the motor on whenever a key is
down and its interlock (`$C0`) is clear — so after a LOAD, press STOP
before REWIND, or the motor stays off. The datasette is on a reset in
VICE's way: the keys go up and the tape goes back to its start.

The datasette's alarm is dispatched where x64sc dispatches its alarms: at
the start of a cycle, before the interrupt delay is counted (so a pulse can
raise IRQ in time to be taken at the end of that same instruction), and
after a VIC-II or REU steal, not during one.

`--tape FILE` (with `--tape-play`, `--tape-play-late` after `--skip`,
`--tape-at N:KEY`, `--tape-wobble AMP[,FREQ]` and `--save-tape FILE`) for
`trace`; `tape …` steps in test scripts (`tests/scripts/tape.v64t`: PRESS
PLAY, LOAD and RUN from v1 and v0 files, SAVE onto a blank tape, rewind and
LOAD it back, a `.t64`); the Tape menu in the GUI (insert, autostart, the
five keys, a blank tape, save, eject, the counter in the menu bar); the tape
buttons in the web page. Snapshots carry the tape, its position and any
recording. `tools/prg2tap.py in.prg out.tap NAME [--version 0|1]` writes a
PRG in the KERNAL's own tape format (both blocks recorded twice), for
tests. Not done: turbo-loader-specific checks (they read the same pulses,
so they should work, but none has been compared with VICE yet), the
datasette's sound, tape counter resets and the C16/Plus4 half-wave formats.

## Profiler

```
{"cmd":"profile","on":true}                     # start (clears); costs about 5 % speed
{"cmd":"run","frames":250}                      # … let it run
{"cmd":"profile_report","top":20}               # what took the time
{"cmd":"profile_map","path":"frame.png"}        # the last whole frame, by routine
{"cmd":"profile_report","folded":"x.folded"}    # also folded stacks for flamegraph.pl / speedscope
{"cmd":"profile","on":false}
```

While it is on, every instruction's cycles (DMA stalls included, as the CPU
sees them) go to three places: its address, the routine that is running, and
the beam position (raster line and cycle) it ran at.

* **Routines** come from a shadow call stack: a JSR starts one, an interrupt
  starts one (its entry is the vector target, e.g. `IRQ KERNAL $FF48`), and
  it ends when the stack pointer rises above its return address — RTS, RTI,
  or a `PLA PLA` that drops it, so return-address tricks don't confuse it.
  Each routine has its calls, **self** cycles (its own instructions),
  **inclusive** cycles (with what it calls — but not interrupts that arrived
  meanwhile, which are counted on their own), its share of the time, and its
  **raster lines per frame**, average and worst, over the profiled frames
  (63 cycles = one PAL line, 312 lines = a frame).
* **Names** come from the debug info's functions, then labels (`symbols`
  with an `ld65 -Ln` or VICE label file — load one to name cc65's runtime
  routines, which the debug file doesn't), then `KERNAL $xxxx` / `BASIC $xxxx`
  for ROM code, then the address.
* **The report** also has cycles by code region (the function or nearest
  label each instruction belongs to — no call tracking needed), the hottest
  source lines with their text (with `debuginfo`), the hottest instructions,
  and the interrupt time per frame (`irq_lines_avg`, `irq_lines_max`).
* **The frame map** is the last whole frame as a picture: 312 rows, one per
  raster line, 63 cells across, one per cycle, each coloured by the routine
  running then; interrupt handlers come first in the legend, written in the
  C64's own font, with the lines each took. Raster splits, a music player
  under the beam and a main loop that waits for line 250 show up at a glance.
* **Folded stacks** (`a;b;c cycles`, interrupts as their own roots) go
  straight into `flamegraph.pl` or speedscope.

On a commercial game's title screen it shows 92 % of the time in the keyboard scan
(`raw_scan`), and 40 % in cc65's 16-bit shift routine `shlaxy` called from
`1u << c` in that loop — a 256-byte table would remove it.

In tests: `profile on`, `profile off`, `profile report FILE.json`,
`profile map FILE.png`, `profile folded FILE`, and checks like
`expect time irq max < 10 lines`, `expect time music_play < 20 lines`,
`expect time count > 50%` — raster-time budgets that fail the build when a
change breaks them (`tests/scripts/profile.v64t`). Over MCP: `profile`,
`profile_report`, `profile_map` (the picture comes back as an image). In the
GUI: the debugger panel's Profiler section (start/stop, the top routines live,
save the frame map or the report).

## Source-level debugging

Load the debug info your assembler or compiler wrote, and the debugger works
in source lines as well as addresses:

```
cl65 -t c64 -g -Wl --dbgfile,game.dbg -o game.prg game.c border.s   # cc65: -g for C lines
java -jar KickAss.jar -debugdump game.asm                           # KickAssembler: game.dbg
```

```
{"cmd":"debuginfo","path":"game.dbg"}
{"cmd":"break_add","pc":"game.c:120"}          # any address argument takes file:line
{"cmd":"run","frames":500}                     # … stops at the breakpoint
{"cmd":"where"}                                # → game.c:120 "intro_screen();", function main, segment CODE
{"cmd":"step_line"}                            # into the call
{"cmd":"step_line","over":true}                # the next line, calls run to their end
{"cmd":"finish"}                               # run until this function returns
{"cmd":"source","n":20}                        # the lines around the PC, with addresses and marks
{"cmd":"locals"}                               # the C function's parameters and locals, typed, with values
{"cmd":"locals","frame":1}                     # … its caller's
{"cmd":"var","name":"score"}                   # one variable: this call, then the callers, then globals
{"cmd":"var","name":"party[1].st.hp"}          # a C path: . -> [i] * and (*p).x, bit-fields included
{"cmd":"backtrace"}                            # the C call stack with each call's source line
```

* **Formats.** cc65's `ld65 --dbgfile` file (C lines when compiled with `-g`,
  assembler lines always; segments, functions from the C scopes, labels) and
  KickAssembler's `-debugdump` `.dbg` (assembler lines, labels, and `.break`
  lines, which become breakpoints). The format is told from the content.
  Labels join the symbol table, so they work as addresses too.
* **file:line** works wherever an address is taken (`break_add`, `run until`,
  `disasm`, `mem`, `watch_add`, test scripts): the file is matched by its name
  or the end of its path (`game.c`, `src/game.c`); a line with no code moves
  to the next line that has some, as debuggers do. A line that compiled to
  several pieces (a `for` header) breaks at its first.
* **Overlays.** When several segments share an address (cc65 overlays at
  $8000, say), the one whose bytes from the linker output are in memory now
  is the one reported — `where`, `step_line` and `file:line` follow whichever
  overlay is loaded. The output files are found next to the debug file (or
  where the debug file says).
* **Stepping.** `step_line` runs to the first instruction of the next source
  line: C lines when the PC is in C code, assembler lines otherwise (`level`
  forces one). `over:true` lets calls (and interrupts) run to their end;
  `finish` runs until the current function's RTS/RTI. A breakpoint ends a
  step early; `max` caps the instructions (default 5,000,000). cc65 gives a
  function's `{` its entry code, so stepping into a function stops there
  first; returning stops just after the call, in the middle of the caller's
  line, as in other debuggers.
* **Where it shows.** `regs` (and so `frame` and every `run`/`step` reply)
  carries `"src":"game.c:120 (main)"`; `disasm` marks the first instruction of
  each source line; `break_list` names each breakpoint's line; the GUI has
  File → Load debug info (or `--dbg game.dbg`), a Source view in the debugger
  panel (click a line to set or clear a breakpoint), and Step line / Next
  line / Finish buttons.
* **C variables.** `locals`, `var` and `backtrace` (also in `where`, the MCP
  tools, test scripts and the GUI's "C variables" view, where clicking a call
  shows its variables). cc65's debug info names each parameter and local with
  its offset on the C stack, but has no types (cc65 2.19 writes `type=0`), so
  the types are read from the C source: the parameter list and the
  declarations in the function body (and file-scope declarations for
  globals), with the typedefs, `struct`/`union`/`enum` definitions and
  `#define NAME expr` constants of every header and C file the debug info
  lists (headers first), and the usual `uint8_t`-style names. Values are shown by type: `char` (unsigned in cc65) with its letter,
  `signed char`, `int`, `unsigned`, `long`, pointers (a `char *` with the text
  it points at), arrays (char arrays as strings), PETSCII decoded the way
  cc65's c64 target encodes it. **Structs and unions** show member by member
  (`{str = 11, agi = 21, hp = 225}`), nested ones and arrays of them too, a
  pointer to a struct with what it points at, an `enum` with its constant
  (`SCOUT (3)`), a function pointer as its address. They are laid out as cc65
  does: no padding; a union as wide as its widest member; bit-fields from bit
  0 up in units of their type (16 bits for `unsigned`), a field that doesn't
  fit in what's left of the unit starting at the next free byte, the unit
  taking only the bytes it uses — checked against `sizeof`/`offsetof` from
  cc65 itself. `var` takes a **C path**: `h->st.hp`, `party[2].name`,
  `(*p).st.agi`, `*ptr`, `p->next->f.xp`, with C's precedence (`*p->x` is
  `*(p->x)`); a bit-field's reply has its first bit and width. **Local
  `static`s** aren't in cc65's debug info at all: their storage is a local
  label (`L0032`) in the function's scope outside its code segment, numbered
  in declaration order, so they are matched to the function's `static`
  declarations in order (and said to be unknown when the counts differ). The C stack frames are found by watching the
  calls: each time a C function's first instruction runs, the C stack pointer
  (`sp` at $02, or as the debug info or `"c_sp"` says) is recorded, so every
  active call has its own variables — recursion included. The frame base is
  the stack pointer after the function's prologue pushed its last parameter
  (`__fastcall__`, cc65's default); variadic functions' fixed parameters are
  found above the variable ones from `__argsize__`. A call counts only when
  the program's own code is in memory there (not a loader running where the
  program will be), overlays sharing an address are told apart, and cc65's
  tail calls (`jmp` in place of a last `jsr` + `rts`) replace the caller's
  frame. A function that was already running when the debug info was loaded
  shows its variables as "frame not known" until it is called again.
* **Not yet:** `float` values (cc65 has none to speak of), bit-fields wider
  than their unit, ca65 macro lines, and other compilers' formats (Oscar64,
  llvm-mos/DWARF).

Checked on a large cc65 game (built with `-g`: 21,000 source lines, four
overlays at $8000): a breakpoint in a C source line, step into a function in
an overlay, finish back to `main`, step into another function; and by `tests/scripts/srcdebug.v64t` on a small C +
assembler program (breakpoints on C and assembler lines, step, next, finish,
checking variables as they change). C variables are checked by
`tests/scripts/cvars.v64t` (int, byte-typedef and signed parameters, locals,
a recursive call four deep with each call's own `k`, a variadic function, a
pointer parameter, an array in the caller's frame, typed globals including a
PETSCII string and an `unsigned long`); structs by `tests/scripts/cstructs.v64t`
(a header of typedefs, enums, nested structs, bit-fields, a union, a function
pointer and `#define` sizes; `->` through a pointer parameter and a linked
list, arrays of structs, two local statics, a file-static union, and cc65's
own `sizeof`/`offsetof` results matching the layout); and on the same game:
struct arrays show their fields and nested calls show the caller's frame.

## Tests

`vera64 test` runs C64 test scripts and checks what the machine does — the
way to put a C64 program under CI. Each script is a `.v64t` file; each gets
a fresh machine (PAL, C64C, 1541 on device 8) and runs at full emulator speed.
The machine is deterministic, so a script gives the same frames, pictures and
samples every run.

```
vera64 test tests/scripts                         # every *.v64t under the folder
vera64 test --roms DIR boot.v64t basic.v64t -v    # some scripts, each step printed
vera64 test ... --junit junit.xml --out test-out  # JUnit XML for CI; failure files go to test-out/
vera64 test ... --update                          # rewrite the golden PNGs and WAVs from this run
```

Exit status: 0 when everything passes (skips included), 1 on a failed check,
an error or a missing script, 2 on an unknown option. Scripts run in parallel (`-j N`, default one
per core). `--fail-fast` stops a script at its first failed check. ROMs come
from `--roms`, else `$VERA64_ROMS`, else they are the built-in ones. `roms open` in a script
runs it on those whatever `--roms` says; `require rom commodore` skips it on them,
`require rom commodore-dos` when the 1541 would run the built-in DOS, and `require rom dos1581` where that ROM
is missing.

```
# tests/scripts/basic.v64t
name "BASIC program"
wait "READY."
type "10 FOR I=1 TO 5:PRINT I*I;:NEXT\r"
type "RUN\r"
wait "25" timeout 10s
expect text " 1  4  9  16  25"
expect mem $0801 18 08 0a 00 81
```

```
PASS  boot to READY.  (9 checks, 2.2 s C64 time in 0.3 s, 7×)
PASS  BASIC program  (5 checks, 8.6 s C64 time in 0.8 s, 11×)
PASS  1541 format, save and load  (5 checks, 87.8 s C64 time in 7.5 s, 12×)
PASS  SID note  (4 checks, 3.2 s C64 time in 0.4 s, 7×)
PASS  game: title and new game  (4 checks, 50.7 s C64 time in 8.6 s, 6×)

5 passed, 0 failed, 0 errors, 0 skipped — 27 checks in 9.3 s
```

A failed check is reported with its line, and the script goes on; a step
that can't continue (text that never appears, a disk that doesn't load, a
CPU jam, PC never reaching `run until`) stops the script. Either way the
report shows why — the screen as text for text checks, a count of differing
pixels with `NAME-lineN-actual.png` and `NAME-lineN-diff.png` (differences in
red) for screen checks, the first differing sample with `NAME-lineN-actual.wav`
for sound checks.

### Script reference

One step per line; `#` starts a comment; strings are in double quotes with
`\r` (RETURN), `\n`, `\"`, `\\` and `\xNN` (a PETSCII byte, e.g. `\x93`
CLR/HOME). Durations are frames (`150`), seconds (`3s`) or cycles
(`20000c`, `run` only). Numbers: `42`, `$2a`, `0x2a`, `%101010`. Input paths
are relative to the script, output paths (`shot`, `save`) to `--out`;
`${VAR}` takes an environment variable.

| Step | What it does |
|---|---|
| `name "TEXT"` | the test's name in the report (default: the file name) |
| `require VAR …` | skip the script unless these environment variables are set |
| `roms open` | run on the built-in ROMs whatever `--roms` says |
| `require rom NAME …` | skip without that ROM: `commodore` (the C64's), `commodore-dos` (the 1541's), `dos1581` |
| `model c64c` / `c64` / `ntsc` / `newntsc` / `oldntsc` / `drean` | switch model (and power cycle); goldens are 384×272 on PAL, 384×247 on NTSC |
| `reset` / `reset soft` | power cycle / reset |
| `symbols FILE` | load cc65 or VICE labels; addresses can then be names |
| `textmap ascii` / `textmap offset N` / `textmap petscii` | how to read the text screen of a game with its own font (`ascii`: screen code = ASCII − 32) |
| `disk FILE` | insert a .d64 / .g64 / .d81 |
| `drive 1541` / `drive 1581` | make device 8 that drive, switched on without a disk |
| `disk FILE autostart ["NAME"] [timeout T]` | reset, insert, `LOAD"*",8,1` (or NAME), wait, `RUN` |
| `eject` | remove the disk |
| `prg FILE [run]` | wait for READY., load a PRG into RAM, optionally RUN |
| `run T` / `run until ADDR [timeout T]` | run for a time / until PC reaches ADDR |
| `wait "TEXT" [timeout T]` | run until the text is on the screen (case-insensitive; default 60 s) |
| `wait drive idle [timeout T]` | run until the drive's motor and LED are off (a 1581 keeps a track in RAM: do this before `save disk`) |
| `type "TEXT" [hold N] [gap N]` | real key presses, frame-timed |
| `paste "TEXT"` | through the KERNAL keyboard buffer (fast; only while the KERNAL reads keys) |
| `key NAME … [frames N]` | hold keys together (`RETURN`, `SPACE`, `F1`, `LSHIFT`, `RUN/STOP`, `RESTORE`, …), then release |
| `press KEY until "TEXT" [timeout T]` | tap a key every second until the text appears (intros, "press any key") |
| `joy PORT DIRS [T]` | the joystick: `joy 2 up+fire 10` (`up down left right fire`) |
| `poke ADDR BYTES…` | write through the memory map (`poke $d020 0` sets the border) |
| `snapshot [NAME]` / `restore [NAME]` | save / go back to the whole machine state |
| `record` | start collecting the SID output (48 kHz) for `expect audio` / `save audio` |
| `audioin FILE` | feed a WAV into the SID's EXT IN pin (`$D417` bit 3 for the filter, the `$D418` mix bit straight out) |
| `shot FILE` | save a screenshot |
| `save disk FILE` / `save audio FILE` | write the disk image (with what the 1541 wrote) / the recorded sound |
| `debuginfo FILE.dbg` | load cc65 / KickAssembler debug info; `file.c:LINE` then works as an address |
| `break ADDR [if COND]` | a breakpoint (`break game.c:120`, `break $c000`, `break _main if a==0`); a running step that hits one stops there and the script goes on |
| `continue [timeout T]` | run to the next breakpoint (fails if none is hit) |
| `step` / `next` / `finish` `[timeout T] [level c\|asm]` | one source line into calls / over calls / out of the function |
| `profile on` / `off` / `report FILE` / `map FILE.png` / `folded FILE` | the cycle profiler (outputs go to `--out`) |
| `cart FILE.crt` / `cart off` | power cycle with the cartridge in / out |
| `freeze [delay N]` | press the freezer cartridge's button (it pulls NMI after N cycles, default 1) |
| `georam KB` / `georam off` | plug in a GeoRAM (64 ... 4096) / remove it, and power cycle |
| `sid2 ADDR [6581\|8580]` / `sid2 off` | a second SID (stereo) / remove it |
| `mouse PORT` / `mouse PORT move DX DY` / `mouse PORT left\|right [up]` / `mouse PORT off` | a 1351 in control port 1 or 2 |
| `paddles PORT [X Y]` / `paddles PORT left\|right [up]` | a pair of paddles and what they read |
| `expect audio left\|right silent\|nonsilent` | one channel of a stereo recording |
| `reu KB` / `reu off` | plug in a REU of that size (128 ... 16384) / remove it, and power cycle |
| `pack audio IN OUT [rate N] [load]` / `pack video RAW OUT [fps N] [audio WAV] [cap N] [hyst N] [size N] [noverify] [load]` | convert into an REU image (OUT in the output dir), and with `load` into the REU |
| `pack art DIR IMG …` / `pack plate IMG OUT [preview P] [bg N]` / `pack screen IMG OUT [load]` | convert pictures (see `pack`) |
| `userport sampler8` / `sampler4` / `none` | plug a sampler into the user port (it hears `audioin`'s feed) |
| `tape FILE [autostart]` | put a `.tap` in the datasette (or a `.t64`, whose first file goes into memory); `autostart` also presses PLAY and types `LOAD` and `RUN` |
| `tape play` / `stop` / `rewind` / `forward` / `record` | press a datasette key |
| `tape new [NAME]` / `tape save FILE` / `tape eject` / `tape seek N` | a blank tape to record onto / write the tape out as a `.tap` (into the output dir) / take it out / move to byte N of the pulse data at once |
| `expect cart flash erasing` / `idle`, `expect cart mode 16K`, `expect cart bank N` | the cartridge's flash chips, mode, ROML bank |
| `save snapshot FILE` / `load snapshot FILE` / `save prg FILE` / `save cart FILE` | snapshot files, a runnable PRG, the cartridge image with its flash (`${OUT}/name` reads back what the script saved) |
| `show locals [N]` / `show var NAME` / `show backtrace` / `show {JSON}` | print a result (C variables, the call stack, any command) into the output |
| `expect var PATH size N` | a C variable's (or path's) size in bytes |
| `expect file OUT same REF` / `expect file OUT size N` | a file the script wrote (in the output dir) is byte-identical to REF (beside the script) / is N bytes |
| `cmd {JSON}` | any debug-server command, e.g. `cmd {"cmd":"break_add","pc":"$c000"}` |

| Check | Passes when |
|---|---|
| `expect text "TEXT"` / `expect no-text "TEXT"` | the text is / isn't on the screen |
| `expect line N "TEXT"` | screen row N (0–24) is exactly TEXT (trailing spaces ignored) |
| `expect mem ADDR B B B …` | memory from ADDR holds these hex bytes |
| `expect mem ADDR [& MASK] == V` (or `!=`) | one byte, optionally masked |
| `expect reg R V` / `expect reg R in LO HI` | a register (`pc a x y sp p`) is V / in a range |
| `expect border C` / `expect background C` | the VIC colour ($D020 / $D021) |
| `expect screen FILE.png [tolerance N] [region X Y W H]` | the frame (384×272, borders included) matches the golden PNG, with at most N differing pixels, optionally only inside a region |
| `expect audio silent` / `nonsilent` | the sound since `record` is silent / isn't |
| `expect audio FILE.wav [tolerance N]` | the sound since `record` matches the golden WAV sample for sample (within N) |
| `expect time NAME [max] < N lines` / `expect time NAME < N%` / `expect time irq [max] < N lines` | a routine's raster time per frame (average, or the worst frame) or share of all cycles, while profiling; `irq` is all interrupt handlers (`<`, `<=`, `>`, `>=`) |
| `expect src "FILE:LINE"` / `expect function NAME` | the PC is on that source line / in that function (needs `debuginfo`) |
| `expect var NAME == N` (`!=` `<` `>` `<=` `>=`, N may be negative) / `expect var NAME "TEXT"` / `expect var NAME type T` | a C variable's value, its text as shown (`"VERA"`, `{0, 3, 6}`) or its type; `NAME@1` looks in the caller's call |
| `expect backtrace F1 F2 …` | the C call stack starts with these functions, innermost first |
| `expect drive led on/off`, `motor on/off`, `track N`, `written yes/no`, `type 1541/1581` | the drive's state |

A golden file that doesn't exist yet is written by the first run (and noted);
`--update` rewrites all of them. Keep goldens in the repository: they are the
test's expected output.

The examples in `tests/scripts/`: `boot.v64t` (READY. screen, colours, KERNAL
state, golden picture), `basic.v64t` (a typed program and its output),
`sound.v64t` (a SID note against a golden WAV), `disk-write.v64t` (format a
blank disk on the true 1541, SAVE, directory, LOAD, RUN, save the image),
`extin.v64t` (EXTIN.PRG's filter keys and registers),
`openroms-loader.v64t` (what a loader's KERNAL fallback needs from the built-in ROMs) and
a fast-loader game script (boot a game, check the title menu and a golden
picture of it, go into a new game through the intro, snapshot back). `tools/check.sh` runs them; `tools/ci/github-actions.yml` is a CI job
for a game repository.

## Web

The web page is the emulator only: it has no debug server, MCP, debugger, profiler or test runner,
and no controls for GeoRAM, mouse, paddles or a second SID.

`web/` builds the core to WebAssembly and runs it in a browser page
(`web/www/index.html` + `web/www/vera64.wasm`). There is no wasm-bindgen and
no JavaScript build step: the crate exports a small C ABI (`v64_init`,
`v64_frame`, `v64_frame_ptr`, `v64_audio_ptr`/`len`, `v64_key`, `v64_tap`,
`v64_joy`, `v64_paste`, `v64_attach`, `v64_disk_save`, `v64_load_prg`,
`v64_snapshot_*`, `v64_screen_text`, `v64_drive_status`, …) and the page calls
it directly.

```
rustup target add wasm32-unknown-unknown
web/build.sh                 # -> web/www/vera64.wasm
cd web/www && python3 -m http.server 8000   # then open http://localhost:8000
```

If the wasm32 standard library can't be downloaded, put the Rust library
source in place as `rust-src` and run `VERA64_BUILD_STD=1 web/build.sh`, which
builds std itself (`RUSTC_BOOTSTRAP=1 … -Zbuild-std=std,panic_abort`).

The page boots on the built-in ROMs (they are in the .wasm). Its ROMs… button takes the
drive ROMs (Commodore's 1541 DOS for fast loaders, the 1581's for `.d81` disks), and Commodore's BASIC, KERNAL and CHARGEN for
those who want them (told apart by size and contents); they are kept in the browser's localStorage. Drop a `.d64`, `.g64`, `.d81`, `.prg`, `.tap` or `.t64` on the screen: disks
autostart with `LOAD"*",8,1` and `RUN`, PRGs (and a `.t64`'s first file) are loaded into RAM and RUN,
tapes go into the datasette with PLAY pressed and `LOAD` and `RUN` typed. The tape bar has the
datasette's keys (▶ ■ ◀◀ ▶▶ ●), the counter, a blank tape to SAVE onto and Save tape (a `.tap` download).
Sound goes through an AudioWorklet at 48 kHz (resampled if the browser picks
another rate), and the frame rate follows the clock with the same small
audio-queue nudge as the GUI. Keys are the GUI's (Esc = RUN/STOP, PgUp =
RESTORE, Alt = C=, F9 pause, F10 warp, F12 reset); the Joystick button turns the
cursor keys and Space into a joystick on port 2 (or 1). Snapshots are in
memory; Save disk downloads the image with anything the C64 wrote to it.

Checked: the .wasm build is bit-identical to the same code built natively —
SID output for `tests/sidtest` (383,046 samples) and a full game disk boot
hashed frame by frame for 3,000 frames (`cargo run --release -p vera64-web
--example diskboot -- game.d64` against `node tools/web_node_boot.mjs
game.d64`), drive wobble included (Rust's `f32::sin` on wasm gives the same
results as glibc's `sinf` there). In headless Chrome it boots a game at 100 %
speed and takes keys. The .wasm build runs about 5× real time under Node.
`node tools/web_node_tape.mjs file.tap` loads a tape in the .wasm build and prints the screen.

## Layout

```
core/src/cpu.rs   6510 core + disassembler
core/src/cia.rs   6526/6526A
core/src/vic.rs   VIC-II (6569/8565 PAL, 6567R8/8562/6567R56A NTSC);  vic_tables.rs: VICE's cycle tables (generated)
core/src/c64.rs   memory map, PLA, port, per-cycle glue, interrupt bookkeeping
core/src/openroms.rs the built-in ROMs (images in core/roms/) and what `--roms` means
core/src/drive.rs 1541: VIAs, GCR conversion, rotation, IEC, drive scheduling
core/src/drive1581.rs 1581: WD1772, MFM tracks, .d81 images, CIA wiring
core/src/sid/     reSID port (mod.rs: waveforms, envelopes, voices, external filter,
                  sampling; filter.rs: 6581/8580 filter model; wave*.dat: reSID's tables)
core/src/feed.rs  the SID EXT IN feed: WAV parsing, streaming decode, mono mix and resampler, playlist / queue / loop / level
core/src/mailbox.rs the SID EXT IN track-info mailbox at $C900: signature, sequence, fields, screen-code text
core/src/audio.rs the SID as VICE's sound system drives it, WAV writer and the SID's input sample
core/src/reu.rs   the REU's REC (the transfer itself runs in c64.rs)
core/src/tape.rs  the datasette and .tap/.t64 images
pack/src/lib.rs   vera64-pack: the REU audio and BDV2 video packers;  img.rs: the image/plate/screen converters (its own crate; std + png)
core/src/cart.rs  cartridges (.crt, banking types, freezers, 29F040/29F010 flash);  eapi.rs: VICE's EAPI driver for the 29F040
core/src/snap.rs  snapshot files;  core/src/snapprg.rs  runnable PRGs from a snapshot (with a small 6502 assembler)
dbg/src/          vera64 CLI, debug server (server.rs), MCP server (mcp.rs), test runner (test.rs), source maps (srcmap.rs), profiler (profile.rs), screenshots
gui/src/          vera64-gui (main.rs: window, menus, debugger; keys.rs: keyboard map; audio.rs: cpal output)
web/              vera64-web (src/lib.rs: C ABI for the page; www/index.html: the page; build.sh; examples/: native runs for comparison)
tests/            vicstress.s, gfxtest.s; core/tests/klaus.rs; scripts/ (vera64 test examples, golden/, data/)
docs/             vera64-guide.html: the guide to driving VERA64 (print to PDF from a browser)
open-roms/        source of the built-in C64 ROMs: the Open ROMs tree, with the new BASIC in src/basic_v2
dos1541/          source of the built-in 1541 DOS (src/dos.s, MIT); VERA64.md: what was changed
scripts/          gen_cycletab.py (VICE's VIC-II cycle tables → core/src/vic_tables.rs)
tools/            build_roms.sh (the built-in ROMs from open-roms/), prg2tap.py (a PRG as a .tap in the KERNAL's format), testbench.py (VICE's test programs in VERA64 and x64sc), VICE reference recorders (vice_ref.sh, vice_shot.sh, vice_drive_ref.sh,
                  vice_cp.py for checkpoint runs), trace/screenshot comparers, client
```

## VICE's test programs

`tools/testbench.py` runs the C64 part of VICE's own test list
(`testbench/x64sc-testlist.txt` in VICE's testprogs; the GitHub mirror
libsidplayfp/VICE-testprogs works) in VERA64 and, with `--vice x64sc`, in
x64sc too, and compares the two test by test:

```
git clone --depth 1 --filter=blob:none --sparse https://github.com/libsidplayfp/VICE-testprogs tp
(cd tp && git sparse-checkout set testbench general CIA VICII CPU interrupts SID drive C64 REU memory-expansions)
Xvfb :77 & DISPLAY=:77 tools/testbench.py --testprogs tp --roms ROMDIR --vice x64sc -j 2 --out /tmp/tb
```

Each test runs the way x64sc's testbench runs it (`vera64 testprog`: a 1541
on device 8, VICE's debug cartridge at $D7FF in I/O space — $00 pass, $FF fail; a write to the RAM under it doesn't count — the
cycle limit from power-on, the PRG put in memory at READY and RUN, the C64C
defaults 8565 / 6526A / 8580, the list's `vicii-*`, `cia-*`, `sid-*` and
`mount*` and `reu*` options). Screenshot tests are judged by the testbench's own
`cmpscreens` against the test's reference picture. Interactive and analyzer
tests (137), and those needing hardware or image types VERA64
doesn't have (9), are skipped.

Results (December 2026, stage 30; against stage 21, only the 21 VIC-II, 24 CPU, 6 SID and 5 C64 tests below changed to pass, and one SID test the reference fails too, `noise_writeback_check_F_to_8_old`, to fail), against x64sc 3.7.1 run on the same
tests — and for the SID tests, the REU tests, and the few that x64sc
couldn't start here, against x64sc trunk's results file, because 3.7.1's
SID results in warp mode aren't reliable — of the 1,125 tests the reference
passes among the 1,398 run, VERA64 passes all 1,125:

| Area | VERA64 / reference |
|---|---|
| general (Lorenz 2.15 CPU suite, banking, ...) | 321 / 321 |
| CIA (timers, TOD, shift register, ICR, ports) | 125 / 125 |
| REU (transfers, timing against VIC-II DMA, mirrors, sizes, floating bus, ...) | 81 / 81 |
| VIC-II (borders, DMA delay, sprites, video modes, splits, light pen, ...) | 240 / 240 |
| SID (wb_testsuite, waveforms, envelopes, ...) | 147 / 147 |
| CPU (decimal mode, Acid800, 64doc, illegal opcodes) | 98 / 98 |
| interrupts (IRQ/NMI under DMA, CIA and VIC-II acknowledge races, ...) | 35 / 35 |
| C64 (cartridges, freezers, RAM init pattern, ...) | 69 / 69 |
| memory expansions (REU and GeoRAM through CC65 drivers) | 2 / 2 |
| GeoRAM | 3 / 3 |
| selftest | 4 / 4 |

Stage 25 closed the VIC-II gap (21 tests): sprite crunching, FLD
scrolling at 60 Hz, the FLI bug, a $D017 sprite-DMA case, the colour-fetch
bug and the sequencer bug. Two things were missing. x64sc's `d017_store`:
clearing a Y-expand bit while the sprite's expand flip-flop is clear sets
the flip-flop again, and in cycle 15 it also crunches the sprite's MC
counter, `mc = (0x2a & (mcbase & mc)) | (0x15 & (mcbase | mc))`. And the
colour the FLI bug shows: in the cycles after a badline starts, the VIC-II
reads the colour nibble from the byte at the CPU's `reg_pc`, which x64sc
moves on before a store's or RMW's write cycles and JSR's pushes, and
before the next opcode fetch waits on BA. VERA64 keeps that copy of the PC
for the VIC-II only, so watchpoint hits still name the instruction.

Stage 26 closed the CPU gap (24 tests): the "unstable" illegal opcodes
SHA / SHX / SHY / SHS / ANE, as x64sc does them. If the VIC-II or the REU
holds the CPU during the dummy read just before the SH* write, the stored
value is the register alone, without the `& (H+1)`; on a page cross the
high byte of the address is still `reg & (H+1)`. ANE uses the magic
constant $EF, or $EE when its operand fetch waited for DMA.

Stage 27 closed the rest (11 tests). The SID: these tests are judged
against VICE trunk, and trunk's reSID changed after 3.7.1 in what the
oscillators read back. VERA64 takes those changes — the 6581 noise
register's fade time (35,000 cycles, was 9,768) and trunk's sampled 6581
pulse+saw table — and leaves trunk's audio-only changes (output gain, DAC
leakage) out, so VERA64 still sounds like 3.7.1. For the noise write-back
when the test bit drops onto plain noise, 3.7.1 never writes back and
fails `noiselfsrinit`; trunk always does and fails 12 `noise_writeback`
tests. VERA64 uses libresidfp's rule (write back only when coming from all
four waveforms, $F), which passes both sets except
`noise_writeback_check_F_to_8_old`, which trunk fails too. These three
read-back fixes are the only place VERA64 departs from x64sc 3.7.1 on
purpose. Set `VERA64_SID_VICE371=1` to get 3.7.1's exact reSID back (a
6581 reading OSC3 with pulse+saw, or noise after the test bit, returns
what 3.7.1 returns); `tools/check.sh` sets it for its lockstep checks
against 3.7.1 and leaves it off for VERA64's own tests. The
power-on RAM: VERA64 had VICE 2.4's pattern ($00 ×64, $FF ×64); it now
uses 3.7.1's (`ram_init_with_pattern` with the C64 defaults: $00 $00 $FF
$FF repeating from offset 2, inverted in the second and fourth 16 KB),
without the 1-in-4096 random bit flips so runs repeat. And the Pagefox
cartridge (type 53).

Stage 29 added the four GeoRAM tests, and stage 30 VICE's 1581 test
(`CIA/1581/ciaflag.prg`: ATN edges counted by the drive's CIA for minutes).
It passes; the reference has no result for it, so it isn't in the table.

Nothing the reference passes is left. That reference is 3.7.1, the version
VERA64 follows. x64sc trunk's own results file (r45942) has 24 more passes
that 3.7.1 doesn't reach here and VERA64 doesn't either: 14 CIA shift
register tests (`cia-sdr-icr` for the 4485 chip), 2 `defaults/test.prg`
autostarts, `fuxxortest`, `hzsync6`, 2 VIA tests, and 4 with disk images
VERA64 doesn't read. VERA64 also passes 76 tests that the reference fails here
(mostly 1541 VIA and RPM tests, whose x64sc results here may come from how
it was started).

## How timing matches x64sc

Each CPU bus access is one cycle. After it the clock advances and the VIC-II,
CIA1 and CIA2 each run one cycle (VICE's `CLK_INC`). A read first waits while
the VIC-II holds BA low (`check_ba`); writes never wait. IRQ delay counts one
per normal cycle and at most one per run of stolen cycles, and an interrupt is
taken when the count reaches 2 (3 after a taken branch without page cross),
as in VICE's `interrupt_delay`/`maincpu_steal_cycles`. The 6502's IRQ latch
follows VICE too: once the CPU has sampled an IRQ, a line acknowledged less
than 3 cycles before the next instruction boundary is still taken (the count
goes on through those 3 cycles); reading a CIA's ICR drops its line at the
read's own clock; cycles stolen during SEI don't count; and cycles stolen
during a CLI's second cycle cancel the CLI's one-instruction delay, so a
pending IRQ is taken straight after it (x64sc's 6510dtvcore). VICE's lazily
evaluated CIA alarms are replaced by stepping the same state machine every
cycle.

The 1541 runs on its own clock (drive cycles per C64 cycle = 1,000,000 /
985,248, in VICE's 16.16 fixed point) and is caught up in whole instructions:
on every C64 access to CIA2 port A, and at the end of each frame, where the
disk is also rotated. The disk position is worked out only when the drive
looks at it (VIA2 port reads and writes, the SO checks), and the speed wobble
is integrated in `float` at those moments, so the drive has to be caught up at
exactly the moments x64sc 3.7.1 catches it up — that is what makes a sync mark
arrive on the same cycle in both.
