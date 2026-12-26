;; #LAYOUT# STD *        #TAKE
;; #LAYOUT# *   KERNAL_0 #TAKE
;; #LAYOUT# *   *        #IGNORE

;
; CHROUT, but always to the screen - for the screen editor. What is typed has to be visible
; even if the output goes to a file (BASIC command CMD).
;
; Preserves .X only
;


chrout_screen_always:

	tay
	lda DFLTO
	pha
	lda #$03
	sta DFLTO
	tya
	jsr CHROUT
	pla
	sta DFLTO
	rts
