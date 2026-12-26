;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GETSPA:
	lsr GARBFL                 	; SIGNAL NO GARBAGE COLLECTION YET.
TRYAG2:
	pha                        	; SAVE FOR LATER.
	eor #255
	sec                        	; ADD ONE TO COMPLETE NEGATION.
	adc FRETOP
	ldy FRETOP+1
	bcs TRYAG3
	dey
TRYAG3:
	cpy STREND+1               	; COMPARE HIGH ORDERS.
	bcc GARBAG                 	; MAKE ROOM FOR MORE.
	bne STRFRE                 	; SAVE NEW FRETOP.
	cmp STREND                 	; COMPARE LOW ORDERS.
	bcc GARBAG                 	; CLEAN UP.
STRFRE:
	sta FRETOP                 	; SAVE NEW [FRETOP].
	sty FRETOP+1
	sta FRESPC                 	; PUT IT THERE OLD MAN.
	sty FRESPC+1
	tax                        	; PRESERVE A IN X.
	pla                        	; GET COUNT BACK IN ACCA.
	rts                        	; ALL DONE.
GARBAG:
	ldx #B_ERR_OUT_OF_MEMORY                 	; "OUT OF STRING SPACE"
	lda GARBFL
	bmi ERRGO2
	jsr GARBA2
	lda #128
	sta GARBFL
	pla                        	; GET BACK STRING LENGTH.
	bne TRYAG2                 	; ALWAYS BRANCHES.
