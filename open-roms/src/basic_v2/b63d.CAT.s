;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

CAT:
	lda FAC1_mantissa+3                  	; PSH HIGH ORDER ONTO STACK.
	pha
	lda FAC1_mantissa+2                  	; AND THE LOW.
	pha
	jsr EVAL                   	; CAN COME BACK HERE SINCE
	; OPERATOR IS KNOWN.
	jsr CHKSTR                 	; RESULT MUST BE STRING.
	pla
	sta STRNG1                 	; GET HIGH ORDER OF OLD DESC.
	pla
	sta STRNG1+1
	ldy #0
	lda (STRNG1),y             	; GET LENGTH OF OLD STRING.
	clc
	adc (FAC1_mantissa+2),y
	bcc SIZEOK                 	; RESULT IS LESS THAN 256.
	ldx #B_ERR_STRING_TOO_LONG                 	; ERROR "LONG STRING".
	jmp ERROR
SIZEOK:
	jsr STRINI                 	; INITIALIZE STRING.
	jsr MOVINS                 	; MOVE IT.
	lda DSCPNT                 	; GET POINTER TO SECOND.
	ldy DSCPNT+1
	jsr FRETMP                 	; FREE IT.
	jsr MOVDO
	lda STRNG1
	ldy STRNG1+1
	jsr FRETMP
	jsr PUTNEW
	jmp TSTOP                  	; "CAT" REENTERS FORM EVAL AT TSTOP.
