;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GOFUC:
	jmp FCERR                  	; YES.
GTBYTC:
	jsr CHRGET
GETBYT:
	jsr FRMNUM                 	; READ FORMULA INTO FAC.
CONINT:
	jsr POSINT                 	; CONVERT THE FAC TO A SINGLE BYTE INT.
	ldx FAC1_mantissa+2
	bne GOFUC                  	; RESULT MUST BE .LE. 255.
	ldx FAC1_mantissa+3
CHRGO2:
	jmp CHRGOT                 	; SET CONDITION CODES ON TERMINATOR.
	; THE "VAL" FUNCTION TAKES A STRING AND TURNS IT INTO
	; A NUMBER BY INTERPRETING THE ASCII DIGITS ETCQ
	; EXCEPT FOR THE PROBLEM THAT A TERMINATOR MUST BE SUPPLIED
	; BY REPLACING THE CHARACTER BEYOND THE STRING, VAL IS MERELY
	; A CALL TO FLOATING POINT INPUT ("FIN").
