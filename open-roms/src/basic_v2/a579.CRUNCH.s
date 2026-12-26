;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

CRUNCH:
	jmp (ICRNCH)
CRNCH1:
	ldx TXTPTR                 	; SET SOURCE POINTER.
	ldy #4                     	; SET DESTINATION OFFSET.
	sty DORES                  	; ALLOW CRUNCHING.
KLOOP:
	lda BUFOFS,x
	bpl CMPSPC                 	; GO LOOK AT SPACES.
	cmp #PI                    	; PI??
	beq STUFFH                 	; GO SAVE IT.
	inx                        	; SKIP NO PRINTING.
	bne KLOOP                  	; ALWAYS GOES.
CMPSPC:
	cmp #$20                   	; IS IT A SPACE TO SAVE?
	beq STUFFH                 	; YES, GO SAVE IT.
	sta ENDCHR                 	; IF IT'S A QUOTE, THIS WILL
	; STOP LOOP WHEN OTHER QUOTE APPEARS.
	cmp #34                    	; QUOTE sgn_FAC1_A?
	beq STRNG                  	; YES, DO SPECIAL STRING HANDLING.
	bit DORES                  	; TEST FLAG.
	bvs STUFFH                 	; NO CRUNCH, JUST STORE.
	cmp #$3F                   	; A QMARK?
	bne KLOOP1
	lda #PRINTK                	; YES, STUFF A "PRINT" TOKEN.
	bne STUFFH                 	; ALWAYS GO TO STUFFH.
KLOOP1:
	cmp #$30                   	; SKIP NUMERICS.
	bcc MUSTCR
	cmp #60                    	; ":" AND ";" ARE ENTERED STRAIGHTAWAY.
	bcc STUFFH
MUSTCR:
	sty BUFPTR                 	; SAVE BUFFER POINTER.
	ldy #0                     	; LOAD RESLST POINTER.
	sty COUNT                  	; ALSO CLEAR COUNT.
	dey
	stx TXTPTR                 	; SAVE TEXT POINTER FOR LATER USE.
	dex
RESER:
	iny
RESPUL:
	inx
RESCON:
	lda BUFOFS,x
	sec                        	; PREPARE TO SUBSTARCT.
	sbc RESLST,y               	; CHARACTERS EQUAL?
	beq RESER                  	; YES, CONTINUE SEARCH.
	cmp #128                   	; NO BUT MAYBE THE END IS HERE.
	bne NTHIS                  	; NO, TRULY UNEQUAL.
	ora COUNT
GETBPT:
	ldy BUFPTR                 	; GET BUFFER PNTR.
STUFFH:
	inx
	iny
	sta BUF-5,y
	lda BUF-5,y
	beq CRDONE                 	; NULL IMPLIES END OF LINE.
	sec                        	; PREPARE TO SUBSTARCT.
	sbc #$3A                   	; IS IT A ":"?
	beq COLIS                  	; YES, ALLOW CRUNCHING AGAIN.
	cmp #DATATK-$3A            	; IS IT A DATATK?
	bne NODATT                 	; NO, SEE IF IT IS REM TOKEN.
COLIS:
	sta DORES                  	; SETUP FLAG.
NODATT:
	sec                        	; PREP TO SBCQ
	sbc #REMTK-$3A             	; REM ONLY STOPS ON NULL.
	bne KLOOP                  	; NO, CONTINUE CRUNCHING.
	sta ENDCHR                 	; REM STOPS ONLY ON NULL, NOT : OR ".
STR1:
	lda BUFOFS,x
	beq STUFFH                 	; YES, END OF LINE, SO DONE.
	cmp ENDCHR                 	; END OF GOBBLE?
	beq STUFFH                 	; YES, DONE WITH STRING.
STRNG:
	iny                        	; INCREMENT BUFFER POINTER.
	sta BUF-5,y
	inx
	bne STR1                   	; PROCESS NEXT CHARACTER.
NTHIS:
	ldx TXTPTR                 	; RESTORE TEXT POINTER.
	inc COUNT                  	; INCREMENT RES WORD COUNT.
NTHIS1:
	iny
	lda RESLST-1,y             	; GET RES CHARACTER.
	bpl NTHIS1                 	; END OF ENTRY?
	lda RESLST,y               	; YES. IS IT THE END?
	bne RESCON                 	; NO, TRY THE NEXT WORD.
	lda BUFOFS,x               	; YES, END OF TABLE. GET 1ST CHR.
	bpl GETBPT                 	; STORE IT AWAY (ALWAYS BRANCHES).
CRDONE:
	sta BUF-3,y                	; SO THAT IF THIS IS A DIR STATEMENT
	; ITS END WILL LOOK LIKE END OF PROGRAM.
	dec TXTPTR+1
	lda #<(BUF-1)           	; MAKE TXTPTR POINT TO
	sta TXTPTR                 	; CRUNCHED LINE.
LISTRT:
	rts                        	; RETURN TO CALLER.
	; FNDLIN SEARCHES THE PROGRAM TEXT FOR THE LINE
	; WHOSE NUMBER IS PASSED IN "LINNUM".
	; THERE ARE TWO POSSIBLE RETURNS:
	; 1) CARRY SET.
	; LOWTR POINTS TO THE LINK FIELD IN THE LINE
	; WHICH IS THE ONE SEARCHED FOR.
	; 2) CARRY NOT SET.
	; LINE NOT FOUND. [LOWTR] POINTS TO THE LINE IN THE
	; PROGRAM GREATER THAN THE ONE SOUGHT AFTER.
