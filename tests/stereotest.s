; stereotest.s - two SIDs for lockstep checks against VICE: notes with filter,
; ring, sync and pulse sweeps on the SID at $D400 and different ones on a second
; SID at SID2, with OSC3, ENV3 and write-only registers of both read back into
; the program's state.
; (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
.ifndef SID2
SID2 = $d420
.endif
        .org $0801
        .byte $0b,$08,$0a,$00,$9e,$32,$30,$36,$34,$00,$00,$00   ; 10 SYS2064
        .res $0810-*, 0
start:  sei
        lda #$7f
        sta $dc0d
        lda #0
        sta $fb
        sta $fc
        sta $fd
        ldx #$18
clr:    sta $d400,x
        sta SID2,x
        dex
        bpl clr
        ldx #$18
ini:    lda left,x
        sta $d400,x
        lda right,x
        sta SID2,x
        dex
        bpl ini
loop:   inc $fd
        lda $fd
        asl
        sta $d402               ; pulse sweep left
        eor #$ff
        sta SID2+$09            ; and right
        lda $fd
        and #$1f
        bne rd
        ldx $fd                 ; now and then retrigger and change a wave
        lda $d404
        lda waves,x
        and #$fe
        sta $d412
        ora #1
        sta $d412
        lda waves+5,x
        and #$fe
        sta SID2+$12
        ora #1
        sta SID2+$12
        stx SID2+$16            ; filter cutoff right
rd:     lda $d41b               ; both chips' OSC3 and ENV3 into the state
        eor SID2+$1b
        clc
        adc $fb
        sta $fb
        lda SID2+$1c
        eor $d41c
        adc $fc
        sta $fc
        lda SID2+$05            ; a write-only register: the chip's data bus
        eor SID2+$19            ; POT of the second SID
        adc $fb
        sta $0400
        sta $d020
        ldx #40
dly:    dex
        bne dly
        jmp loop
left:   .byte $25,$11,$00,$08,$41,$19,$c8, $87,$21,$00,$04,$21,$2a,$8a, $61,$08,$00,$08,$11,$09,$f0, $00,$40,$f1,$1f
right:  .byte $86,$1e,$00,$08,$21,$29,$a9, $a2,$25,$00,$03,$41,$1a,$b8, $0f,$0d,$00,$08,$15,$08,$f0, $00,$50,$f2,$2c
waves:
        .repeat 256+8, i
        .byte ((i / 32) .mod 4 = 0) * $11 + ((i / 32) .mod 4 = 1) * $21 + ((i / 32) .mod 4 = 2) * $41 + ((i / 32) .mod 4 = 3) * $81
        .endrepeat
