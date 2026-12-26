; 8K cartridge (EXROM low): CBM80 start, then check BASIC is still at $A000.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
        .include "common.inc"
        .org $8000
        cbm80 cold
cold:   kinit
        print {$93, "8K CART OK", 13, "ROML ", 0}
        lda $8009
        hexa
        print {13, "BASIC $A000=", 0}
        lda $a000           ; BASIC ROM is still mapped in 8K mode
        hexa
        print {13, "DONE", 13, 0}
loop:   jmp loop
hexdig: cmp #10
        bcc :+
        adc #6
:       adc #'0'
        jmp CHROUT
        .res $a000-*, $ff
