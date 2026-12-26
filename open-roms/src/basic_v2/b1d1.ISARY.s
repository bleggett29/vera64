;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

ISARY:
	lda DIMFLG
	ora INTFLG
	pha                        	; SAVE [DIMFLG] FOR RECURSION.
	lda VALTYP
	pha                        	; SAVE [VALTYP] FOR RECURSION.
	ldy #0                     	; SET NUMBER OF DIMENSIONS TO ZERO.
INDLOP:
	tya                        	; SAVE NUMBER OF DIMS.
	pha
	lda VARNAM+1               	; SAVE LOOKS.
	pha
	lda VARNAM
	pha
	jsr INTIDX                 	; EVALUATE INDICE INTO FAC1_mantissa+2&LO.
	pla                        	; GET BACK ALL... WE'RE HOME.
	sta VARNAM
	pla
	sta VARNAM+1
	pla                        	; (# OF DIMS).
	tay
	tsx
	lda 258,x
	pha                        	; PUSH DIMFLG AND VALTYP FURTHER.
	lda 257,x
	pha
	lda INDICE                 	; PUT INDICE ONTO STACK.
	sta 258,x                  	; UNDER DIMFLG AND VALTYP.
	lda INDICE+1
	sta 257,x
	iny                        	; INCREMENT # OF DIMS.
	jsr CHRGOT                 	; GET TERMINATING CHARACTER.
	cmp #44                    	; A COMMA?
	beq INDLOP                 	; YES.
	sty COUNT                  	; SAVE COUNT OF DIMS.
	jsr CHKCLS                 	; MUST BE CLOSED PAREN.
	pla
	sta VALTYP                 	; GET VALTYP AND
	pla
	sta INTFLG
	and #127
	sta DIMFLG                 	; DIMFLG OFF STACK.
	ldx ARYTAB                 	; PLACE TO START SEARCH.
	lda ARYTAB+1
LOPFDA:
	stx LOWTR
	sta LOWTR+1
	cmp STREND+1               	; END OF ARRAYS?
	bne LOPFDV
	cpx STREND
	beq NOTFDD                 	; A FINE THING! NO ARRAY!.
LOPFDV:
	ldy #0
	lda (LOWTR),y
	iny
	cmp VARNAM                 	; COMPARE HIGH ORDERS.
	bne NMARY1                 	; NO WAY IS IT THIS. GET OUT OF HERE.
	lda VARNAM+1
	cmp (LOWTR),y              	; LOW ORDERS?
	beq GOTARY                 	; WELL, HERE IT IS !!
NMARY1:
	iny
	lda (LOWTR),y              	; GET LENGTH.
	clc
	adc LOWTR
	tax
	iny
	lda (LOWTR),y
	adc LOWTR+1
	bcc LOPFDA                 	; ALWAYS BRANCHES.
BSERR:
	ldx #B_ERR_BAD_SUBSCRIPT                 	; GET BAD SUB ERROR NUMBER.
	+SKIP2
FCERR:
illegal_quantity_error:
	ldx #B_ERR_ILLEGAL_QUANTITY                 	; TOO BIG. "FUNCTION CALL" ERROR.
ERRGO3:
	jmp ERROR
GOTARY:
	ldx #B_ERR_REDIMD_ARRAY                 	; PERHAPS A "RE-DIMENSION" ERROR
	lda DIMFLG                 	; TEST THE DIMFLG
	bne ERRGO3
	jsr FMAPTR
	lda COUNT                  	; GET NUMBER OF DIMS INPUT.
	ldy #4
	cmp (LOWTR),y              	; # OF DIMS THE SAME?
	bne BSERR                  	; SAME SO GO GET DEFINITION.
	jmp GETDEF
	; HERE WHEN VARIABLE IS NOT FOUND IN THE ARRAY TABLE.
	; BUILDING AN ENTRY.
	; PUT DOWN THE DESCRIPTOR.
	; SETUP NUMBER OF DIMENSIONS.
	; MAKE SURE THERE IS ROOM FOR THE NEW ENTRY.
	; REMEMBER "VARPNT".
	; TALLY=4.
	; SKIP 2 LOCS FOR LATER FILL IN OF SIZE.
	; LOOP: GET AN INDICE
	; PUT DOWN NUMBER+1 AND INCREMENT VARPTR.
	; TALLY=TALLY*NUMBER+1.
	; DECREMENT NUMBER-DIMS.
	; BNE LOOP
	; CALL "REASON" WITH [Y,A] REFLECTING LAST LOC OF VARIABLE.
	; UPDATE STREND.
	; ZERO ALL.
	; MAKE TALLY INCLUDE MAXDIMS AND DESCRIPTOR.
	; PUT DOWN TALLY.
	; IF CALLED BY DIMENSION, RETURN.
	; OTHERWISE INDEX INTO THE VARIABLE AS IF IT
	; WERE FOUND ON THE INITIAL SEARCH.
NOTFDD:
	jsr FMAPTR                 	; FORM ARYPNT.
	jsr REASON
	ldy #0
	sty CURTOL+1
	ldx #5
	lda VARNAM                 	; THIS CODE ONLY WORKS FOR INTPRC=1
	sta (LOWTR),y              	; IF ADDPRC=1.
	bpl NOTFLT
	dex
NOTFLT:
	iny
	lda VARNAM+1
	sta (LOWTR),y
	bpl STOMLT
	dex
	dex
STOMLT:
	stx CURTOL
	lda COUNT
	iny
	iny
	iny
	sta (LOWTR),y              	; SAVE NUMBER OF DIMENSIONS.
LOPPTA:
	ldx #11                    	; DEFAULT SIZE.
	lda #0
	bit DIMFLG
	bvc NOTDIM                 	; NOT IN A DIM STATEMENT.
	pla                        	; GET LOW ORDER OF INDICE.
	clc
	adc #1
	tax
	pla                        	; GET HIGH PART OF INDICE.
	adc #0
NOTDIM:
	iny
	sta (LOWTR),y              	; STORE HIGH PART OF INDICE.
	iny
	txa
	sta (LOWTR),y              	; STORE LOW ORDER OF INDICE.
	jsr UMULT                  	; [X,A]=[CURTOL]*[LOWTR,Y]
	stx CURTOL                 	; SAVE NEW TALLY.
	sta CURTOL+1
	ldy INDEX
	dec COUNT                  	; ANY MORE INDICES LEFT?
	bne LOPPTA                 	; YES.
	adc ARYPNT+1
	bcs OMERR1                 	; OVERFLOW.
	sta ARYPNT+1               	; COMPUTE WHERE TO ZERO.
	tay
	txa
	adc ARYPNT
	bcc GREASE
	iny
	beq OMERR1
GREASE:
	jsr REASON                 	; GET ROOM.
	sta STREND                 	; NEW END OF STORAGE.
	sty STREND+1
	lda #0                     	; STORING [ACCA] IS FASTER THAN CLEAR.
	inc CURTOL+1
	ldy CURTOL
	beq DECCUR
ZERITA:
	dey
	sta (ARYPNT),y
	bne ZERITA                 	; NO. CONTINUE.
DECCUR:
	dec ARYPNT+1
	dec CURTOL+1
	bne ZERITA                 	; DO ANOTHER BLOCK.
	inc ARYPNT+1               	; BUMP BACK UP. WILL USE LATER.
	sec
	lda STREND                 	; RESTORE [ACCA].
	sbc LOWTR                  	; DETERMINE LENGTH.
	ldy #2
	sta (LOWTR),y              	; LOW.
	lda STREND+1
	iny
	sbc LOWTR+1
	sta (LOWTR),y              	; HIGH.
	lda DIMFLG
	bne DIMRTS                 	; BYE.
	iny
	; AT THIS POINT [LOWTR,Y] POINTS BEYOND THE SIZE TO THE NUMBER OF
	; DIMENSIONS. STRATEGY:
	; NUMDIM=NUMBER OF DIMENSIONS.
	; CURTOL=0.
	; INLPNM:GET A NEW INDICE.
	; MAKE SURE INDICE IS NOT TOO BIG.
	; MULTIPLY CURTOL BY CURMAX.
	; ADD INDICE TO CURTOL.
	; NUMDIM=NUMDIM-1.
	; BNE	INLPNM.
	; USE [CURTOL]*4 AS OFFSET.
GETDEF:
	lda (LOWTR),y
	sta COUNT                  	; SAVE A COUNTER.
	lda #0                     	; ZERO [CURTOL].
	sta CURTOL
INLPNM:
	sta CURTOL+1
	iny
	pla                        	; GET LOW INDICE.
	tax
	sta INDICE
	pla                        	; AND THE HIGH PART
	sta INDICE+1
	cmp (LOWTR),y              	; COMPARE WITH MAX INDICE.
	bcc INLPN2
	bne BSERR7                 	; IF GREATER, "BAD SUBSCRIPT" ERROR.
	iny
	txa
	cmp (LOWTR),y
	bcc INLPN1
BSERR7:
	jmp BSERR
OMERR1:
	jmp OMERR
INLPN2:
	iny
INLPN1:
	lda CURTOL+1               	; DON'T MULTIPLY IF CURTOL=0.
	ora CURTOL
	clc                        	; PREPARE TO GET INDICE BACK.
	beq ADDIND                 	; GET HIGH PART OF INDICE BACK.
	jsr UMULT                  	; MULTIPLY [CURTOL] BY [LOWTR,Y,Y+1].
	txa
	adc INDICE                 	; ADD IN [INDICE].
	tax
	tya
	ldy INDEX1
ADDIND:
	adc INDICE+1
	stx CURTOL
	dec COUNT                  	; ANY MORE?
	bne INLPNM                 	; YES.
	sta CURTOL+1               	; FIX ARRAY BUG ****
	ldx #5                     	; THIS CODE ONLY WORKS FOR INTPRC=1
	lda VARNAM                 	; IF ADDPRC=1.
	bpl NOTFL1
	dex
NOTFL1:
	lda VARNAM+1
	bpl STOML1
	dex
	dex
STOML1:
	stx ADDEND
	lda #0
	jsr UMULTD                 	; ON RTS, A&Y=HI . X=LO.
	txa
	adc ARYPNT
	sta VARPNT
	tya
	adc ARYPNT+1
	sta VARPNT+1
	tay
	lda VARPNT
DIMRTS:
	rts                        	; RETURN TO CALLER.

;;; INTEGER ARITHMETIC ROUTINES.

	; TWO BYTE UNSIGNED INTEGER MULTIPLY.
	; THIS IS FOR MULTIPLY DIMENSIONED ARRAYS.
	; [X,Y]=[X,A]=[CURTOL]*[LOWTR,Y,Y+1].
