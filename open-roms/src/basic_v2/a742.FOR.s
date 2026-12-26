;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FOR:
	lda #128                   	; DON'T RECOGNIZE
	sta SUBFLG                 	; SUBSCRIPTED VARIABLES.
	jsr LET                    	; READ THE VARIABLE AND ASSIGN IT
	; THE CORRECT INITIAL VALUE AND STORE
	; A POINTER TO THE VARIABLE IN VARPNT.
	jsr FNDFOR                 	; PNTR IS IN VARPNT, AND FORPNT.
	bne NOTOL                  	; IF NO MATCH, DON'T ELIMINATE ANYTHING.
	txa                        	; MAKE IT ARITHMETICAL.
	adc #FORSIZ-3              	; ELIMINATE ALMOST ALL.
	tax                        	; NOTE C=1, THEN PLA, PLA.
	txs                        	; MANIFEST.
NOTOL:
	pla                        	; GET RID OF NEWSTT RETURN ADDRESS
	pla                        	; IN CASE THIS IS A TOTALLY NEW ENTRY.
	lda #8+ADDPRC
	jsr GETSTK                 	; MAKE SURE 16 BYTES ARE AVAILABLE.
	jsr DATAN                  	; GET A COUNT IN [Y] OF THE NUMBER OF
	; CHACRACTERS LEFT IN THE "FOR" STATEMENT
	; [TXTPTR] IS UNAFFECTED.
	clc                        	; PREP TO ADD.
	tya                        	; SAVE IT FOR PUSHING.
	adc TXTPTR
	pha
	lda TXTPTR+1
	adc #0
	pha
	lda CURLIN+1               	; PUT LINE NUMBER ON STACK.
	pha
	lda CURLIN
	pha
	lda #TOTK                  	; "TO" IS NECESSARY.
	jsr SYNCHR
	jsr CHKNUM                 	; VALUE MUST BE A NUMBER.
	jsr FRMNUM                 	; GET UPPER VALUE INTO FAC.
	lda FAC1_sign                 	; PACK FAC.
	ora #127
	and FAC1_mantissa+0
	sta FAC1_mantissa+0                  	; SET PACKED sgn_FAC1_A BIT.
	lda #<LDFONE
	ldy #>LDFONE
	sta INDEX1
	sty INDEX1+1
	jmp FORPSH                 	; PUT FAC ONTO STACK, PACKED.
LDFONE:
	lda #<FONE                 	; PUT 1.0 INTO FAC.
	ldy #>FONE
	jsr mov_MEM_FAC1
	jsr CHRGOT
	cmp #STEPTK                	; A STEP IS GIVEN?
	bne ONEON                  	; NO. ASSUME 1.0.
	jsr CHRGET                 	; YES. ADVANCE POINTER.
	jsr FRMNUM                 	; READ THE STEP.
ONEON:
	jsr sgn_FAC1_A                   	; GET sgn_FAC1_A IN ACCA.
	jsr PUSHF                  	; PUSH FAC ONTO STACK (THRU A).
	lda FORPNT+1               	; PUT PNTR TO VARIABLE ON STACK.
	pha
	lda FORPNT
	pha
NXTCON:
	lda #FORTK                 	; PUT A FORTK ONTO STACK.
	pha
	; BNEA	NEWSTT		;SIMULATE BNE TO NEWSTT. JUST FALL IN.

;;; NEW STATEMENT FETCHER.

	; BACK HERE FOR NEW STATEMENT. CHARACTER POINTED TO BY TXTPTR
	; IS ":" OR END-OF-LINE. THE ADDRESS OF THIS LOC IS LEFT
	; ON THE STACK WHEN A STATEMENT IS EXECUTED SO THAT
	; IT CAN MERELY DO A RTS WHEN IT IS DONE.
