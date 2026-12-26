;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

CQSAVE:
	jsr SLPARA
	ldy VARTAB+1
	ldx VARTAB+0
	lda #TXTTAB
	jsr JSAVE
	bcs IOERR
	rts
