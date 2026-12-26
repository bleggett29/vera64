;; #LAYOUT# STD *        #TAKE
;; #LAYOUT# *   KERNAL_0 #TAKE
;; #LAYOUT# *   *        #IGNORE

;
; IEC part of the CLOSE routine
; 


!ifdef CONFIG_IEC {


; .Y contains LAT/FAT/SAT table index, it should stay this way

close_iec:

	; Make sure no byte is awaiting

	jsr iec_tx_flush

	; Without a secondary address there is no channel to close

	lda SAT, y
	bmi close_iec_end

	; Send LISTEN + CLOSE + UNLISTEN

	+phy_trash_a
	lda FAT, y
	jsr LISTEN
	+ply_trash_a
	bcs close_iec_end                  ; device is gone - remove the file from the table nevertheless

	+phy_trash_a
	lda SAT, y
	jsr iec_cmd_close
	jsr UNLSN
	+ply_trash_a

close_iec_end:

	jmp close_remove_from_table

} ; CONFIG_IEC
