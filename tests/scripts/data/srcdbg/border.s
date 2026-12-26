; Assembler half of the source-level debugging test.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
        .export _flash_border
        .code
_flash_border:
        sta $d020       ; A = the colour (fastcall)
        tax
        inx
        stx $d021
        rts
