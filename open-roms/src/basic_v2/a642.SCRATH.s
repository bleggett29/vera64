;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

SCRATH:
	bne FLNRTS                 	; MAKE SURE THERE IS A TERMINATOR.
SCRTCH:
	lda #0                     	; GET A CLEARER.
	tay                        	; SET UP INDEX.
	sta (TXTTAB),y             	; CLEAR	FIRST LINK.
	iny
	sta (TXTTAB),y
	lda TXTTAB
	clc
	adc #2
	sta VARTAB                 	; SETUP [VARTAB].
	lda TXTTAB+1
	adc #0
	sta VARTAB+1
RUNC:
	jsr STXTPT
	lda #0                     	; SET ZERO FLAG
	; THIS CODE IS FOR THE CLEAR COMMAND.
CLEAR:
	bne STKRTS                 	; SYNTAX ERROR IF NO TERMINATOR.
	; CLEAR INITIALIZES THE VARIABLE AND
	; ARRAY SPACE BY RESETING ARYTAB (THE END OF SIMPLE VARIABLE SPACE)
	; AND STREND (THE END OF ARRAY STORAGE). IT FALLS INTO "STKINI"
	; WHICH RESETS THE STACK.
CLEARC:
	lda MEMSIZ                 	; FREE UP STRING SPACE.
	ldy MEMSIZ+1
	sta FRETOP
	sty FRETOP+1
	jsr JCLALL                 	; CLOSE ALL OPEN FILES.
	lda VARTAB                 	; LIBERATE THE
	ldy VARTAB+1
	sta ARYTAB                 	; VARIABLES AND
	sty ARYTAB+1
	sta STREND                 	; ARRAYS.
	sty STREND+1
FLOAD:
	jsr RESTOR                 	; RESTORE DATA.
	; STKINI RESETS THE STACK POINTER ELIMINATING
	; GOSUB AND FOR CONTEXT. STRING TEMPORARIES ARE FREED
	; UP, SUBFLG IS RESET. CONTINUING IS PROHIBITED.
	; AND A DUMMY ENTRY IS LEFT AT THE BOTTOM OF THE STACK SO "FNDFOR" WILL ALWAYS
	; FIND A NON-"FOR" ENTRY AT THE BOTTOM OF THE STACK.
STKINI:
	ldx #TEMPST                	; INITIALIZE STRING TEMPORARIES.
	stx TEMPPT
	pla                        	; SETUP RETURN ADDRESS.
	tay
	pla
	ldx #STKEND-257
	txs
	pha
	tya
	pha
	lda #0
	sta OLDTXT+1               	; DISALLOWING CONTINUING
	sta SUBFLG                 	; ALLOW SUBSCRIPTS.
STKRTS:
	rts
