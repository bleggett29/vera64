# BASIC V2 for the C64 target

Complete Commodore BASIC V2 for the plain C64 build (`,,config_c64.s`, 38K memory model). The other targets
still use the interpreter from `src/basic`; the list of sources is in the `Makefile`, `SRCDIR_BASIC_c64`.

## Where the code comes from

* **Interpreter** - converted from the 6502 BASIC source released by Microsoft under the MIT license
  (<https://github.com/microsoft/BASIC-M6502>, `m6502.asm`, assembled for `REALIO=3`). The original comments are
  kept. These files have the MIT notice at the top.
* **Math package** - `src/basic/math*`, unchanged except for the label `ST2TXT` and .Y = 0 on return
  from `set_FAC1_mantissa`. `RND` is the Microsoft one here.
* **C64 parts** - vectors, long error messages, OPEN, CLOSE, LOAD, SAVE, VERIFY, SYS, line input, startup. Written for
  this project by VERA Labs (Brian Scott), (C) 2026, LGPL-3.0-or-later, from public documentation (C64 Programmer's
  Reference Guide, Computes Mapping the Commodore 64). Tested by comparing the behaviour with the original ROM as
  a black box. Files which mix both sources say so at the top.

## Addresses

The routines are at the addresses described in Mapping the Commodore 64, because machine code programs and
BASIC extensions call them there (`FRMNUM` $AD8A, `CHKCOM` $AEFD, `GETADR` $B7F7, `SYS 57812` = $E1D4, ...). As the
code is the same Microsoft interpreter, most of them get there by themselves. This note serves as the `*.interop`
file for the whole directory.

## Similarity tool

`tools/similarity` was used on the finished ROM. A first version of several C64 parts matched the original over long
runs; those were rewritten. What still matches:

* files with the MIT notice - both ROMs come from the same, now MIT licensed, Microsoft source;
* interface data and stubs - keywords in token order, the documented error texts with their address table, the
  KERNAL call stubs at $E10C-$E129 (call, check carry, return - six bytes apart), KERNAL calls with
  parameters in the documented registers, the vector table for $0300.

## Differences from the original ROM

* startup screen: `VERA LABS SYSTEM 64`, without the number of free bytes
* BASIC checks at startup that the KERNAL comes from the same build - part of BASIC is in the KERNAL chip
* the Open ROMs KERNAL has its own messages (`LOADING FROM $0801 TO $0857`) and does not SAVE to tape
