;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

VAL:
	jsr LEN1
	bne STRVAL
	jmp zero_FAC1

	; FALLTROUGH to STRVAL
