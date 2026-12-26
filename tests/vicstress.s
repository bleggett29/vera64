; vicstress: exercises VIC-II bad lines, sprite DMA/BA, raster IRQs,
; CIA timer IRQs and CIA2 NMIs so that a cycle trace can be compared
; with VICE. Loaded at $0810, entered at $0810.
;
; (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.

        .setcpu "6502X"
        .org $0810

start:  sei
        lda #$7f
        sta $dc0d
        sta $dd0d
        lda $dc0d
        lda $dd0d
        lda #$35                ; KERNAL and BASIC out, I/O in
        sta $01
        lda #<irq
        sta $fffe
        lda #>irq
        sta $ffff
        lda #<nmi
        sta $fffa
        lda #>nmi
        sta $fffb

        ldx #15
:       lda sprpos,x
        sta $d000,x
        dex
        bpl :-
        lda #$a0
        sta $d010
        lda #$f0
        sta $d017               ; y-expand sprites 4-7
        lda #$33
        sta $d01d               ; x-expand some
        ldx #7
:       lda #$c0                ; sprite data at $3000
        sta $07f8,x
        dex
        bpl :-
        ldx #63
:       txa
        sta $3000,x
        dex
        bpl :-
        lda #$ff
        sta $d015

        lda #$1b
        sta $d011
        lda #$40
        sta $d012
        lda #$01
        sta $d01a
        sta $d019

        ; CIA1 timer A: IRQ every 20000 cycles
        lda #<20000
        sta $dc04
        lda #>20000
        sta $dc05
        lda #$81
        sta $dc0d
        lda #$11
        sta $dc0e
        ; CIA2 timer A: NMI every 9871 cycles
        lda #<9871
        sta $dd04
        lda #>9871
        sta $dd05
        lda #$81
        sta $dd0d
        lda #$11
        sta $dd0e
        ; CIA1 timer B one-shot, restarted from the main loop
        lda #$37
        sta $dc06
        lda #$01
        sta $dc07
        lda #$19
        sta $dc0f

        lda #$00
        sta $fb
        lda #$04
        sta $fc
        ldy #0
        cli

main:   inc $0400,x
        lda $d012
        sta $0428,y
        ldx $dc04
        txa
        sta $0450,y
        lda $dc06
        sta $0478,y
        lda ($fb),y
        adc $d011
        sta $04a0,y
        iny
        lda $0500,y             ; page-cross reads
        lda $04ff,x
        sbc $d012
        rol $0600,x
        lda $dc0f
        and #$01
        bne :+
        lda #$19                ; restart one-shot B
        sta $dc0f
:       dec count
        bne main
        inc count+1
        lda count+1
        and #$07
        tax
        jmp main

irq:    pha
        txa
        pha
        tya
        pha
        lda $dc0d               ; ack CIA1 (may be 0)
        sta $0700
        bmi cia1
        inc $d019               ; RMW ack of the raster IRQ
        ldx irqn
        lda d011tab,x
        sta $d011
        lda rastab,x
        sta $d012
        lda d015tab,x
        sta $d015
        lda d016tab,x
        sta $d016
        inx
        txa
        and #$07
        sta irqn
        jmp done
cia1:   lda $d012
        sta $0701
done:   pla
        tay
        pla
        tax
        pla
        rti

nmi:    pha
        lda $dd0d
        inc $d020
        lda $dd04
        sta $0702
        pla
        rti

count:  .byte 0, 0
irqn:   .byte 0
sprpos: .byte 24,50, 70,52, 110,58, 150,100, 190,140, 230,146, 14,200, 60,240
; d011 bit 7 is raster bit 8 of the *next* line
d011tab: .byte $1b, $1c, $1f, $18, $5b, $0b, $9b, $1b
rastab:  .byte $62, $8a, $a3, $c7, $f0, $05, $20, $40
d015tab: .byte $ff, $0f, $f0, $aa, $55, $00, $ff, $81
d016tab: .byte $c8, $c9, $cc, $c7, $d8, $c8, $c0, $c8
