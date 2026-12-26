; Ocean type A, 128K (16 banks of 8K, 16K mode, ROMH mirrors the ROML bank):
; bank n holds n at $9FF0; bank 0 reads every bank through $DE00 at $8000 and $A000.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
        .include "common.inc"
        .org $8000
        cbm80 cold
cold:   kinit
        ; the test runs from RAM: switching banks swaps out this code
        ldx #0
:       lda ramcode,x
        sta $c000,x
        inx
        bne :-
        jmp $c000
ramcode:
        .org $c000
        print {$93, "OCEAN BANKS:", 13, 0}
        ldy #0
bk:     sty $de00
        lda $9ff0           ; ROML
        jsr hex2
        lda #'/'
        jsr CHROUT
        lda $bff0           ; ROMH: the same bank in type A
        jsr hex2
        lda #' '
        jsr CHROUT
        iny
        cpy #16
        bne bk
        lda #0
        sta $de00
        print {13, "DONE", 13, 0}
loop:   jmp loop
hex2:   pha
        lsr
        lsr
        lsr
        lsr
        jsr hexdig
        pla
        and #$0f
hexdig: cmp #10
        bcc :+
        adc #6
:       adc #'0'
        jmp CHROUT
; (padded to 8K with $00 at $9FF0 by the build: see build.sh)
