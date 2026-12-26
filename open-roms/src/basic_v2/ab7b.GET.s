;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GET:
	jsr ERRDIR                 	; DIRECT IS NOT OK.
	cmp #$23                   	; SEE IF "GET#".
	bne GETTTY                 	; NO, JUST GET TTY INPUT.
	jsr CHRGET                 	; MOVE UP TO NEXT BYTE.
	jsr GETBYT                 	; GET CHANNEL INTO X
	lda #44                    	; COMMA?
	jsr SYNCHR
	stx CHANNL
	jsr SETIN
GETTTY:
	ldx #<BUF+1                	; POINT TO 0.
	ldy #>BUF+1
	lda #0                     	; TO STUFF AND TO POINT.
	sta BUF+1
	; ZERO IT.
	lda #64                    	; TURN ON V-BIT.
	jsr INPCO1                 	; DO THE GET.
	ldx CHANNL
	bne IORELE                 	; RELEASE.
	rts
