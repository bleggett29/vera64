;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

RUN:
	jsr RUNMSG
	bne @1
	jmp RUNC
@1:
	jsr CLEARC                         ; there is a line number
	jmp RUNC2
