;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

CQOPEN:
	jsr OCPARA
	jsr JOPEN
	bcs LDERR
	rts
CQCLOS:
	jsr OCPARA
	lda ANDMSK
	jsr JCLOSE
	bcs LDERR
	rts
