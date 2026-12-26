;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

CHR:
	jsr CONINT                 	; GET INTEGER IN RANGE.
	txa
	pha
	lda #1                     	; ONE-CHARACTER STRING.
	jsr STRSPA                 	; GET SPACE FOR STRING.
	pla
	ldy #0
	sta (DSCTMP+1),y
	pla                        	; GET RID OF "CHKNUM" RETURN ADDR.
	pla
RLZRET:
	jmp PUTNEW                 	; SETUP FAC TO POINT TO DESC.
	; THE FOLLOWING IS THE LEFT$($,#) FUNCTION.
	; IT TAKES THE LEFTMOST # CHARACTERS OF THE STRING.
	; IF # .GT. THE LEN OF THE STRING, IT RETURNS THE WHOLE STRING.
