;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

UMULT:
	sty INDEX
	lda (LOWTR),y
	sta ADDEND                 	; LOW, THEN HIGH.
	dey
	lda (LOWTR),y              	; PUT [LOWTR,Y,Y+1] IN FASTER MEMORY.
UMULTD:
	sta ADDEND+1
	lda #16
	sta DECCNT
	ldx #0                     	; CLR THE ACCS.
	ldy #0                     	; RESULT INITIALLY ZERO.
UMULTC:
	txa
	asl                        	; MULTIPLY BY TWO.
	tax
	tya
	rol
	tay
	bcs OMERR1                 	; TWO MUCH !
	asl CURTOL
	rol CURTOL+1
	bcc UMLCNT                 	; NOTHING IN THIS POSITION TO MULTIPLY.
	clc
	txa
	adc ADDEND
	tax
	tya
	adc ADDEND+1
	tay
	bcs OMERR1                 	; MAN, JUST TOO MUCH !
UMLCNT:
	dec DECCNT                 	; DONE?
	bne UMULTC                 	; KEEP IT UP.
UMLRTS:
	rts                        	; YES, ALL DONE.

;;; FRE FUNCTION AND INTEGER TO FLOATING ROUTINES.
