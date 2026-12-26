;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

INPUT:
	cmp #34                    	; A QUOTE?
	bne NOTQTI                 	; NO MESSAGE.
	jsr STRTXT                 	; LITERALIZE THE STRING IN TEXT
	lda #59                    	; MUST END WITH SEMICOLON.
	jsr SYNCHR
	jsr STRPRT                 	; PRINT IT OUT.
NOTQTI:
	jsr ERRDIR                 	; USE COMMON ROUTINE SINCE DEF DIRECT
	lda #44                    	; GET COMMA.
	sta BUF-1
	; IS ALSO ILLEGAL.
GETAGN:
	jsr QINLIN                 	; TYPE "?" AND INPUT A LINE OF TEXT.
	lda CHANNL
	beq BUFFUL
	jsr JREADST                 	; GET STATUS BYTE.
	and #2
	beq BUFFUL                 	; A-OK.
	jsr IODONE                 	; BAD. CLOSE CHANNEL.
	jmp DATA                   	; SKIP REST OF INPUT.
BUFFUL:
	lda BUF                    	; ANYTHING INPUT?
	bne INPCON                 	; YES, CONTINUE.
	lda CHANNL                 	; BLANK LINE MEANS GET ANOTHER.
	bne GETAGN                 	; IF NOT TERMINAL.
	jsr DATAN                  	; EMPTY LINE. LEAVE THE VARIABLES ALONE.
	jmp ADDON
QINLIN:
	lda CHANNL
	bne GINLIN
	jsr OUTQST
	jsr OUTSPC
GINLIN:
	jmp INLIN
