;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

READ:
	ldx DATPTR                 	; GET LAST DATA LOCATION.
	ldy DATPTR+1
	!byte $A9                  	; LDA IMMEDIATE, TAKES TYA AS A NONZERO VALUE.
	tya
	+SKIP2
INPCON:
	lda #0                     	; SET FLAG THAT THIS IS INPUT
INPCO1:
	sta INPFLG                 	; STORE THE FLAG.
	; IN THE PROCESSING OF DATA AND READ STATEMENTS:
	; ONE POINTER POINTS TO THE DATA (IE, THE NUMBERS BEING FETCHED)
	; AND ANOTHER POINTS TO THE LIST OF VARIABLES.
	; THE POINTER INTO THE DATA ALWAYS STARTS POINTING TO A
	; TERMINATOR -- A , : OR END-OF-LINE.
	; AT THIS POINT TXTPTR POINTS TO LIST OF VARIABLES AND
	; [Y,X] POINTS TO DATA OR INPUT LINE.
	stx INPPTR
	sty INPPTR+1
INLOOP:
	jsr PTRGET                 	; READ VARIABLE LIST.
	sta FORPNT                 	; SAVE POINTER FOR "LET" STRING STUFFING.
	sty FORPNT+1
	; RETURNS PNTR TOP VAR IN VARPNT.
	lda TXTPTR                 	; SAVE TEXT PNTR.
	ldy TXTPTR+1
	sta VARTXT
	sty VARTXT+1
	ldx INPPTR
	ldy INPPTR+1
	stx TXTPTR
	sty TXTPTR+1
	jsr CHRGOT                 	; GET IT AND SET Z IF TERM.
	bne DATBK1
	bit INPFLG
	bvc QDATA
	jsr CZGETL                 	; DON'T WANT INCHR. JUST ONE.
	sta BUF                    	; MAKE IT FIRST CHARACTER.
	ldx #<(BUF-1)              	; POINT JUST BEFORE IT.
	ldy #>(BUF-1)
	bne DATBK                  	; GO PROCESS.
QDATA:
	bmi DATLOP                 	; SEARCH FOR ANOTHER DATA STATEMENT.
	lda CHANNL
	bne GETNTH
	jsr OUTQST
GETNTH:
	jsr QINLIN                 	; GET ANOTHER LINE.
DATBK:
	stx TXTPTR                 	; SET FOR "CHRGET".
	sty TXTPTR+1
DATBK1:
	jsr CHRGET
	bit VALTYP                 	; GET VALUE TYPE.
	bpl NUMINS                 	; INPUT A NUMBER IF NUMERIC.
	bit INPFLG                 	; GET?
	bvc SETQUT                 	; NO, GO SET QUOTE.
	inx
	stx TXTPTR
	lda #0                     	; ZERO TERMINATORS.
	sta CHARAC
	beq RESETC
SETQUT:
	sta CHARAC                 	; ASSUME QUOTED STRING.
	cmp #34                    	; TERMINATORS OK?
	beq NOWGET                 	; YES.
	lda #$3A                   	; SET TERMINATORS TO ":" AND
	sta CHARAC
	lda #44                    	; COMMA.
RESETC:
	clc
NOWGET:
	sta ENDCHR
	lda TXTPTR
	ldy TXTPTR+1
	adc #0                     	; C IS SET PROPERLY ABOVE.
	bcc NOWGE1
	iny
NOWGE1:
	jsr STRLT2                 	; MAKE A STRING DESCRIPTOR FOR THE VALUE
	; AND COPY IF NECESSARY.
	jsr ST2TXT                 	; SET TEXT POINTER.
	jsr INPCOM                 	; DO ASSIGNMENT.
	jmp STRDN2
NUMINS:
	jsr FIN
	lda INTFLG                 	; SET CODES ON FLAG.
	jsr QINTGR                 	; GO DECIDE ON convert_A_to_FAC1.
STRDN2:
	jsr CHRGOT                 	; READ LAST CHARACTER.
	beq TRMOK                  	; ":" OR EOL IS OK.
	cmp #44                    	; A COMMA?
	+jne TRMNOK
TRMOK:
	lda TXTPTR
	ldy TXTPTR+1
	sta INPPTR                 	; SAVE FOR MORE READS.
	sty INPPTR+1
	lda VARTXT
	ldy VARTXT+1
	sta TXTPTR                 	; POINT TO VARIABLE LIST.
	sty TXTPTR+1
	jsr CHRGOT                 	; LOOK AT LAST VARIABLE LIST CHARACTER.
	beq VAREND                 	; THAT'S THE END OF THE LIST.
	jsr CHKCOM                 	; NOT END. CHECK FOR COMMA.
	jmp INLOOP
	; SUBROUTINE TO FIND DATA
	; THE SEARCH IS MADE BY USING THE EXECUTION CODE FOR DATA TO
	; SKIP OVER STATEMENTS. THE START WORD OF EACH STATEMENT
	; IS COMPARED WITH "DATATK". EACH NEW LINE NUMBER
	; IS STORED IN "DATLIN" SO THAT IF AN ERROR OCCURS
	; WHILE READING DATA THE ERROR MESSAGE CAN GIVE THE LINE
	; NUMBER OF THE ILL-FORMATTED DATA.
DATLOP:
	jsr DATAN                  	; SKIP SOME TEXT.
	iny
	tax                        	; END OF LINE?
	bne NOWLIN                 	; SHO AIN'T.
	ldx #B_ERR_OUT_OF_DATA                 	; YES = "NO DATA" ERROR.
	iny
	lda (TXTPTR),y
	beq ERRGO5
	iny
	lda (TXTPTR),y             	; GET HIGH BYTE OF LINE NUMBER.
	sta DATLIN
	iny
	lda (TXTPTR),y             	; GET LOW BYTE.
	iny
	sta DATLIN+1
NOWLIN:
	lda (TXTPTR),y             	; HOW IS IT?
	tax
	jsr ADDON                  	; ADD [Y] TO [TXTPTR].
	cpx #DATATK                	; IS IT A "DATA" STATEMENT.
	bne DATLOP                 	; NOT QUITE RIGHT. KEEP LOOKING.
	jmp DATBK1                 	; THIS IS THE ONE !
VAREND:
	lda INPPTR                 	; PUT AWAY A NEW DATA PNTR MAYBE.
	ldy INPPTR+1
	ldx INPFLG
	bpl VARY0
	jmp RESFIN
VARY0:
	ldy #0
	lda (INPPTR),y             	; LAST DATA CHR COULD HAVE BEEN
	; COMMA OR COLON BUT SHOULD BE NULL.
	beq INPRTS                 	; IT IS NULL.
	lda CHANNL                 	; IF NOT TERMINAL, NO TYPE.
	bne INPRTS
	lda #<EXIGNT
	ldy #>EXIGNT
	jmp STROUT                 	; TYPE "?EXTRA IGNORED"
INPRTS:
	rts                        	; DO NEXT STATEMENT.
