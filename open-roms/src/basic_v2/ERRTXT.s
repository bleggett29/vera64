;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Print the text from INDEX, the last character has the highest bit set

ERRTXT:
	ldy #$FF
@1:
	iny
	lda (INDEX), y
	pha
	and #$7F
	jsr OUTDO
	pla
	bpl @1
	rts
