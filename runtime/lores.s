; Lo-res graphics runtime for wozc-compiled programs.
;
; Exposes gr(), color(c), plot(x,y), hlin(x1,x2,y), vlin(y1,y2,x) to .woz
; code (registered as builtins in compiler/src/codegen.rs, which emits
; JSR/param-store code against the labels exported here). Always linked
; into every compiled program alongside the codegen'd object file.
;
; Apple II lo-res graphics shares memory with text page 1 ($400-$7FF),
; using the classic non-contiguous per-row addressing (rows are NOT laid
; out linearly -- the 24 on-screen byte-rows are split into 3 groups of 8,
; each group's rows spaced $80 apart, groups spaced $28 apart). Each byte
; packs 2 vertically-stacked lo-res pixels as nibbles: low nibble = even
; (top) row of the pair, high nibble = odd (bottom) row.
;
; plot/store addressing uses self-modifying code (patching the operand
; bytes of `lda/sta $ffff,y`) rather than a zero-page pointer, since our
; static storage lives at $8000+, not zero page.

.setcpu "6502"

.export gr, color, plot, hlin, vlin, cls
.export plot_x, plot_y, color_c, hlin_x1, hlin_x2, hlin_y, vlin_x, vlin_y1, vlin_y2, cls_c

.segment "CODE"

; gr(): enable lo-res graphics, mixed mode (40x40 graphics + 4 text lines
; at the bottom), matching classic Applesoft GR.
.proc gr
    lda $C050   ; TXTCLR: graphics mode
    lda $C053   ; MIXSET: mixed mode
    lda $C056   ; LORES
    lda $C054   ; LOWSCR: display page 1
    rts
.endproc

; color(c): sets the current lo-res color (0-15) used by plot/hlin/vlin.
; Stores it pre-packed into both nibbles so plot can mask either half
; directly without recomputing.
.proc color
    lda color_c
    and #$0F
    sta wozc_lores_color
    asl a
    asl a
    asl a
    asl a
    ora wozc_lores_color
    sta wozc_lores_color
    rts
.endproc

; plot(x, y): plots the current color at lo-res coordinate (x 0-39, y 0-47).
.proc plot
    lda plot_y
    lsr a           ; byte_row = y / 2
    tax
    lda wozc_lores_row_lo,x
    sta plot_ld+1
    sta plot_st+1
    lda wozc_lores_row_hi,x
    sta plot_ld+2
    sta plot_st+2

    ldy plot_x
plot_ld:
    lda $ffff,y     ; self-modified operand -> existing screen byte
    sta wozc_lores_tmp0

    lda plot_y
    and #1
    beq plot_even

    ; odd row: replace the high nibble, keep the low nibble
    lda wozc_lores_color
    and #$F0
    sta wozc_lores_tmp1
    lda wozc_lores_tmp0
    and #$0F
    ora wozc_lores_tmp1
    jmp plot_store

plot_even:
    ; even row: replace the low nibble, keep the high nibble
    lda wozc_lores_color
    and #$0F
    sta wozc_lores_tmp1
    lda wozc_lores_tmp0
    and #$F0
    ora wozc_lores_tmp1

plot_store:
plot_st:
    sta $ffff,y     ; self-modified operand -> write back
    rts
.endproc

; hlin(x1, x2, y): horizontal line, inclusive, current color. Requires x1 <= x2.
.proc hlin
    lda hlin_y
    sta plot_y
    lda hlin_x1
    sta plot_x
hlin_loop:
    jsr plot
    lda plot_x
    cmp hlin_x2
    beq hlin_done
    inc plot_x
    jmp hlin_loop
hlin_done:
    rts
.endproc

; vlin(y1, y2, x): vertical line, inclusive, current color. Requires y1 <= y2.
.proc vlin
    lda vlin_x
    sta plot_x
    lda vlin_y1
    sta plot_y
vlin_loop:
    jsr plot
    lda plot_y
    cmp vlin_y2
    beq vlin_done
    inc plot_y
    jmp vlin_loop
vlin_done:
    rts
.endproc

; cls(c): fills the visible 40x40 graphics area (byte-rows 0-19, i.e.
; lo-res rows 0-39) with color c. Stops at byte-row 20 rather than 24:
; gr()'s mixed mode reserves the last 4 byte-rows as a text window, and
; that region is displayed as *text*, not pixels -- writing color bytes
; there shows up as garbage characters (e.g. color 0 renders as a
; reverse-video '@', since text code $00 is inverse '@'). Both nibbles of
; the fill byte are the same color, so this can overwrite whole bytes
; directly instead of going through plot's nibble-preserving merge.
.proc cls
    lda cls_c
    and #$0F
    sta wozc_lores_tmp0
    asl a
    asl a
    asl a
    asl a
    ora wozc_lores_tmp0
    sta wozc_lores_fill

    ldx #0
cls_row_loop:
    lda wozc_lores_row_lo,x
    sta cls_st+1
    lda wozc_lores_row_hi,x
    sta cls_st+2
    ldy #0
cls_col_loop:
    lda wozc_lores_fill
cls_st:
    sta $ffff,y
    iny
    cpy #40
    bne cls_col_loop
    inx
    cpx #20
    bne cls_row_loop
    rts
.endproc

; Per-byte-row base addresses within text page 1 ($400-$7FF), indexed by
; byte_row (0-23). See file header for why this isn't a linear formula.
wozc_lores_row_lo:
    .byte <$0400, <$0480, <$0500, <$0580, <$0600, <$0680, <$0700, <$0780
    .byte <$0428, <$04A8, <$0528, <$05A8, <$0628, <$06A8, <$0728, <$07A8
    .byte <$0450, <$04D0, <$0550, <$05D0, <$0650, <$06D0, <$0750, <$07D0

wozc_lores_row_hi:
    .byte >$0400, >$0480, >$0500, >$0580, >$0600, >$0680, >$0700, >$0780
    .byte >$0428, >$04A8, >$0528, >$05A8, >$0628, >$06A8, >$0728, >$07A8
    .byte >$0450, >$04D0, >$0550, >$05D0, >$0650, >$06D0, >$0750, >$07D0

.segment "BSS"
plot_x: .res 1
plot_y: .res 1
color_c: .res 1
hlin_x1: .res 1
hlin_x2: .res 1
hlin_y: .res 1
vlin_x: .res 1
vlin_y1: .res 1
vlin_y2: .res 1
wozc_lores_color: .res 1
wozc_lores_tmp0: .res 1
wozc_lores_tmp1: .res 1
cls_c: .res 1
wozc_lores_fill: .res 1
