;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

; Changes for the C64 (vectors, KERNAL calls) were written for the Open ROMs project.

ASC:
	jsr LEN1
	beq GOFUC                  	; NULL STRING, BAD ARG.
	ldy #0
	lda (INDEX1),y             	; GET CHARACTER.

	; FALLTROUGH to convert_u8_A_to_FAC1
