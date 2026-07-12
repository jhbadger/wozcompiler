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

.export gr, color, plot, hlin, vlin, cls, sprite_draw, sprite_erase
.export plot_x, plot_y, color_c, hlin_x1, hlin_x2, hlin_y, vlin_x, vlin_y1, vlin_y2, cls_c
.export sprite_draw_x, sprite_draw_y, sprite_draw_sprite_lo, sprite_draw_sprite_hi
.export sprite_draw_savebuf_lo, sprite_draw_savebuf_hi
.export sprite_erase_x, sprite_erase_y, sprite_erase_sprite_lo, sprite_erase_sprite_hi
.export sprite_erase_savebuf_lo, sprite_erase_savebuf_hi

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

; wozc_lores_getpixel: in wozc_gx/wozc_gy, out A = color 0-15 currently at
; that screen position. Reuses plot's row-table addressing, but reads
; instead of merging/writing -- the reverse half of plot's nibble logic.
.proc wozc_lores_getpixel
    lda wozc_gy
    lsr a
    tax
    lda wozc_lores_row_lo,x
    sta gp_ld+1
    lda wozc_lores_row_hi,x
    sta gp_ld+2
    ldy wozc_gx
gp_ld:
    lda $ffff,y
    sta wozc_lores_tmp0
    lda wozc_gy
    and #1
    beq gp_even
    lda wozc_lores_tmp0
    lsr a
    lsr a
    lsr a
    lsr a
    rts
gp_even:
    lda wozc_lores_tmp0
    and #$0F
    rts
.endproc

; wozc_lores_setpixel: wozc_gx/wozc_gy/A(color 0-15) -> plots that color at
; that position. Equivalent to color(A); plot_x=wozc_gx; plot_y=wozc_gy;
; plot() but packs the color inline instead of going through color()'s own
; JSR, since sprite drawing calls this once per pixel.
.proc wozc_lores_setpixel
    and #$0F
    sta wozc_lores_tmp1
    asl a
    asl a
    asl a
    asl a
    ora wozc_lores_tmp1
    sta wozc_lores_color
    lda wozc_gx
    sta plot_x
    lda wozc_gy
    sta plot_y
    jmp plot
.endproc

; wozc_sprite_readbyte: in Y=index, out A=sprite_data[index]. The sprite
; pointer (patched by sprite_draw/sprite_erase before use) is a genuinely
; runtime-variable address (unlike the row tables' compile-time-known
; targets), but self-modifying code works exactly the same way regardless
; of where the patched value comes from -- no zero-page pointer needed.
;
; Not wrapped in .proc: sprite_draw/sprite_erase need to patch these
; operand bytes directly, and (unlike param/local aliasing) that's a
; cross-scope reference our assembler doesn't support (no ca65 `::`
; scope-qualifier) -- so these stay plain global labels.
wozc_sprite_readbyte:
wozc_sprite_read_ld:
    lda $ffff,y
    rts

wozc_savebuf_readbyte:
wozc_savebuf_read_ld:
    lda $ffff,y
    rts

wozc_savebuf_writebyte:
wozc_savebuf_write_st:
    sta $ffff,y
    rts

; sprite_draw(x, y, sprite_lo, sprite_hi, savebuf_lo, savebuf_hi): draws a
; WxH sprite (self-describing: sprite_data = [width, height, pixels...],
; row-major, one byte per pixel, color 0-15 or $FF for transparent) at
; screen position (x, y), saving the background it overwrites into
; savebuf first (savebuf must be >= width*height bytes) so sprite_erase
; can restore it later. Max width*height is 255 (pixel_index is a byte).
.proc sprite_draw
    lda sprite_draw_sprite_lo
    sta wozc_sprite_read_ld+1
    lda sprite_draw_sprite_hi
    sta wozc_sprite_read_ld+2
    lda sprite_draw_savebuf_lo
    sta wozc_savebuf_write_st+1
    lda sprite_draw_savebuf_hi
    sta wozc_savebuf_write_st+2

    ldy #0
    jsr wozc_sprite_readbyte
    sta wozc_sprite_w
    ldy #1
    jsr wozc_sprite_readbyte
    sta wozc_sprite_h

    lda #0
    sta wozc_sprite_index
    sta wozc_sprite_row
    lda sprite_draw_y
    sta wozc_sprite_sy
