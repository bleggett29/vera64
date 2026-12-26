;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

STROUT:
	jsr STRLIT                 	; GET A STRING LITERAL.
	; PRINT THE STRING WHOSE DESCRIPTOR IS POINTED TO BY FAC1_mantissa+2.
STRPRT:
	jsr FREFAC                 	; RETURN TEMP POINTER.
	tax                        	; PUT COUNT INTO COUNTER.
	ldy #0
	inx                        	; MOVE ONE AHEAD.
STRPR2:
	dex
	beq PRTRTS                 	; ALL DONE.
	lda (INDEX),y              	; PNTR TO ACT STRNG SET BY FREFAC.
	jsr OUTDO
	iny
	cmp #13
	bne STRPR2
	jsr CRFIN                  	; TYPE REST OF CARRIAGE RETURN.
	jmp STRPR2                 	; AND ON AND ON.
	; OUTDO OUTPUTS THE CHARACTER IN ACCA, USING CNTWFL
	; (SUPPRESS OR NOT), TRMPOS (PRINT HEAD POSITION),
	; TIMING, ETCQ. NO REGISTERS ARE CHANGED.
OUTSPC:
	lda CHANNL
	beq CRTSKP
	lda #$20
	+SKIP2
CRTSKP:
	lda #29                    	; COMMODORE'S SKIP CHARACTER.
	+SKIP2
OUTQST:
	lda #$3F
OUTDO:
	; RESTORE THE A REGISTER
	; PRESERVE Y.
	; TURN ON B7 FOR APPLE.
OUTLOC:
	jsr OUTCH                  	; OUTPUT THE CHARACTER.
	; GET Y BACK.
	; GET [A] BACK FROM APPLE.
	; CALL SIMULATOR OUTPUT ROUTINE
OUTRTS:
	and #255                   	; SET Z=0.
GETRTS:
	rts

;;; INPUT AND READ CODE.

	; HERE WHEN THE DATA THAT WAS TYPED IN OR IN "DATA" STATEMENTS
	; IS IMPROPERLY FORMATTED. FOR "INPUT" WE START AGAIN.
	; FOR "READ" WE GIVE A SYNTAX ERROR AT THE DATA LINE.
