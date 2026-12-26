;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

NEXT:
	bne GETFOR
	ldy #0                     	; WITHOUT ARG CALL "FNDFOR" WITH
	beq STXFOR                 	; [FORPNT]=0.
GETFOR:
	jsr PTRGET                 	; GET A POINTER TO LOOP VARIABLE
STXFOR:
	sta FORPNT                 	; INTO "FORPNT".
	sty FORPNT+1
	jsr FNDFOR                 	; FIND THE MATCHING ENTRY IF ANY.
	beq HAVFOR
	ldx #B_ERR_NEXT_WITHOUT_FOR                 	; "NEXT WITHOUT FOR".
ERRGO5:
	jmp ERROR
HAVFOR:
	txs                        	; SETUP STACK. CHOP FIRST.
	txa
	clc
	adc #4                     	; POINT TO INCREMENT
	pha                        	; SAVE THIS POINTER TO RESTORE TO [A]
	adc #5+ADDPRC              	; POINT TO UPPER LIMIT
	sta INDEX2                 	; SAVE AS INDEX
	pla                        	; RESTORE POINTER TO INCREMENT
	ldy #1                     	; SET HI ADDR OF THING TO MOVE.
	jsr mov_MEM_FAC1                  	; GET QUANTITY INTO THE FAC.
	tsx
	lda 257+7+ADDPRC,x         	; SET sgn_FAC1_A CORRECTLY.
	sta FAC1_sign
	lda FORPNT
	ldy FORPNT+1
	jsr add_MEM_FAC1                   	; ADD INC TO LOOP VARIABLE.
	jsr mov_r_FAC1_VAR                  	; PACK THE FAC INTO MEMORY.
	ldy #1
	jsr FCOMPN                 	; COMPARE FAC WITH UPPER VALUE.
	tsx
	sec
	sbc 257+7+ADDPRC,x         	; SUBTRACT sgn_FAC1_A OF INC FROM sgn_FAC1_A OF
	; OF (CURRENT VALUE-FINAL VALUE).
	beq LOOPDN                 	; IF sgn_FAC1_A (FINAL-CURRENT)-sgn_FAC1_A STEP=0
	; THEN LOOP IS DONE.
	lda 2*ADDPRC+12+257,x
	sta CURLIN                 	; STORE LINE NUMBER OF "FOR" STATEMENT.
	lda 257+13+(2*ADDPRC),x
	sta CURLIN+1
	lda 2*ADDPRC+15+257,x
	sta TXTPTR                 	; STORE TEXT PNTR INTO "FOR" STATEMENT.
	lda 2*ADDPRC+14+257,x
	sta TXTPTR+1
NEWSGO:
	jmp NEWSTT                 	; PROCESS NEXT STATEMENT.
LOOPDN:
	txa
	adc #2*ADDPRC+15           	; ADDS 16 WITH CARRY.
	tax
	txs                        	; NEW STACK PNTR.
	jsr CHRGOT
	cmp #44                    	; COMMA AT END?
	bne NEWSGO
	jsr CHRGET
	jsr GETFOR                 	; DO NEXT BUT DON'T ALLOW BLANK VARIABLE
	; PNTR. [VARPNT] IS THE STK PNTR WHICH
	; NEVER MATCHES ANY POINTER.
	; JSR TO PUT ON DUMMY NEWSTT ADDR.

;;; FORMULA EVALUATION CODE.

	; THESE ROUTINES CHECK FOR CERTAIN "VALTYP".
	; [C] IS NOT PRESERVED.
