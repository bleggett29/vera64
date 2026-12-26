;; #LAYOUT# STD *       #TAKE
;; #LAYOUT# *   *       #IGNORE

; A program runs without KERNAL messages. Returns flags for the character after RUN.

RUNMSG:
	lda #0
	jsr JSETMSG
	jmp CHRGOT
