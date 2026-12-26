;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GETFNM:
	lda #FNTK                  	; MUST START WITH FN.
	jsr SYNCHR
	ora #128                   	; PUT FUNCTION BIT ON.
	sta SUBFLG
	jsr PTRGT2                 	; GET POINTER TO FUNCTION OR CREATE ANEW.
	sta DEFPNT
	sty DEFPNT+1
	jmp CHKNUM                 	; MAKE SURE IT'S NOT A STRING AND RETURN.
