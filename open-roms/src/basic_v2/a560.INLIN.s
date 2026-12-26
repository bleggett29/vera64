;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Read a line to the buffer at $0200. The carriage return goes there too, FININL replaces it with 0.

INLIN:
	ldx #$FF
@1:
	inx
	cpx #BUFMAX + 1
	bcs @2
	jsr INCHR
	sta BUF, x
	eor #13
	bne @1
	jmp FININL
@2:
	ldx #B_ERR_STRING_TOO_LONG
	jmp ERROR
