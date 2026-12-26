;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

FRMEVL:
	ldx TXTPTR
	bne FRMEV1
	dec TXTPTR+1
FRMEV1:
	dec TXTPTR
	ldx #0                     	; INITIAL DUMMY PRECEDENCE IS 0.
	+SKIP1
LPOPER:
	pha                        	; SAVE LOW PRECEDENCE. (MASK.)
	txa
	pha                        	; SAVE HIGH PRECEDENCE.
	lda #1
	jsr GETSTK                 	; MAKE SURE THERE IS ROOM FOR
	; RECURSIVE CALLS.
	jsr EVAL                   	; EVALUATE SOMETHING.
	lda #0                     	; PREPARE TO BUILD MASK MAYBE.
	sta OPMASK
TSTOP:
	jsr CHRGOT                 	; REGET LAST CHARACTER.
LOPREL:
	sec                        	; PREP TO SUBTRACT.
	sbc #GREATK                	; IS CURRENT CHARACTER A RELATION?
	bcc ENDREL                 	; NO. RELATIONS ALL THROUGH.
	cmp #LESSTK-GREATK+1       	; REALLY RELATIONAL?
	bcs ENDREL                 	; NO -- JUST BIG.
	cmp #1                     	; RESET CARRY FOR ZERO ONLY.
	rol                        	; 0 TO 1, 1 TO 2, 2 TO 4.
	eor #1
	eor OPMASK                 	; BRING IN THE OLD BITS.
	cmp OPMASK                 	; MAKE SURE THE NEW MASK IS BIGGER.
	bcc SNERR5                 	; SYNTAX ERROR. BECAUSE TWO OF THE SAME.
	sta OPMASK                 	; SAVE MASK.
	jsr CHRGET
	jmp LOPREL                 	; GET THE NEXT CANDIDATE.
ENDREL:
	ldx OPMASK                 	; WERE THERE ANY?
	bne FINREL                 	; YES, HANDLE AS SPECIAL OP.
	bcs QOP                    	; NOT AN OPERATOR.
	adc #GREATK-PLUSTK
	bcc QOP                    	; NOT AN OPERATOR.
	adc VALTYP                 	; [C]=1.
	+jeq CAT                   	; ONLY IF [A]=0 AND [VALTYP]=-1 (A STR).
	adc #$FF                   	; GET BACK ORIGINAL [A].
	sta INDEX1
	asl                        	; MULTIPLY BY 2.
	adc INDEX1                 	; BY THREE.
	tay                        	; SET UP FOR LATER.
QPREC:
	pla                        	; GET PREVIOUS PRECEDENCE.
	cmp OPTAB,y                	; IS OLD PRECEDENCE GREATER OR EQUAL?
	bcs QCHNUM                 	; YES, GO OPERATE.
	jsr CHKNUM                 	; CAN'T BE STRING HERE.
DOPREC:
	pha                        	; SAVE OLD PRECEDENCE.
NEGPRC:
	jsr DOPRE1                 	; SET A RETURN ADDRESS FOR OP.
	pla                        	; PULL OFF PREVIOUS PRECEDENCE.
	ldy OPPTR                  	; GET POINTER TO OP.
	bpl QPREC1                 	; THAT'S A REAL OPERATOR.
	tax                        	; DONE ?
	beq QOPGO                  	; DONE !
	bne PULSTK
FINREL:
	lsr VALTYP                 	; GET VALUE TYPE INTO "C".
	txa
	rol                        	; PUT VALTYP INTO LOW ORDER BIT OF MASK.
	ldx TXTPTR                 	; DECREMENT TEXT POINTER.
	bne FINRE2
	dec TXTPTR+1
FINRE2:
	dec TXTPTR
	ldy #PTDORL-OPTAB          	; MAKE [YREG] POINT AT OPERATOR ENTRY.
	sta OPMASK                 	; SAVE THE OPERATION MASK.
	bne QPREC                  	; SAVE IT ALL. BR ALWAYS.
	; NOTE B7(VALTYP)=0 SO CHKNUM CALL IS OK.
