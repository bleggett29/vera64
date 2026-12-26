; 16K cartridge (EXROM and GAME low): ROMH replaces BASIC at $A000.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
        .include "common.inc"
        .org $8000
        cbm80 cold
cold:   kinit
        print {$93, "16K CART OK", 13, "ROMH SAYS ", 0}
        ldx #0
:       lda romh_text,x
        beq :+
        jsr CHROUT
        inx
        bne :-
:       print {13, "DONE", 13, 0}
loop:   jmp loop
        .res $a000-*, $ff
romh_text:
        .byte "HELLO FROM $A000", 0
        .res $c000-*, $ff
