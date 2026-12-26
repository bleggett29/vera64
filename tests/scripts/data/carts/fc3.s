; Final Cartridge III test ROM, bank 0 (16 KB: ROML $8000, ROMH $A000 / $E000).
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
;
; Each bank has its number at ROML $1FF0, which IO2 mirrors at $DFF0.
; Boot (16K mode): print "FC3 TEST", then from RAM select bank 2 through
; $DFFF, note ROML's and IO2's markers ($02B1, $02B2), go back to bank 0
; ($02B3), switch the cartridge off ($DFFF = $70) and loop in RAM.
; Freeze: Ultimax with ROMH at $E000; the handler at $FF00 puts "F" on the
; screen, counts at $02A7 and leaves through RAM, switching the cartridge off.
        .include "common.inc"
        .org $8000
        cbm80 cold
cold:   kinit
        print {$93, "FC3 TEST", 13, 0}
        lda #0
        sta $02a7
        lda $dff0
        sta $02b0           ; bank 0's marker through IO2
        ldx #stub_end - stub - 1
:       lda stub, x
        sta $0340, x
        dex
        bpl :-
        jmp $0340
; copied to $0340
stub:   lda #$42            ; bank 2, 16K, NMI released
        sta $dfff
        lda $9ff0
        sta $02b1
        lda $dff0
        sta $02b2
        lda #$40            ; bank 0
        sta $dfff
        lda $9ff0
        sta $02b3
        lda #$70            ; GAME and EXROM high: cartridge off
        sta $dfff
loop:   inc $02a8
        jmp loop - stub + $0340
        .res stub + $30 - *, $ea
        ; $0370: leave the freeze handler
        lda #$70
        sta $dfff
        pla
        rti
stub_end:
hexdig: rts
        .res $9ff0 - *, $ff
        .byte 0             ; bank number
        .res $a000 - *, $ff
; ROMH: BASIC's place in 16K mode, $E000 in Ultimax
        .res $1f00, $ff
        .org $ff00
nmi:    pha
        lda #6              ; "F"
        sta $0400
        inc $02a7
        jmp $0370
        .res $fffa - *, $ff
        .word nmi, cold & $1fff | $e000, nmi
