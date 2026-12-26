;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

GOSUB:
	lda #3
	jsr GETSTK                 	; MAKE SURE THERE IS ROOM.
	lda TXTPTR+1               	; PUSH ON THE TEXT POINTER.
	pha
	lda TXTPTR
	pha
	lda CURLIN+1               	; PUSH ON THE CURRENT LINE NUMBER.
	pha
	lda CURLIN
	pha
	lda #GOSUTK
	pha                        	; PUSH ON A GOSUB TOKEN.
RUNC2:
	jsr CHRGOT                 	; GET CHARACTER AND SET CODES FOR LINGET.
	jsr GOTO                   	; USE RTS SCHEME TO "NEWSTT".
	jmp NEWSTT
