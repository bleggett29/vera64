;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

MID:
	lda #255                   	; DEFAULT.
	sta FAC1_mantissa+3                  	; SAVE FOR LATER COMPARE.
	jsr CHRGOT                 	; GET CURRENT CHARACTER.
	cmp #41                    	; IS IT A RIGHT PAREN )?
	beq MID2                   	; NO THIRD PARAM.
	jsr CHKCOM                 	; MUST HAVE COMMA.
	jsr GETBYT                 	; GET THE LENGTH INTO "FAC1_mantissa+3".
MID2:
	jsr PREAM                  	; CHECK IT OUT.
	beq GOFUC                  	; THERE IS NO POSTION 0
	dex                        	; COMPUTE OFFSET.
	txa
	pha                        	; PRSERVE AWHILE.
	clc
	ldx #0
	sbc (DSCPNT),y             	; GET LENGTH OF WHAT'S LEFT.
	bcs RLEFT2                 	; GIVE NULL STRING.
	eor #255                   	; IN SUB C WAS 0 SO JUST COMPLEMENT.
	cmp FAC1_mantissa+3                  	; GREATER THAN WHAT'S DESIRED?
	bcc RLEFT3                 	; NO, COPY THAT MUCH.
	lda FAC1_mantissa+3                  	; GET LENGTH OF WHAT'S DESIRED.
	bcs RLEFT3                 	; COPY IT.
	; USED BY RIGHT$, LEFT$, MID$ FOR PARAMETER CHECKING AND SETUP.
