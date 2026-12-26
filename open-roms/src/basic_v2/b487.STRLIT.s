;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

STRLIT:
	ldx #34                    	; ASSUME STRING ENDS ON QUOTE.
	stx CHARAC
	stx ENDCHR
STRLT2:
	sta STRNG1                 	; SAVE POINTER TO STRING.
	sty STRNG1+1
	sta DSCTMP+1               	; IN CASE NO STRCPY.
	sty DSCTMP+2
	ldy #255                   	; INITIALIZE CHARACTER COUNT.
STRGET:
	iny
	lda (STRNG1),y             	; GET CHARACTER.
	beq STRFI1                 	; IF ZERO.
	cmp CHARAC                 	; THIS TERMINATOR?
	beq STRFIN                 	; YES.
	cmp ENDCHR
	bne STRGET                 	; LOOK FURTHER.
STRFIN:
	cmp #34                    	; QUOTE?
	beq STRFI2
STRFI1:
	clc                        	; NO, BACK UP.
STRFI2:
	sty DSCTMP                 	; RETAIN COUNT.
	tya
	adc STRNG1                 	; WISHING TO SET [TXTPTR].
	sta STRNG2
	ldx STRNG1+1
	bcc STRST2
	inx
STRST2:
	stx STRNG2+1
	lda STRNG1+1               	; IF PAGE 0, COPY SINCE IT IS EITHER
	; A STRING CONSTANT IN BUF OR A STR$
	; RESULT IN LOFBUF
	beq STRCP
	cmp #BUFPAG
	bne PUTNEW
STRCP:
	tya
	jsr STRINI
	ldx STRNG1
	ldy STRNG1+1
	jsr MOVSTR                 	; MOVE STRING.
	; SOME STRING FUNCTION IS RETURNING A RESULT IN DSCTMP.
	; SETUP A TEMP DESCRIPTOR WITH DSCTMP IN IT.
	; PUT A POINTER TO THE DESCRIPTOR IN FAC1_mantissa+2&LO AND FLAG THE
	; RESULT AS TYPE STRING.
