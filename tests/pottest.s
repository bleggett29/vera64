; pottest.s - POT X/Y and the joystick lines read under each setting of the
; port multiplexer (CIA 1 PA6/7), for lockstep checks of mice and paddles.
; (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
        .org $0801
        .byte $0b,$08,$0a,$00,$9e,$32,$30,$36,$34,$00,$00,$00   ; 10 SYS2064
        .res $0810-*, 0
start:  sei
        lda #$7f
        sta $dc0d
        lda #$ff
        sta $dc02
loop:   ldy #3
port:   lda sel,y
        sta $dc00
        ldx #140                ; longer than the SID's 512-cycle sampling
w:      dex
        bne w
        lda $d419
        ldx $d41a
        sta $0400,y
        txa
        sta $0428,y
        lda $dc01
        sta $0450,y
        dey
        bpl port
        inc $d020
        jmp loop
sel:    .byte $3f,$7f,$bf,$ff
