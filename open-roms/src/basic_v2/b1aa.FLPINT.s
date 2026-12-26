;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Convert FAC1 to an integer in .A (high) and .Y (low). Machine code finds this through ADRAY1.

FLPINT:
	jsr AYINT
	lda FAC1_mantissa+2
	ldy FAC1_mantissa+3
	rts
