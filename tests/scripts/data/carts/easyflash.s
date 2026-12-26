; EasyFlash: boots in Ultimax from bank 0 ROMH, copies a test to RAM and runs it:
; banking ($DE00), the mode register ($DE02), the 256 bytes of RAM at $DF00,
; and programming a byte into flash (bank 1, ROML $9000) with the 29F040's
; unlock sequence; then prints the results with the KERNAL in 16K mode.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
CHROUT = $ffd2
        .org $e000
        jmp start           ; reset vector → $E000, NMI/IRQ → the RTI at $E003 (set by build.sh)
        rti
start:  sei
        cld
        ldx #$ff
        txs
        ldx #0
:       lda ramcode,x
        sta $0800,x
        lda ramcode+256,x
        sta $0900,x
        inx
        bne :-
        jmp $0800
ramcode:
        .org $0800
        ; Ultimax still: program $3C into flash at bank 1, ROML $9000
        lda #0
        sta $de00
        lda #$aa
        sta $8555
        lda #$55
        sta $82aa
        lda #$a0
        sta $8555
        lda #1
        sta $de00
        lda #$3c
        sta $9000
        lda $9000
        sta $02             ; read back while still Ultimax
        ; 16K mode with the KERNAL: bank 1 at $8000
        lda #$07
        sta $de02
        lda $9ff0
        sta $03             ; $42 from the CRT
        lda #$a5
        sta $df10           ; cartridge RAM
        lda $df10
        sta $04
        lda $02
        pha
        lda $03
        pha
        lda $04
        pha
        ; the KERNAL's start-up (the results wait on the stack)
        jsr $fda3           ; IOINIT
        jsr $fd50           ; RAMTAS (sets the screen page CINT uses)
        jsr $fd15
        jsr $ff5b
        cli
        ldx #0
:       lda txt1,x
        beq :+
        jsr CHROUT
        inx
        bne :-
:       pla
        jsr hex2            ; $DF10 read back
        ldx #0
:       lda txt2,x
        beq :+
        jsr CHROUT
        inx
        bne :-
:       pla
        jsr hex2            ; bank 1 $9FF0
        ldx #0
:       lda txt3,x
        beq :+
        jsr CHROUT
        inx
        bne :-
:       pla
        jsr hex2            ; flash after programming
        ldx #0
:       lda txt4,x
        beq loop
        jsr CHROUT
        inx
        bne :-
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
txt1:   .byte $93, "EASYFLASH", 13, "IO2 RAM ", 0
txt2:   .byte 13, "BANK 1 ", 0
txt3:   .byte 13, "FLASH ", 0
txt4:   .byte 13, "DONE", 13, 0
