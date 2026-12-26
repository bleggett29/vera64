;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

ERRFIN:                                ; .A/.Y - text to end with, usually " ERROR"
	jsr STROUT
	ldy CURLIN+1
	iny
	beq READY                          ; direct mode has no line number
	jsr INPRT
READY:
	lda #<REDDY
	ldy #>REDDY
	jsr STROUT
	lda #$80                           ; direct mode - allow KERNAL messages
	jsr JSETMSG
MAIN:
	jmp (IMAIN)
