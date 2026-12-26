;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

IF:
	jsr FRMEVL                 	; EVALUATE A FORMULA.
	jsr CHRGOT                 	; GET CURRENT CHARACTER.
	cmp #GOTOTK                	; IS TERMINATING CHARACTER A GOTOTK?
	beq OKGOTO                 	; YES.
	lda #THENTK                	; NO, IT MUST BE "THEN".
	jsr SYNCHR
OKGOTO:
	lda FAC1_exponent                 	; 0=FALSE. ALL OTHERS TRUE.
	bne DOCOND                 	; TRUE !
REM:
	jsr REMN                   	; SKIP REST OF STATEMENT.
	beq ADDON                  	; WILL ALWAYS BRANCH.
DOCOND:
	jsr CHRGOT                 	; TEST CURRENT CHARACTER.
	bcs DOCO                   	; IF A NUMBER, GOTO IT.
	jmp GOTO
DOCO:
	jmp GONE3                  	; INTERPRET NEW STATEMENT.

;;; "ON ... GO TO ..." CODE.
