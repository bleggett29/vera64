# Changes made for VERA64 (December 2026)

This is the Open ROMs tree at commit ad178dbe4d48cd6a317737a8e0e7e662f7e33d32 (<https://github.com/MEGA65/open-roms>)
with changes by VERA Labs (Brian Scott), under the same licenses (LGPL-3.0-or-later; files with the MIT notice: MIT).

* `src/basic_v2/`: a complete BASIC V2 for the C64 target; see the README there. `Makefile`: `SRCDIR_BASIC_c64`.
* `src/,,config_c64.s`: function keys that work without the wedges; the joystick doesn't move the text cursor.
* `src/basic/math/`: a label in `b7b5.STRVAL.s`; .Y = 0 on return in `af87.set_FAC1_mantissa.s`.
* `src/kernal/iec/`: PRINT# sent zero bytes (`ciout.s`, `iec_tx_flush.s`); the secondary address instead of the
  file number (`chkin_iec.s`, `ckout_iec.s`); CLOSE reaches the drive (`close_iec.s`); a missing device is reported in
  IOSTATUS (`iec_return.s`); UNTALK doesn't wait for a turnaround (`untlk.s`); the
  turnaround after TALK waits as long as the drive needs (`iec_turnaround_to_listen.s`); no interrupts between ATN and CLK
  (`iec_tx_command.s`).
* `src/kernal/iostack/`, `keyboard/`, `screen/`: GETIN without a key and CLOSE of a file that is not open are not errors;
  CLALL leaves IOSTATUS alone (`clall_real.s`);
  input from the screen (`chrin_screen.s`; not for MEGA65 and Ultimate 64); typing is always echoed to the
  screen (`chrout_screen_always.s`); codes for shifted letters, SHIFT+0 and C=+9 (`kb_matrix.s`); pi, CHR$(224)-CHR$(255).
* `src/kernal/tape/`: the pilot length for data blocks (`tape_normal_get_pilot.s`), so that LOAD works; the keyboard
  buffer is kept (`tape_common_screen.s`).

All the targets build; only the C64 one has been tested.
