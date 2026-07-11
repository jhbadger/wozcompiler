; Sound runtime for wozc-compiled programs.
;
; Exposes beep(freq, duration) to .woz code (registered as a builtin in
; compiler/src/codegen.rs). Always linked into every compiled program.
;
; The Apple II speaker is a soft switch at $C030: any access (read or
; write) toggles it. There's no tone generator hardware -- a tone is
; produced by toggling it repeatedly with a fixed delay between toggles,
; via a busy-wait loop.
;
; `freq` is a delay-loop tuning value, not a literal Hz figure: SMALLER
; freq means a SHORTER delay between toggles, which means a HIGHER pitch
; -- the relationship is inverted from what the name suggests. Getting an
; exact Hz value would require precisely accounting for cycle counts
; including the JSR/loop overhead, which varies enough not to be worth
; the complexity here; this trades precision for a simple, adjustable
; tone. `duration` is how many toggles to perform (not a time unit) --
; larger duration means both a longer sound AND, combined with a small
; freq, a higher perceived pitch stability.
;
; Both parameters are `byte` (1-255 usable; 0 wraps to 256 per the usual
; 8-bit counted-loop idiom -- see the dex/dec ordering below).

.setcpu "6502"

.export beep
.export beep_freq, beep_duration

.segment "CODE"

.proc beep
beep_loop:
    lda $C030
    ldx beep_freq
beep_delay:
    dex
    bne beep_delay
    dec beep_duration
    bne beep_loop
    rts
.endproc

.segment "BSS"
beep_freq: .res 1
beep_duration: .res 1
