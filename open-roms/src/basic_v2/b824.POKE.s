;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

POKE:
	jsr GETNUM
	txa
	ldy #0
	sta (POKER),y              	; STORE VALUE AWAY.
	rts                        	; SCANNED  EVERYTHING.
	; THE WAIT LOCATION,MASK1,MASK2 STATEMENT WAITS UNTIL THE CONTENTS
	; OF LOCATION IS NONZERO WHEN XORED WITH MASK2
	; AND THEN ANDED WITH MASK1. IF MASK2 IS NOT PRESENT, IT
	; IS ASSUMED TO BE ZERO.
