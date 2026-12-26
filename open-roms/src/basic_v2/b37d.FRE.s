;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; This file is under the MIT license, it contains code released by Microsoft Corporation.
; See LICENSE for more information.

FRE:
	lda VALTYP
	beq NOFREF
	jsr FREFAC
NOFREF:
	jsr GARBA2
	sec
	lda FRETOP                 	; WE WANT
	sbc STREND                 	; [FRETOP]-[STREND].
	tay
	lda FRETOP+1
	sbc STREND+1
