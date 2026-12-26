;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

INITMS:
	lda TXTTAB+0
	ldy TXTTAB+1
	jsr REASON                         ; is there any memory for BASIC at all?
	lda #<BANNER
	ldy #>BANNER
	jsr STROUT
	jmp SCRTCH
