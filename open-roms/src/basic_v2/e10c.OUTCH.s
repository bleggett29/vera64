;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

OUTCH:
	jsr JCHROUT
	bcs IOERR
	rts
INCHR:
	jsr JCHRIN
	bcs IOERR
	rts
SETOUT:
	jsr JCKOUT
	bcs IOERR
	rts
SETIN:
	jsr JCHKIN
	bcs IOERR
	rts
CZGETL:
	jsr JGETIN
	bcs IOERR
	rts
