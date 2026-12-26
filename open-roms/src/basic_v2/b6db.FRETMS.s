;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FRETMS:
	cpy LASTPT+1               	; LAST ENTRY TO TEMP?
	bne FRERTS
	cmp LASTPT
	bne FRERTS
	sta TEMPPT
	sbc #STRSIZ                	; POINT TO LAST ONE.
	sta LASTPT                 	; UPDATE TEMP PNTR.
	ldy #0                     	; ALSO CLEARS ZFLG SO WE DO REST OF FRETMP.
FRERTS:
	rts                        	; ALL DONE.
	; CHR$(#) CREATES A STRING WHICH CONTAINS AS ITS ONLY
	; CHARACTER THE ASCII EQUIVALENT OF THE INTEGER ARGUMENT (#)
	; WHICH MUST BE .LT. 255.
