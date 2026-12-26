; EasyFlash save-slot test: what a game's save code does with the 29F040s.
; Erase a 64 KB sector (banks 56-63 of the ROML chip) polling the toggle bit
; (DQ6) and counting the polls; program 16 bytes with data polling; erase two
; sectors in one command (the 50-cycle window); read the chip's ID
; (autoselect); program a 1 over a 0 (a programming error: DQ5 set) and
; reset the chip with $F0. Then print it all with the KERNAL in 16K mode.
; On a real chip, or in VICE, the erase takes about a second per sector, so
; the poll counts are large; with instant erasing they would be 0.
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
CHROUT = $ffd2
res    = $0e00              ; results (Ultimax has RAM only at $0000-$0FFF)
        .org $e000
        jmp start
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
        lda ramcode+512,x
        sta $0a00,x
        inx
        bne :-
        jmp $0800
ramcode:
        .org $0800
        ; --- 1: erase sector 7 (bank 56 = $70000), counting DQ6 polls
        jsr unlock
        lda #$80
        sta $8555
        jsr unlock
        lda #56
        sta $de00
        lda #$30
        sta $8000
        jsr poll
        lda cnt
        sta res+0
        lda cnt+1
        sta res+1
        lda cnt+2
        sta res+11
        lda $8000
        sta res+2           ; $FF after the erase
        ; --- 2: program 16 bytes at bank 56 $8000 with data polling
        ldy #0
prog:   jsr unlock
        lda #$a0
        sta $8555
        lda #56
        sta $de00
        tya
        eor #$5a
        sta $8000,y
:       cmp $8000,y         ; DQ7 data polling: done when it reads back
        bne :-
        iny
        cpy #16
        bne prog
        ldy #15
:       lda $8000,y
        sta res+$10,y
        dey
        bpl :-
        ; --- 3: erase sectors 6 and 7 in one go
        jsr unlock
        lda #$80
        sta $8555
        jsr unlock
        lda #48
        sta $de00
        lda #$30
        sta $8000           ; sector 6
        lda #56
        sta $de00
        lda #$30
        sta $8000           ; sector 7, within the 50-cycle window
        jsr poll
        lda cnt
        sta res+3
        lda cnt+1
        sta res+4
        lda cnt+2
        sta res+12
        lda $8000
        sta res+5           ; bank 56: $FF again
        lda #48
        sta $de00
        lda $8000
        sta res+6           ; bank 48: $FF
        ; --- 4: autoselect: manufacturer and device ID
        jsr unlock
        lda #$90
        sta $8555
        lda $8000
        sta res+7           ; $01 AMD
        lda $8001
        sta res+8           ; $A4 29F040
        lda #$f0
        sta $8000           ; back to reading
        ; --- 5: program $FF over $00: the chip can't set bits (DQ5 error)
        lda #48
        sta $de00
        jsr unlock
        lda #$a0
        sta $8555
        lda #$00
        sta $8100           ; first make a 0
        jsr unlock
        lda #$a0
        sta $8555
        lda #$ff
        sta $8100           ; then try to program it back to 1
        lda $8100
        and #$a0            ; status: DQ7 = inverse, DQ5 = error
        sta res+9
        lda #$f0
        sta $8000           ; reset
        lda $8100
        sta res+10          ; still $00
        ; --- print, in 16K mode with the KERNAL
        lda #$07
        sta $de02
        jsr $fda3
        jsr $fd50
        jsr $fd15
        jsr $ff5b
        cli
        ldx #0
        jsr str             ; "ERASE "
        lda res+11
        jsr hex2
        lda res+1
        jsr hex2
        lda res+0
        jsr hex2
        lda #' '
        jsr CHROUT
        lda res+2
        jsr hex2
        ldx #s2-msgs
        jsr str             ; "PROG "
        ldy #0
:       lda res+$10,y
        jsr hex2
        iny
        cpy #8
        bne :-
        ldx #s3-msgs
        jsr str             ; "ERASE2 "
        lda res+12
        jsr hex2
        lda res+4
        jsr hex2
        lda res+3
        jsr hex2
        lda #' '
        jsr CHROUT
        lda res+5
        jsr hex2
        lda res+6
        jsr hex2
        ldx #s4-msgs
        jsr str             ; "ID "
        lda res+7
        jsr hex2
        lda res+8
        jsr hex2
        ldx #s5-msgs
        jsr str             ; "ERROR "
        lda res+9
        jsr hex2
        lda res+10
        jsr hex2
        ldx #s6-msgs
        jsr str
loop:   jmp loop

unlock: lda #$aa
        sta $8555
        lda #$55
        sta $82aa
        rts
; wait for the erase: DQ6 toggles on every read while it runs
poll:   lda #0
        sta cnt
        sta cnt+1
        sta cnt+2
:       lda $8000
        eor $8000
        and #$40
        beq :+
        inc cnt
        bne :-
        inc cnt+1
        bne :-
        inc cnt+2
        jmp :-
:       rts
cnt:    .byte 0, 0, 0
str:    lda msgs,x
        beq :+
        jsr CHROUT
        inx
        bne str
:       rts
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
msgs:   .byte $93, "ERASE ", 0
s2:     .byte 13, "PROG ", 0
s3:     .byte 13, "ERASE2 ", 0
s4:     .byte 13, "ID ", 0
s5:     .byte 13, "ERROR ", 0
s6:     .byte 13, "DONE", 13, 0
