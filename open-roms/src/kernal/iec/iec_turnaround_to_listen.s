;; #LAYOUT# STD *        #TAKE
;; #LAYOUT# *   KERNAL_0 #TAKE
;; #LAYOUT# *   *        #IGNORE

; According to http://www.zimmers.net/anonftp/pub/cbm/programming/serial-bus.pdf
; pages 7--8.
; See also https://www.pagetable.com/?p=1135, https://github.com/mist64/cbmbus_doc


!ifdef CONFIG_IEC {


iec_turnaround_to_listen:

	; Store .X and .Y on the stack - preserve them
	+phx_trash_a
	+phy_trash_a

	; Timing is critical here - execute on disabled IRQs
	php
	sei

!ifdef CONFIG_MB_M65 {
	; Ensure 1 Mhz mode and disabled badlines
	jsr m65_speed_iec
}

	; Pull DATA, release CLK and ATN (we are not sending commands)
	jsr iec_pull_data_release_atn_clk

	; Wait for clock line to be pulled by the drive. No timeout: the device has just answered
	; TALK, so it is there, and it may be busy for a while before it takes the bus over (a 1541
	; now and then needs more than the 3 ms that used to be allowed here)
@1:
	bit CIA2_PRA                       ; CLK IN is bit 6
	bvs @1

	; CLK is pulled by the device, OK
	plp
	jmp iec_return_success
}