sd_row_loop:
    lda wozc_sprite_row
    cmp wozc_sprite_h
    beq sd_done
    lda #0
    sta wozc_sprite_col
    lda sprite_draw_x
    sta wozc_sprite_sx
sd_col_loop:
    lda wozc_sprite_col
    cmp wozc_sprite_w
    beq sd_next_row

    lda wozc_sprite_sx
    sta wozc_gx
    lda wozc_sprite_sy
    sta wozc_gy
    jsr wozc_lores_getpixel
    ldy wozc_sprite_index
    jsr wozc_savebuf_writebyte

    lda wozc_sprite_index
    clc
    adc #2
    tay
    jsr wozc_sprite_readbyte
    cmp #$FF
    beq sd_skip_plot
    ldy wozc_sprite_sx
    sty wozc_gx
    ldy wozc_sprite_sy
    sty wozc_gy
    jsr wozc_lores_setpixel
sd_skip_plot:

    inc wozc_sprite_index
    inc wozc_sprite_col
    inc wozc_sprite_sx
    jmp sd_col_loop
sd_next_row:
    inc wozc_sprite_row
    inc wozc_sprite_sy
    jmp sd_row_loop
sd_done:
    rts
.endproc

; sprite_erase(x, y, sprite_lo, sprite_hi, savebuf_lo, savebuf_hi):
; restores the background sprite_draw saved at the same (x, y) with the
; same sprite/savebuf. Only reads the sprite's width/height header, not
; its pixel data.
.proc sprite_erase
    lda sprite_erase_sprite_lo
    sta wozc_sprite_read_ld+1
    lda sprite_erase_sprite_hi
    sta wozc_sprite_read_ld+2
    lda sprite_erase_savebuf_lo
    sta wozc_savebuf_read_ld+1
    lda sprite_erase_savebuf_hi
    sta wozc_savebuf_read_ld+2

    ldy #0
    jsr wozc_sprite_readbyte
    sta wozc_sprite_w
    ldy #1
    jsr wozc_sprite_readbyte
    sta wozc_sprite_h

    lda #0
    sta wozc_sprite_index
    sta wozc_sprite_row
    lda sprite_erase_y
    sta wozc_sprite_sy
se_row_loop:
    lda wozc_sprite_row
    cmp wozc_sprite_h
    beq se_done
    lda #0
    sta wozc_sprite_col
    lda sprite_erase_x
    sta wozc_sprite_sx
se_col_loop:
    lda wozc_sprite_col
    cmp wozc_sprite_w
    beq se_next_row

    ldy wozc_sprite_index
    jsr wozc_savebuf_readbyte
    ldy wozc_sprite_sx
    sty wozc_gx
    ldy wozc_sprite_sy
    sty wozc_gy
    jsr wozc_lores_setpixel

    inc wozc_sprite_index
    inc wozc_sprite_col
    inc wozc_sprite_sx
    jmp se_col_loop
se_next_row:
    inc wozc_sprite_row
    inc wozc_sprite_sy
    jmp se_row_loop
se_done:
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
wozc_gx: .res 1
wozc_gy: .res 1
wozc_sprite_w: .res 1
wozc_sprite_h: .res 1
wozc_sprite_row: .res 1
wozc_sprite_col: .res 1
wozc_sprite_sx: .res 1
wozc_sprite_sy: .res 1
wozc_sprite_index: .res 1
sprite_draw_x: .res 1
sprite_draw_y: .res 1
sprite_draw_sprite_lo: .res 1
sprite_draw_sprite_hi: .res 1
sprite_draw_savebuf_lo: .res 1
sprite_draw_savebuf_hi: .res 1
sprite_erase_x: .res 1
sprite_erase_y: .res 1
sprite_erase_sprite_lo: .res 1
sprite_erase_sprite_hi: .res 1
sprite_erase_savebuf_lo: .res 1
sprite_erase_savebuf_hi: .res 1
