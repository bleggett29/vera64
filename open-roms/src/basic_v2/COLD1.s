;; #LAYOUT# STD *       #TAKE-HIGH
;; #LAYOUT# *   *       #IGNORE

; Second part of the cold start

COLD1:
	jsr INITMS
	ldx #<(STKEND)
	txs
	jmp TOREADY
