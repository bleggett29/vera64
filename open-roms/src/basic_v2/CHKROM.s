;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Does the variable pointer in FAC1 show the zero constant in the ROM? This is how PTRGET returns
; TI, TI$, ST and every variable that does not exist. Z flag set if so.

CHKROM:
	ldx FAC1_mantissa+3
	cpx #>ZERO
	rts
