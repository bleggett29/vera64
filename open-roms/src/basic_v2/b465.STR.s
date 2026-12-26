;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

STR:
	jsr CHKNUM                 	; ARG HAS TO BE NUMERIC.
	ldy #0
	jsr FOUTC                  	; DO ITS OUTPUT.
	pla
	pla
TIMSTR:
	lda #<LOFBUF
	ldy #>LOFBUF
	beq STRLIT                 	; SCAN IT AND TURN IT INTO A STRING.
	; "STRINI" GET STRING SPACE FOR THE CREATION OF A STRING AND
	; CREATES A DESCRIPTOR FOR IT IN "DSCTMP".
