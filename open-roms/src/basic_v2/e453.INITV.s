;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

INITV:
	ldy #11
@1:
	lda VECTAB, y
	sta IERROR, y
	dey
	bpl @1
	rts
