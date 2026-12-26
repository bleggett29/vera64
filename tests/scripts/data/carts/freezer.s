; Freezer test ROM (Action Replay / Retro Replay layout: 8 KB bank 0, which the
; cartridge maps at $8000 in 8K mode and at $E000 in Ultimax when frozen).
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
;
; Boot: print "FREEZER TEST", copy two stubs to RAM, switch the cartridge off
; ($DE00 = $46: release, disable, mode "off") and loop in RAM counting.
; Freeze: the cartridge pulls NMI and maps itself in as Ultimax; the CPU takes
; the NMI vector from it ($FF00 here). The handler writes $5A to the cartridge
; RAM at $8000 (AR maps its RAM there when frozen), shows what it reads back,
; puts "F" on the screen, counts the freezes at $02A7 and leaves through the
; RAM stub, which switches the cartridge off again and returns.
        .include "common.inc"
        .org $8000
        cbm80 cold
cold:   kinit
        print {$93, "FREEZER TEST", 13, 0}
        lda #0
        sta $02a7
        ldx #stub_end - stub - 1
:       lda stub, x
        sta $0340, x
        dex
        bpl :-
        jmp $0340
; copied to $0340
stub:   lda #$46            ; release freeze, disable, cartridge off
        sta $de00
:       inc $02a8           ; the main loop, in RAM
        jmp $0345
        .res stub + $10 - *, $ea
        ; $0350: leave the freeze handler
        lda #$46
        sta $de00
        pla
        rti
stub_end:
hexdig: rts
        .res $9f00 - *, $ff
; --- the freeze handler, at $FF00 while the cartridge is in Ultimax
        .org $ff00
nmi:    pha
        lda #$5a
        sta $8000           ; cartridge RAM
        lda $8000
        sta $0401
        lda #6              ; "F"
        sta $0400
        inc $02a7
        jmp $0350
        .res $fffa - *, $ff
        .word nmi, cold & $1fff | $e000, nmi
