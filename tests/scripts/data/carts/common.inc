; Shared bits for the cartridge test ROMs.  (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.
CHROUT = $ffd2
.macro cbm80 cold
        .word cold, cold
        .byte $c3, $c2, $cd, $38, $30     ; "CBM80"
.endmacro
; the KERNAL's own start-up, as a cartridge that takes the reset must do it
.macro kinit
        sei
        cld
        ldx #$ff
        txs
        jsr $fda3           ; IOINIT
        jsr $fd50           ; RAMTAS
        jsr $fd15           ; RESTOR
        jsr $ff5b           ; CINT
        cli
.endmacro
; print a zero-terminated string with CHROUT
.macro print str
        .local loop, done, s
        ldx #0
loop:   lda s,x
        beq done
        jsr CHROUT
        inx
        bne loop
        jmp done
s:      .byte str, 0
done:
.endmacro
; print A as two hex digits
.macro hexa
        .local lo, d1, d2
        pha
        lsr
        lsr
        lsr
        lsr
        jsr hexdig
        pla
        and #$0f
        jsr hexdig
.endmacro
