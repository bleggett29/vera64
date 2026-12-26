; A raster interrupt for VERA64's profiler test: at line 100 the handler
; turns the border red, waits out about 8 raster lines, turns it back;
; the main loop meanwhile counts in a busy loop.
; (cc65's c64-asm.cfg adds the BASIC SYS line.)
; Build: cl65 -t c64 -g -C c64-asm.cfg -u __EXEHDR__ -Wl --dbgfile,rasterirq.dbg -Ln rasterirq.lbl -o rasterirq.prg rasterirq.s
; (C) 2026 VERA Labs by Brian Scott. GPL-2.0-or-later.

        .code
start:  sei
        lda #$7f
        sta $dc0d          ; no CIA interrupts
        lda $dc0d
        lda #<irq
        sta $0314
        lda #>irq
        sta $0315
        lda #100
        sta $d012
        lda $d011
        and #$7f
        sta $d011
        lda #1
        sta $d01a          ; raster interrupt on
        cli
main:   jsr count
        jmp main

count:  inc counter
        bne :+
        inc counter+1
:       rts

irq:    lda #2
        sta $d020
        jsr wait_lines
        lda #14
        sta $d020
        lda #1
        sta $d019          ; acknowledge
        jmp $ea81          ; KERNAL: restore registers, RTI

wait_lines:
        ldx #8
@line:  lda $d012
@same:  cmp $d012
        beq @same
        dex
        bne @line
        rts

        .bss
counter: .res 2
