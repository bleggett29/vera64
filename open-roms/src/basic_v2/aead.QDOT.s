;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

QDOT:
	cmp #$2E                   	; LEADING CHARACTER OF CONSTANT?
	beq EVAL1
	cmp #MINUTK                	; NEGATION?
	beq DOMIN                  	; SHO IS.
	cmp #PLUSTK
	beq EVAL0
	cmp #34                    	; A QUOTE? A STRING?
	bne EVAL3
STRTXT:
	lda TXTPTR
	ldy TXTPTR+1
	adc #0                     	; TO INC, ADD C=1.
	bcc STRTX2
	iny
STRTX2:
	jsr STRLIT                 	; YES. GO PROCESS IT.
	jmp ST2TXT
EVAL3:
	cmp #NOTTK                 	; CHECK FOR "NOT" OPERATOR.
	bne EVAL4
	ldy #NOTTAB-OPTAB          	; "NOT" HAS PRECEDENCE 90.
	bne GONPRC                 	; GO DO ITS EVALUATION.
NOTOP:
	jsr AYINT                  	; INTEGERIZE.
	lda FAC1_mantissa+3                  	; GET THE ARGUMENT.
	eor #255
	tay
	lda FAC1_mantissa+2
	eor #255
	jmp GIVAYF                 	; convert_A_to_FAC1 [Y,A] AS RESULT IN FAC.
	; AND RETURN.
EVAL4:
	cmp #FNTK                  	; USER-DEFINED FUNCTION?
	+jeq FNDOER
	cmp #ONEFUN                	; A FUNCTION NAME?
	bcc PARCHK                 	; FUNCTIONS ARE THE HIGHEST NUMBERED
	jmp ISFUN                  	; CHARACTERS SO NO NEED TO CHECK
	; AN UPPER-BOUND.
PARCHK:
	jsr CHKOPN                 	; ONLY POSSIBILITY LEFT IS
	jsr FRMEVL                 	; A FORMULA IN PARENTHESIS.
	; RECURSIVELY EVALUATE THE FORMULA.
CHKCLS:
	lda #41                    	; CHECK FOR A RIGHT PARENTHESE
	+SKIP2
CHKOPN:
	lda #40
	+SKIP2
CHKCOM:
	lda #44
	; "SYNCHK" LOOKS AT THE CURRENT CHARACTER TO MAKE SURE IT
	; IS THE SPECIFIC THING LOADED INTO ACCA JUST BEFORE THE CALL TO
	; "SYNCHK". IF NOT, IT CALLS THE "SYNTAX ERROR" ROUTINE.
	; OTHERWISE IT GOBBLES THE NEXT CHAR AND RETURNS,
	; [A]=NEW CHAR AND TXTPTR IS ADVANCED BY "CHRGET".
SYNCHR:
	ldy #0
	cmp (TXTPTR),y             	; CHARACTERS EQUAL?
	bne SNERR
CHRGO5:
	jmp CHRGET
SNERR:
	ldx #B_ERR_SYNTAX                 	; "SYNTAX ERROR"
	jmp ERROR
DOMIN:
	ldy #NEGTAB-OPTAB          	; A PRECEDENCE BELOW "^".
GONPRC:
	pla                        	; GET RID OF RTS ADDR.
	pla
	jmp NEGPRC                 	; EVALUTE FOR NEGATION.