QPREC1:
	cmp OPTAB,y                	; LAST PRECEDENCE IS GREATER?
	bcs PULSTK                 	; YES, GO OPERATE.
	bcc DOPREC                 	; NO SAVE ARGUMENT AND GET OTHER OPERAND.
DOPRE1:
	lda OPTAB+2,y
	pha                        	; DISP ADDR GOES ONTO STACK.
	lda OPTAB+1,y
	pha
	jsr PUSHF1                 	; SAVE FAC ON STACK UNPACKED.
	lda OPMASK                 	; [ACCA] MAY BE MASK FOR REL.
	jmp LPOPER
SNERR5:
	jmp SNERR                  	; GO TO AN ERROR.
PUSHF1:
	lda FAC1_sign
	ldx OPTAB,y                	; GET HIGH PRECEDENCE.
PUSHF:
	tay                        	; GET POINTER INTO STACK.
	pla
	sta INDEX1
	inc INDEX1
	pla
	sta INDEX1+1
	tya
	; STORE FAC ON STACK UNPACKED.
	pha                        	; START WITH sgn_FAC1_A SET UP.
FORPSH:
	jsr round_FAC1                  	; PUT ROUNDED FAC ON STACK.
	lda FAC1_mantissa+3                  	; ENTRY POINT TO SKIP STORING sgn_FAC1_A.
	pha
	lda FAC1_mantissa+2
	pha
	lda FAC1_mantissa+1
	pha
	lda FAC1_mantissa+0
	pha
	lda FAC1_exponent
	pha
	jmp (INDEX1)               	; RETURN.
QOP:
	ldy #255
	pla                        	; GET HIGH PRECEDENCE OF LAST OP.
QOPGO:
	beq QOPRTS                 	; DONE !
QCHNUM:
	cmp #100                   	; RELATIONAL OPERATOR?
	beq UNPSTK                 	; YES, DON'T CHECK OPERAND.
	jsr CHKNUM                 	; MUST BE NUMBER.
UNPSTK:
	sty OPPTR                  	; SAVE OPERATOR'S POINTER FOR NEXT TIME.
PULSTK:
	pla                        	; GET MASK FOR REL OP IF IT IS ONE.
	lsr                        	; SETUP [C] FOR DOREL'S "CHKVAL".
	sta DOMASK                 	; SAVE FOR "DOCMP".
	pla                        	; UNPACK STACK INTO ARG.
	sta FAC2_exponent
	pla
	sta FAC2_mantissa+0
	pla
	sta FAC2_mantissa+1
	pla
	sta FAC2_mantissa+2
	pla
	sta FAC2_mantissa+3
	pla
	sta FAC2_sign
	eor FAC1_sign                 	; GET PROBABLE RESULT sgn_FAC1_A.
	sta ARISGN                 	; ARITHMETIC sgn_FAC1_A. USED BY
	; ADD, SUB, MULT, DIV.
QOPRTS:
	lda FAC1_exponent                 	; GET IT AND SET CODES.
UNPRTS:
	rts                        	; RETURN.
EVAL:
	jmp (IEVAL)
EVALV:
	lda #0                     	; ASSUME VALUE WILL BE NUMERIC.
	sta VALTYP
EVAL0:
	jsr CHRGET                 	; GET A CHARACTER.
	bcs EVAL2
EVAL1:
	jmp FIN                    	; IT IS A NUMBER.
EVAL2:
	jsr ISLETC                 	; VARIABLE NAME?
	bcc @1                  	; YES.
	jmp ISVAR
@1:
	cmp #PI
	bne QDOT
	lda #<const_PI
	ldy #>const_PI
	jsr mov_MEM_FAC1                  	; PUT VALUE IN FOR PI.
	jmp CHRGET
