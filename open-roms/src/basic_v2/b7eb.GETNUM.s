;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GETNUM:
	jsr FRMNUM                 	; GET ADDRESS.
	jsr GETADR                 	; GET THAT LOCATION.
COMBYT:
	jsr CHKCOM                 	; CHECK FOR A COMMA.
	jmp GETBYT                 	; GET SOMETHING TO STORE AND RETURN.
GETADR:
	lda FAC1_sign                 	; EXAMINE sgn_FAC1_A.
	bmi GOFUC                  	; FUNCTION CALL ERROR.
	lda FAC1_exponent                 	; EXAMINE EXPONENT.
	cmp #145
	bcs GOFUC                  	; FUNCTION CALL ERROR.
	jsr QINT                   	; INTEGERIZE IT.
	lda FAC1_mantissa+2
	ldy FAC1_mantissa+3
	sty POKER
	sta POKER+1
	rts                        	; IT'S DONE !.
