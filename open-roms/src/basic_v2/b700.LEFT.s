;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

LEFT:
	jsr PREAM                  	; TEST PARAMETERS.
	cmp (DSCPNT),y
	tya
RLEFT:
	bcc RLEFT1
	lda (DSCPNT),y
	tax                        	; PUT LENGTH INTO X.
	tya                        	; ZERO A, THE OFFSET.
RLEFT1:
	pha                        	; SAVE OFFSET.
RLEFT2:
	txa
RLEFT3:
	pha                        	; SAVE LENGTH.
	jsr STRSPA                 	; GET SPACE.
	lda DSCPNT
	ldy DSCPNT+1
	jsr FRETMP
	pla
	tay
	pla
	clc
	adc INDEX                  	; COMPUTE WHERE TO COPY.
	sta INDEX
	bcc PULMOR
	inc INDEX+1
PULMOR:
	tya
	jsr MOVDO                  	; GO MOVE IT.
	jmp PUTNEW
