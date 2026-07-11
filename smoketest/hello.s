; WozCompiler toolchain smoke test.
; Prints a message via the ROM character-out routine, then returns to DOS.
; Assembled with ca65, linked with ld65 to a flat binary loaded at $6000
; (safe user RAM under DOS 3.3, above the Applesoft/Integer BASIC areas
; and below DOS itself).

.setcpu "6502"

COUT = $FDED    ; ROM: print character in A (high bit must be set)

.segment "CODE"

start:
        ldx     #0
print_loop:
        lda     message,x
        beq     print_done
        ora     #$80            ; ROM COUT wants "normal" (high-bit-set) text
        jsr     COUT
        inx
        jmp     print_loop
print_done:
        lda     #$8D            ; carriage return, high bit set
        jsr     COUT
        rts                     ; BRUN returns here -> back to DOS

message:
        .byte   "WOZCOMPILER TOOLCHAIN OK", 0
