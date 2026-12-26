; Magic Desk, 64K (8 banks, 8K mode): bank n holds n at $9FF0; bit 7 of $DE00 turns the cart off.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
        .include "common.inc"
        .org $8000
        cbm80 cold
cold:   kinit
        ldx #0
:       lda ramcode,x
        sta $c000,x
        inx
        bne :-
        jmp $c000
ramcode:
        .org $c000
        lda #$55
        sta $9ff0           ; RAM under the cart
        print {$93, "MAGIC DESK BANKS:", 13, 0}
        ldy #0
bk:     sty $de00
        lda $9ff0
        jsr hex2
        lda #' '
        jsr CHROUT
        iny
        cpy #8
        bne bk
        lda #$80
        sta $de00           ; cart off: RAM shows through
        lda $9ff0
        pha
        print {13, "OFF: $9FF0=", 0}
        pla
        jsr hex2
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
