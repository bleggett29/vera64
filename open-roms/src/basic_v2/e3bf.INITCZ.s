;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Prepare the zero page and the memory pointers

INITCZ:
	ldy #RNDX + 4 - CHRGET             ; CHRGET, and the first random number
@1:
	lda INITAT, y
	sta CHRGET, y
	dey
	bpl @1

	sec                                ; memory available for BASIC
	jsr JMEMTOP
	sty MEMSIZ+1
	stx MEMSIZ+0
	sty FRETOP+1
	stx FRETOP+0
	sec
	jsr JMEMBOT
	sty TXTTAB+1
	stx TXTTAB+0

	ldx #<GIVAYF                       ; number conversion, for machine code programs
	ldy #>GIVAYF
	stx ADRAY2+0
	sty ADRAY2+1
	ldx #<FLPINT
	ldy #>FLPINT
	stx ADRAY1+0
	sty ADRAY1+1

	ldx #<FCERR                        ; USR is not set yet
	ldy #>FCERR
	stx USRADD+0
	sty USRADD+1
	lda #$4C                           ; JMP
	sta USRPOK
	sta JMPER

	ldx #TEMPST
	stx TEMPPT
	ldx #STRSIZ
	stx FOUR6
	ldx #1
	stx BUF-4                          ; fake link for a line typed in direct mode
	stx BUF-3
	dex                                ; .X = 0
	stx LASTPT+1
	stx CHANNL
	stx BITS

	txa
	sta (TXTTAB, x)                    ; a zero byte has to be in front of the program
	inc TXTTAB+0
	bne @2
	inc TXTTAB+1
@2:
	rts
