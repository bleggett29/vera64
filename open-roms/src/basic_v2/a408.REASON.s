;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

REASON:
	cpy FRETOP+1
	bcc REARTS
	bne TRYMOR                 	; GO GARB COLLECT.
	cmp FRETOP
	bcc REARTS
TRYMOR:
	pha
	ldx #8+ADDPRC              	; IF TEMPF2 HAS ZERO IN BETWEEN.
	tya
REASAV:
	pha
	lda HIGHDS-1,x             	; SAVE HIGHDS ON STACK.
	dex
	bpl REASAV                 	; PUT 8 OF THEM ON STK.
	jsr GARBA2                 	; GO GARB COLLECT.
	ldx #256-8-ADDPRC
REASTO:
	pla
	sta HIGHDS+8+ADDPRC,x      	; RESTORE AFTER GARB COLLECT.
	inx
	bmi REASTO
	pla
	tay
	pla                        	; RESTORE A AND Y.
	cpy FRETOP+1               	; COMPARE HIGHS
	bcc REARTS
	bne OMERR                  	; HIGHER IS BAD.
	cmp FRETOP                 	; AND THE LOWS.
	bcs OMERR
REARTS:
	rts

;;; ERROR HANDLER, READY, TERMINAL INPUT, COMPACTIFY, NEW, REINIT.
