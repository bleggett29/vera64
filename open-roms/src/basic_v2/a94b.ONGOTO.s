;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

ONGOTO:
	jsr GETBYT                 	; GET VALUE IN FAC1_mantissa+3.
	pha                        	; SAVE FOR LATER.
	cmp #GOSUTK                	; AN "ON ... GOSUB" PERHAPS?
	beq ONGLOP                 	; YES.
SNERR3:
	cmp #GOTOTK                	; MUST BE "GOTOTK".
	bne SNERR2
ONGLOP:
	dec FAC1_mantissa+3
	bne ONGLP1                 	; SKIP ANOTHER LINE NUMBER.
	pla                        	; GET DISPATCH CHARACTER.
	jmp GONE2
ONGLP1:
	jsr CHRGET                 	; ADVANCE AND SET CODES.
	jsr LINGET
	cmp #44                    	; IS IT A COMMA?
	beq ONGLOP
	pla                        	; REMOVE STACK ENTRY (TOKEN).
ONGRTS:
	rts                        	; EITHER END-OF-LINE OR SYNTAX ERROR.

;;; LINGET -- READ A LINE NUMBER INTO LINNUM

	; "LINGET" READS A LINE NUMBER FROM THE CURRENT TEXT POSITION.
	; LINE NUMBERS RANGE FROM 0 TO 64000-1.
	; THE ANSWER IS RETURNED IN "LINNUM".
	; "TXTPTR" IS UPDATED TO POINT TO THE TERMINATING CHARCTER
	; AND [A] = THE TERMINATING CHARACTER WITH CONDITION
	; CODES SET UP TO REFLECT ITS VALUE.
