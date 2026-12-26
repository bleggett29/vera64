; gfxtest: graphics modes, sprites, priorities, collisions and border
; opening, for pixel comparison with VICE. Load at $0810, enter at $0810.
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
        lda #$35
        sta $01
        lda #<irq
        sta $fffe
        lda #>irq
        sta $ffff
        lda #<nmi
        sta $fffa
        lda #>nmi
        sta $fffb

        ; screen: char = index, colour = index / 8 (mod 16)
        ldx #0
:       txa
        sta $0400,x
        sta $0500,x
        sta $0600,x
        sta $06e8,x
        lsr
        lsr
        lsr
        sta $d800,x
        eor #$05
        sta $d900,x
        eor #$0a
        sta $da00,x
        eor #$03
        sta $dae8,x
        inx
        bne :-
        ; bitmap at $2000: stripes and diagonals
        ldy #$20
        sty $fc
        lda #0
        sta $fb
        ldx #$20                ; 32 pages
bm:     ldy #0
:       tya
        eor $fc
        asl
        eor #$55
        sta ($fb),y
        iny
        bne :-
        inc $fc
        dex
        bne bm
        ; sprite data: four shapes at $3000-$30ff (pointers $c0-$c3)
        ldx #0
:       txa
        and #$03
        tay
        lda shapes,y
        sta $3000,x
        txa
        lsr
        lsr
        eor #$aa
        sta $3040,x
        lda #$ff
        sta $3080,x
        txa
        sta $30c0,x
        inx
        cpx #64
        bne :-
        lda #$00                ; sprite 0 shape has a hole pattern
        sta $303f
        ldx #7
:       txa
        and #3
        ora #$c0
        sta $07f8,x
        lda sprcol,x
        sta $d027,x
        dex
        bpl :-
        ldx #15
:       lda sprpos,x
        sta $d000,x
        dex
        bpl :-
        lda #$c0
        sta $d010
        lda #$5a
        sta $d01c               ; multicolour sprites
        lda #$f0
        sta $d01d               ; x-expand 4-7
        lda #$33
        sta $d017               ; y-expand
        lda #$a5
        sta $d01b               ; priority: behind background
        lda #$0a
        sta $d025
        lda #$0d
        sta $d026
        lda #$ff
        sta $d015
        lda #$06
        sta $d020
        lda #$00
        sta $d021
        lda #$02
        sta $d022
        lda #$07
        sta $d023
        lda #$04
        sta $d024

        lda #$1b
        sta $d011
        lda #band0
        sta $d012
        lda #$01
        sta $d01a
        sta $d019
        lda #0
        sta irqn
        cli

main:   ldx #8
:       dex
        bne :-
        lda #$0b                ; mid-line background colour change
        sta $d021
        nop
        nop
        lda #$00
        sta $d021
        lda $d01e
        sta $07c0
        lda $d01f
        sta $07c1
        inc $07c2
        jmp main

band0 = $30
irq:    pha
        txa
        pha
        lda #$0f
        sta $d019
        ldx irqn
        lda t11,x
        sta $d011
        lda t16,x
        sta $d016
        lda t18,x
        sta $d018
        lda tline,x
        sta $d012
        inx
        cpx #nbands
        bne :+
        ldx #0
:       stx irqn
        pla
        tax
        pla
        rti

nmi:    rti

irqn:   .byte 0
shapes: .byte $ff, $81, $3c, $e7
sprcol: .byte $01, $03, $05, $07, $0e, $0f, $0a, $08
; x lo, y for sprites 0-7 (6,7 have x msb set)
sprpos: .byte 30,60, 60,64, 100,110, 120,118, 160,150, 200,180, 10,252, 40,20

; per band: d011, d016, d018, next raster line
t11:    .byte $1b, $1b, $5b, $3b, $3b, $13, $1b
t16:    .byte $c8, $db, $c8, $c8, $d8, $c8, $c8
t18:    .byte $14, $14, $14, $18, $18, $14, $14
tline:  .byte $60, $80, $98, $b8, $f8, $fc, band0
nbands = 7
