; Ultimax cartridge (GAME low): 8K at $E000 with its own reset vector, no KERNAL.
; The VIC-II reads its characters from ROMH: VIC $3000-$3FFF is ROMH $F000-$FFFF,
; so the font at $F000 below is what shows on screen.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
        .org $e000
start:  sei
        cld
        ldx #$ff
        txs
        lda #$1b
        sta $d011
        lda #$08
        sta $d016
        lda #$1c            ; screen $0400, characters $3000 = ROMH $F000
        sta $d018
        lda #0
        sta $d020
        lda #6
        sta $d021
        ldx #0
:       lda #1
        sta $d800,x
        sta $d900,x
        sta $da00,x
        sta $db00,x
        lda #32
        sta $0400,x
        sta $0500,x
        sta $0600,x
        sta $0700,x
        inx
        bne :-
        ldx #0
:       lda msg,x
        beq :+
        sta $0400+40*2+4,x
        inx
        bne :-
:       lda $0fff           ; RAM at $0000-$0FFF works
        lda #$5a
        sta $0800
        lda $0800
        cmp #$5a
        bne loop
        ldx #0
:       lda msg2,x
        beq loop
        sta $0400+40*4+4,x
        inx
        bne :-
loop:   jmp loop
; screen codes: A=1 … Z=26, space=32
msg:    .byte 21,12,20,9,13,1,24,32,15,11, 0              ; ULTIMAX OK
msg2:   .byte 18,1,13,32,15,11, 0                         ; RAM OK
nmi:    rti
        .res $f000-*, $ff
        .incbin "font.bin"
        .res $fffa-*, $ff
        .word nmi, start, nmi
