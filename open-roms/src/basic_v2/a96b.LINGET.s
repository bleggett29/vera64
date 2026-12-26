;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

LINGET:
	ldx #0
	stx LINNUM                 	; INITIALIZE LINE NUMBER TO ZERO.
	stx LINNUM+1
MORLIN:
	bcs ONGRTS                 	; IT IS NOT A DIGIT.
	sbc #$30-1                 	; -1 SINCE C=0.
	sta CHARAC                 	; SAVE CHARACTER.
	lda LINNUM+1
	sta INDEX
	cmp #25                    	; LINE NUMBER WILL BE .LT. 64000?
	bcs SNERR3
	lda LINNUM
	asl                        	; MULTIPLY BY 10.
	rol INDEX
	asl
	rol INDEX
	adc LINNUM
	sta LINNUM
	lda INDEX
	adc LINNUM+1
	sta LINNUM+1
	asl LINNUM
	rol LINNUM+1
	lda LINNUM
	adc CHARAC                 	; ADD IN DIGIT.
	sta LINNUM
	bcc NXTLGC
	inc LINNUM+1
NXTLGC:
	jsr CHRGET
	jmp MORLIN

;;; "LET" CODE.
