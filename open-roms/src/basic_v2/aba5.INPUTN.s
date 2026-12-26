;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

INPUTN:
	jsr GETBYT                 	; GET CHANNEL NUMBER.
	lda #44                    	; A COMMA?
	jsr SYNCHR
	stx CHANNL
	jsr SETIN
	jsr NOTQTI                 	; DO INPUT TO VARIABLES.
IODONE:
	lda CHANNL                 	; RELEASE CHANNEL.
IORELE:
	jsr JCLRCHN
	ldx #0                     	; RESET CHANNEL TO TERMINAL.
	stx CHANNL
	rts
