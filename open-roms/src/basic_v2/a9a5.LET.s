;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

LET:
	jsr PTRGET                 	; GET PNTR TO VARIABLE INTO "VARPNT".
	sta FORPNT                 	; PRESERVE POINTER.
	sty FORPNT+1
	lda #EQULTK                	; "=" IS NECESSARY.
	jsr SYNCHR
	lda INTFLG                 	; SAVE FOR LATER.
	pha
	lda VALTYP                 	; RETAIN THE VARIABLE'S VALUE TYPE.
	pha
	jsr FRMEVL                 	; GET VALUE OF FORMULA INTO "FAC".
	pla
	rol                        	; CARRY SET FOR STRING, OFF FOR
	; NUMERIC.
	jsr CHKVAL                 	; MAKE SURE "VALTYP" MATCHES CARRY.
	; AND SET ZERO FLAG FOR NUMERIC.
	bne COPSTR                 	; IF NUMERIC, COPY IT.
COPNUM:
	pla                        	; GET NUMBER TYPE.
QINTGR:
	bpl COPFLT                 	; STORE A FLTING NUMBER.
	jsr round_FAC1                  	; round_FAC1 INTEGER.
	jsr AYINT                  	; MAKE 2-BYTE NUMBER.
	ldy #0
	lda FAC1_mantissa+2                  	; GET HIGH.
	sta (FORPNT),y             	; STORE IT.
	iny
	lda FAC1_mantissa+3                  	; GET LOW.
	sta (FORPNT),y
	rts
COPFLT:
	jmp mov_r_FAC1_VAR                  	; PUT NUMBER @FORPNT.
COPSTR:
	pla                        	; IF STRING, NO INTFLG.
INPCOM:
	ldy FORPNT+1               	; TI$?
	cpy #>ZERO              	; ONLY TI$ CAN BE THIS ON ASSIG.
	bne GETSPT                 	; WAS NOT TI$.
	jsr FREFAC                 	; WE WONT NEEDIT.
	cmp #6                     	; LENGTH CORRECT?
	bne FCERR2
	ldy #0                     	; YES. DO SETUP.
	sty FAC1_exponent                 	; ZERO FAC TO START WITH.
	sty FAC1_sign
TIMELP:
	sty FBUFPT                 	; SAVE POSOTION.
	jsr TIMNUM                 	; GET A DIGIT.
	jsr mul10_FAC1                  	; WHOLE QTY BY 10.
	inc FBUFPT
	ldy FBUFPT
	jsr TIMNUM
	jsr mov_r_FAC1_FAC2
	tax                        	; IF NUM=0 THEN NO MULT.
	beq NOML6                  	; IF =0, GO TIT.
	inx                        	; MULT BY TWO.
	txa
	jsr FINML6                 	; ADD IN AND MULT BY 2 GIVES *6.
NOML6:
	ldy FBUFPT
	iny
	cpy #6                     	; DONE ALL SIX?
	bne TIMELP
	jsr mul10_FAC1                  	; ONE LAST TIME.
	jsr QINT                   	; SHIFT IT OVER TO THE RIGHT.
	lda FAC1_mantissa+3
	ldx FAC1_mantissa+2
	ldy FAC1_mantissa+1
	jmp JSETTIM
TIMNUM:
	lda (INDEX),y              	; INDEX SET UP BY FREFAC.
	jsr QNUM
	bcc GOTNUM
FCERR2:
	jmp FCERR                  	; MUST BE NUMERIC STRING.
GOTNUM:
	sbc #$30-1                 	; C IS OFF.
	jmp FINLOG                 	; ADD IN DIGIT TO FAC.
GETSPT:
	ldy #2                     	; GET PNTR TO DESCRIPTOR.
	lda (FAC1_mantissa+2),y
	cmp FRETOP+1               	; SEE IF IT POINTS INTO STRING SPACE.
	bcc DNTCPY                 	; IF [FRETOP],GT.[2&3,FAC1_mantissa+2], DON'T COPY.
	bne QVARIA                 	; IT IS LESS.
	dey
	lda (FAC1_mantissa+2),y
	cmp FRETOP                 	; COMPARE LOW ORDERS.
	bcc DNTCPY
QVARIA:
	ldy FAC1_mantissa+3
	cpy VARTAB+1               	; IF [VARTAB].GT.[FAC1_mantissa+2], DON'T COPY.
	bcc DNTCPY
	bne COPY                   	; IT IS LESS.
	lda FAC1_mantissa+2
	cmp VARTAB                 	; COMPARE LOW ORDERS.
	bcs COPY
DNTCPY:
	lda FAC1_mantissa+2
	ldy FAC1_mantissa+3
	jmp COPYZC
COPY:
	ldy #0
	lda (FAC1_mantissa+2),y
	jsr STRINI                 	; GET ROOM TO COPY STRING INTO.
	lda DSCPNT                 	; GET POINTER TO OLD DESCRIPTOR, SO
	ldy DSCPNT+1
	sta STRNG1                 	; MOVINS CAN FIND STRING.
	sty STRNG1+1
	jsr MOVINS                 	; COPY IT.
	lda #<DSCTMP               	; GET POINTER TO OLD DESCRIPTOR.
	ldy #>DSCTMP
COPYZC:
	sta DSCPNT                 	; REMEMBER POINTER TO DESCRIPTOR.
	sty DSCPNT+1
	jsr FRETMS                 	; FREE UP THE TEMPORARY WITHOUT
	; FREEING UP ANY STRING SPACE.
	ldy #0
	lda (DSCPNT),y
	sta (FORPNT),y
	iny                        	; POINT TO STRING PNTR.
	lda (DSCPNT),y
	sta (FORPNT),y
	iny
	lda (DSCPNT),y
	sta (FORPNT),y
	rts

;;; PRINT CODE.
