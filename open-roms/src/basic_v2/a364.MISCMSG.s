;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Other messages

OKTXT:
	!byte 13
	!text "OK"
	!byte 13, 0
ERR:
	!text "  ERROR"
	!byte 0
INTXT:
	!text " IN "
	!byte 0
REDDY:
	!byte 13, 10
	!text "READY."
	!byte 13, 10, 0
BRKTXT:
	!byte 13, 10
	!text "BREAK"
	!byte 0, $80                   ; it is the text of error 30 too
