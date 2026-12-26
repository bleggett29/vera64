;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

PUTNEW:
	ldx TEMPPT                 	; POINTER TO FIRST FREE TEMP.
	cpx #TEMPST+STRSIZ*NUMTMP
	bne PUTNW1
	ldx #B_ERR_FORMULA_TOO_COMPLEX                 	; STRING TEMPORARY ERROR.
ERRGO2:
	jmp ERROR                  	; GO TELL HIM.
PUTNW1:
	lda DSCTMP
	sta 0,x
	lda DSCTMP+1
	sta 1,x
	lda DSCTMP+2
	sta 2,x
	ldy #0
	stx FAC1_mantissa+2
	sty FAC1_mantissa+3
	sty FACOV
	dey
	sty VALTYP                 	; TYPE IS "STRING".
	stx LASTPT                 	; SET POINTER TO LAST-USED TEMP.
	inx
	inx
	inx                        	; POINT FURTHER.
	stx TEMPPT                 	; SAVE POINTER TO NEXT TEMP IF ANY.
	rts                        	; ALL DONE.
	; GETSPA - GET SPACE FOR CHARACTER STRING.
	; MAY FORCE GARBAGE COLLECTION.
	; # OF CHARACTERS (BYTES) IN ACCA.
	; RETURNS WITH POINTER IN [Y,X]. OTHERWISE (IF CAN'T GET
	; SPACE) BLOWS OFF TO "OUT OF STRING SPACE" TYPE ERROR.
	; ALSO PRESERVES [ACCA] AND SETS [FRESPC]=[Y,X]=PNTR AT SPACE.
