;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; SYS - registers are taken from $030C-$030F, and stored there afterwards

CQSYS:
	jsr FRMNUM
	jsr GETADR
	jsr SYSGO
	php
	sty SYREG
	stx SXREG
	sta SAREG
	pla
	sta SPREG
	rts
SYSGO:
	ldy SYREG
	ldx SXREG
	lda SPREG
	pha
	lda SAREG
	plp
	jmp (LINNUM)
