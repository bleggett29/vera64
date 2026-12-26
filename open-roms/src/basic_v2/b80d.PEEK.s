;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

PEEK:
	lda POKER+1
	pha
	lda POKER
	pha
	jsr GETADR
	ldy #0
GETCON:
	lda (POKER),y              	; GET THAT BYTE.
	tay
DOSGFL:
	pla
	sta POKER
	pla
	sta POKER+1
	jmp SNGFLT                 	; convert_A_to_FAC1 IT.
