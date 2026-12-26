;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FRESTR:
	jsr CHKSTR                 	; MAKE SURE ITS A STRING.
FREFAC:
	lda FAC1_mantissa+2                  	; FREE UP STR PNT'D TO BY FAC.
	ldy FAC1_mantissa+3
FRETMP:
	sta INDEX                  	; GET LENGTH FOR LATER.
	sty INDEX+1
	jsr FRETMS                 	; FREE UP THE TEMPORARY DESC.
	php                        	; SAVE CODES.
	ldy #0                     	; PREP TO GET STUFF.
	lda (INDEX),y              	; GET COUNT AND
	pha                        	; SAVE IT.
	iny
	lda (INDEX),y
	tax                        	; SAVE LOW ORDER.
	iny
	lda (INDEX),y
	tay                        	; SAVE HIGH ORDER.
	pla
	plp                        	; RETURN STATUS.
	bne FRETRT
	cpy FRETOP+1               	; STRING IS LAST ONE IN?
	bne FRETRT
	cpx FRETOP
	bne FRETRT
	pha
	clc
	adc FRETOP
	sta FRETOP
	bcc FREPLA
	inc FRETOP+1
FREPLA:
	pla                        	; GET COUNT BACK.
FRETRT:
	stx INDEX                  	; SAVE FOR LATER USE.
	sty INDEX+1
	rts
