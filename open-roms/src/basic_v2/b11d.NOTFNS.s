;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

NOTFNS:
	pla                        	; CHECK WHO'S CALLING.
	pha                        	; RESTORE IT.
	cmp #ISVRET-1-((ISVRET-1)/256*256)	; IS EVAL CALLING?
	bne NOTEVL                 	; NO, CARRY ON.
LDZR:
	lda #<ZERO                 	; SET UP PNTR TO SIMULATED ZERO.
	ldy #>ZERO
	rts                        	; FOR STRINGS OR NUMERIC.
	; AND FOR INTEGERS TOO.
NOTEVL:
	lda VARNAM
	ldy VARNAM+1
	cmp #$54
	bne QSTAVR
	cpy #$49+128
	beq LDZR
	cpy #$49
	bne QSTAVR
GOBADV:
	jmp SNERR
QSTAVR:
	cmp #$53
	bne VAROK
	cpy #$54
	beq GOBADV
VAROK:
	lda ARYTAB
	ldy ARYTAB+1
	sta LOWTR                  	; LOWEST THING TO MOVE.
	sty LOWTR+1
	lda STREND                 	; GET HIGHEST ADDR TO MOVE.
	ldy STREND+1
	sta HIGHTR
	sty HIGHTR+1
	clc
	adc #6+ADDPRC
	bcc NOTEVE
	iny
NOTEVE:
	sta HIGHDS                 	; PLACE TO STUFF IT.
	sty HIGHDS+1
	jsr BLTU                   	; MOVE IT ALL.
	; NOTE [Y,A] HAS [HIGHDS] FOR REASON.
	lda HIGHDS                 	; AND SET UP
	ldy HIGHDS+1
	iny
	sta ARYTAB                 	; NEW START OF ARRAY TABLE.
	sty ARYTAB+1
	ldy #0                     	; GET ADDR OF VARIABLE ENTRY.
	lda VARNAM
	sta (LOWTR),y
	iny
	lda VARNAM+1
	sta (LOWTR),y              	; STORE NAME OF VARIABLE.
	lda #0
	iny
	sta (LOWTR),y
	iny
	sta (LOWTR),y
	iny
	sta (LOWTR),y
	iny
	sta (LOWTR),y              	; FOURTH ZERO FOR DEF FUNC.
	iny
	sta (LOWTR),y
