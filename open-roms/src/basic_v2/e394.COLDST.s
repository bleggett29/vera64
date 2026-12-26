;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; Cold start. BASIC continues in the KERNAL chip, so first make sure that both come from the same
; build. Cartridges call INITV, INITCZ and INITMS by themselves.

basic_cold_start:
COLDST:
	jsr revision_check
	jsr INITV
	jsr INITCZ
	jmp COLD1
