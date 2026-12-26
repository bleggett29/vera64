;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; LOAD in a program - run the new one, keep the variables

LDPROG:
	jsr STXTPT
	jsr LNKPRG
	jmp FLOAD
