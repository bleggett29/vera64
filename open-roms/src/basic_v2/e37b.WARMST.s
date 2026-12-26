;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Warm start - the KERNAL comes here after STOP + RESTORE or a BRK instruction

WARMST:
	jsr JCLRCHN
	ldx #0                             ; $E37E - some tape loaders (Novaload) come back here
	stx CHANNL
	cli
	jsr STKINI
TOREADY:
	ldx #$80
	jmp (IERROR)
ERRDEF:                                ; default target of IERROR
	txa
	bpl @1
	jmp READY
@1:
	jmp ERRPRT
