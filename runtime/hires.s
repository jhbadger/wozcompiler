; Hi-res graphics runtime for wozc-compiled programs.
;
; Exposes hgr(), hcolor(c), hplot(x,y), hscreen(page) to .woz code
; (registered as builtins in compiler/src/codegen.rs). Always linked into
; every compiled program alongside the codegen'd object file, same as
; runtime/lores.s.
;
; Apple II hi-res graphics ($2000-$3FFF for page 1, $4000-$5FFF for page
; 2) uses an even more interleaved addressing scheme than lo-res: the same
; 24-block text-row structure (3 groups of 8, $28/$80 spacing -- see
; lores.s), PLUS an extra factor of 8 for the 8 scanlines within each
; block, spaced $400 apart (since hi-res needs 8x the memory of a text
; page: 8192 vs 1024 bytes). Row address table is precomputed (not
; hand-derived byte by byte -- generated from the formula via a Python
; script and sanity-checked to land entirely within $2000-$3FFF).
;
; Each byte holds 7 horizontal pixels (bits 0-6); bit 7 selects an NTSC
; color-artifact palette group, which this v1 runtime doesn't manage --
; it's left untouched (effectively always 0). hcolor(0)/hcolor(nonzero)
; just clears/sets the relevant pixel bit, so solid multi-pixel shapes
; render reliably black/white; isolated single pixels or diagonal edges
; may show the classic NTSC color fringing, which is authentic Apple II
; hi-res behavior, not a bug.
;
; Known v1 limitation: hplot's x parameter is a `byte` (0-255), but hi-res
; is 280 pixels wide (0-279) -- the rightmost ~24 columns are unreachable
; until the language gets 16-bit `int` support in codegen.
;
; Addressing again uses self-modifying code rather than a zero-page
; pointer (see lores.s for why), but here as a fixed absolute address
; (not indexed) since the column offset is folded into the address itself
; rather than used as an index.

.setcpu "6502"

.export hgr, hcolor, hplot, hscreen, hline, hclear, sprite_hdraw, sprite_herase
.export hcolor_c, hplot_x, hplot_y, hscreen_page
.export hline_x1, hline_y1, hline_x2, hline_y2
.export sprite_hdraw_x, sprite_hdraw_y, sprite_hdraw_sprite_lo, sprite_hdraw_sprite_hi
.export sprite_hdraw_savebuf_lo, sprite_hdraw_savebuf_hi
.export sprite_herase_x, sprite_herase_y, sprite_herase_sprite_lo, sprite_herase_sprite_hi
.export sprite_herase_savebuf_lo, sprite_herase_savebuf_hi

.segment "CODE"

; hgr(): switch to hi-res graphics, full screen (no text window), select
; page 1 for both drawing and display, and clear page 1 to black.
.proc hgr
    lda $C050   ; TXTCLR: graphics mode
    lda $C052   ; MIXCLR: full screen, no text window
    lda $C057   ; HIRES
    lda $C054   ; LOWSCR: display page 1
    lda #0
    sta wozc_hires_page_offset
    jsr hclear
    rts
.endproc

; hclear(): clears whichever page is currently selected (via hscreen) to
; black. Not automatic on every hscreen() call -- that would clobber
; double-buffered animation, where the whole point is that the off-screen
; page still holds an old frame. Call explicitly when you want a blank
; page (hgr() already does this once, for page 1, at startup).
;
; The end-of-loop bound must be computed relative to the selected page
; (start + $20 pages), not hardcoded to page 1's $40 -- a fixed "cpx #$40"
; bound would never terminate correctly for page 2 (whose pages start at
; $40) and would wrap through all 64K of memory, corrupting DOS and
; everything else.
.proc hclear
    lda #$20
    clc
    adc wozc_hires_page_offset
    sta wozc_hires_clear_x
    clc
    adc #$20
    sta wozc_hires_clear_end

hclear_page_loop:
    ldx wozc_hires_clear_x
    stx hclear_st+2
    ldy #0
    lda #0
hclear_byte_loop:
hclear_st:
    sta $2000,y
    iny
    bne hclear_byte_loop
    inc wozc_hires_clear_x
    lda wozc_hires_clear_x
    cmp wozc_hires_clear_end
    bne hclear_page_loop
    rts
.endproc

; hcolor(c): 0 = pixels drawn by hplot/hline are cleared (black), nonzero
; = set (white/artifact color -- see file header).
.proc hcolor
    rts     ; hcolor_c is read directly by hplot; nothing to precompute
.endproc

; hscreen(page): page 0 = page 1 ($2000), page 1 = page 2 ($4000). Sets
; both which page is displayed and which page hplot/hline draw to.
.proc hscreen
    lda hscreen_page
    beq hscreen_page1

    lda #$20
    sta wozc_hires_page_offset
    lda $C055   ; HISCR: display page 2
    rts

hscreen_page1:
    lda #$00
    sta wozc_hires_page_offset
    lda $C054   ; LOWSCR: display page 1
    rts
.endproc

; A = x (0-255) in; on return: wozc_hires_col = x/7, wozc_hires_bit = x%7.
.proc wozc_hires_div7
    ldx #0
wozc_hires_div7_loop:
    cmp #7
    bcc wozc_hires_div7_done
    sbc #7
    inx
    jmp wozc_hires_div7_loop
wozc_hires_div7_done:
    sta wozc_hires_bit
    stx wozc_hires_col
    rts
.endproc

; hplot(x, y): plots (sets or clears, per hcolor_c) the pixel at (x, y).
.proc hplot
    lda hplot_x
    jsr wozc_hires_div7

    ldx hplot_y
    lda wozc_hires_row_lo,x
    clc
    adc wozc_hires_col
    sta hplot_ld+1
    sta hplot_st+1
    lda wozc_hires_row_hi,x
    adc #0
    clc
    adc wozc_hires_page_offset
    sta hplot_ld+2
    sta hplot_st+2

    ldy wozc_hires_bit
    lda wozc_hires_bitmask,y
    sta wozc_hires_tmp0

hplot_ld:
    lda $ffff
    sta wozc_hires_tmp1

    lda hcolor_c
    beq hplot_clear

    lda wozc_hires_tmp1
    ora wozc_hires_tmp0
    jmp hplot_store

hplot_clear:
    lda wozc_hires_tmp0
    eor #$FF
    and wozc_hires_tmp1

hplot_store:
hplot_st:
    sta $ffff
    rts
.endproc

; hline(x1, y1, x2, y2): draws a line from (x1,y1) to (x2,y2), current
; color. Requires x1 <= x2 (any y1/y2, any slope). Standard axis-swap
; Bresenham: iterates over whichever axis has more steps ("shallow": x
; drives, at most one y-step per x; "steep": y drives, at most one
; x-step per y), so each loop body has a single conditional -- avoids the
; broken "single loop, while-catchup" variant, which plots disconnected
; points on steep lines instead of a connected one.
.proc hline
    lda hline_x2
    sec
    sbc hline_x1
    sta wozc_hires_dx

    lda hline_y2
    cmp hline_y1
    bcc hline_y_down

    lda #0
    sta wozc_hires_ystep_up
    lda hline_y2
    sec
    sbc hline_y1
    sta wozc_hires_ady
    jmp hline_have_ady

hline_y_down:
    lda #1
    sta wozc_hires_ystep_up
    lda hline_y1
    sec
    sbc hline_y2
    sta wozc_hires_ady

hline_have_ady:
    lda wozc_hires_dx
    bne hline_nonzero_dx

    ; dx == 0: vertical line
    lda hline_y1
    sta wozc_hires_cur_y
hline_vert_loop:
    lda hline_x1
    sta hplot_x
    lda wozc_hires_cur_y
    sta hplot_y
    jsr hplot
    lda wozc_hires_cur_y
    cmp hline_y2
    bne hline_vert_continue
    jmp hline_done
hline_vert_continue:
    lda wozc_hires_ystep_up
    beq hline_vert_down
    dec wozc_hires_cur_y
    jmp hline_vert_loop
hline_vert_down:
    inc wozc_hires_cur_y
    jmp hline_vert_loop

hline_nonzero_dx:
    lda wozc_hires_ady
    cmp wozc_hires_dx
    beq hline_shallow
    bcc hline_shallow
    jmp hline_steep

hline_shallow:
    lda #0
    sta wozc_hires_err
    lda hline_x1
    sta wozc_hires_cur_x
    lda hline_y1
    sta wozc_hires_cur_y
hline_shallow_loop:
    lda wozc_hires_cur_x
    sta hplot_x
    lda wozc_hires_cur_y
    sta hplot_y
    jsr hplot

    lda wozc_hires_cur_x
    cmp hline_x2
    bne hline_shallow_continue
    jmp hline_done
hline_shallow_continue:

    inc wozc_hires_cur_x

    lda wozc_hires_err
    clc
    adc wozc_hires_ady
    sta wozc_hires_err
    cmp wozc_hires_dx
    bcc hline_shallow_loop
    sec
    sbc wozc_hires_dx
    sta wozc_hires_err
    lda wozc_hires_ystep_up
    beq hline_shallow_down
    dec wozc_hires_cur_y
    jmp hline_shallow_loop
hline_shallow_down:
    inc wozc_hires_cur_y
    jmp hline_shallow_loop

hline_steep:
    lda #0
    sta wozc_hires_err
    lda hline_x1
    sta wozc_hires_cur_x
    lda hline_y1
    sta wozc_hires_cur_y
hline_steep_loop:
    lda wozc_hires_cur_x
    sta hplot_x
    lda wozc_hires_cur_y
    sta hplot_y
    jsr hplot

    lda wozc_hires_cur_y
    cmp hline_y2
    bne hline_steep_continue
    jmp hline_done
hline_steep_continue:

    lda wozc_hires_ystep_up
    beq hline_steep_down
    dec wozc_hires_cur_y
    jmp hline_steep_after_y
hline_steep_down:
    inc wozc_hires_cur_y
hline_steep_after_y:

    lda wozc_hires_err
    clc
    adc wozc_hires_dx
    sta wozc_hires_err
    cmp wozc_hires_ady
    bcc hline_steep_loop
    sec
    sbc wozc_hires_ady
    sta wozc_hires_err
    inc wozc_hires_cur_x
    jmp hline_steep_loop

hline_done:
    rts
.endproc

; wozc_hires_getpixel: in wozc_hgx/wozc_hgy, out A = 0 or 1 (the pixel bit
; currently at that screen position). Mirrors hplot's own addressing
; computation exactly (same row-table lookup, same column/bit split via
; wozc_hires_div7), just reading instead of merging/writing.
.proc wozc_hires_getpixel
    lda wozc_hgx
    jsr wozc_hires_div7

    ldx wozc_hgy
    lda wozc_hires_row_lo,x
    clc
    adc wozc_hires_col
    sta hgp_ld+1
    lda wozc_hires_row_hi,x
    adc #0
    clc
    adc wozc_hires_page_offset
    sta hgp_ld+2

hgp_ld:
    lda $ffff
    ldy wozc_hires_bit
    and wozc_hires_bitmask,y
    beq hgp_zero
    lda #1
    rts
hgp_zero:
    lda #0
    rts
.endproc

; Sprite pointer read/write helpers -- see lores.s for why these are
; plain global labels rather than wrapped in .proc (sprite_hdraw/
; sprite_herase need to patch their operand bytes directly, a cross-scope
; reference our assembler doesn't support).
wozc_hires_sprite_readbyte:
wozc_hires_sprite_read_ld:
    lda $ffff,y
    rts

wozc_hires_savebuf_readbyte:
wozc_hires_savebuf_read_ld:
    lda $ffff,y
    rts

wozc_hires_savebuf_writebyte:
wozc_hires_savebuf_write_st:
    sta $ffff,y
    rts

; sprite_hdraw(x, y, sprite_lo, sprite_hi, savebuf_lo, savebuf_hi): draws
; a WxH sprite (self-describing: [width_px, height_px, pixels...],
; row-major, one byte per pixel: 0/1 or 255 for transparent) at hi-res
; screen position (x, y) in PIXELS (not byte columns) -- true 1-pixel
; horizontal positioning, via per-pixel hplot() calls rather than a
; byte-level shift-and-OR blit (see runtime/hires.s commit notes: this
; reuses hplot's already-validated arbitrary-position addressing instead
; of a new, much higher-risk byte-shifting routine, at the cost of being
; slower per pixel for large sprites). Saves the background bit at each
; covered pixel into savebuf first, so sprite_herase can restore it. Max
; width_px*height_px is 255 (pixel_index is a byte).
.proc sprite_hdraw
    lda sprite_hdraw_sprite_lo
    sta wozc_hires_sprite_read_ld+1
    lda sprite_hdraw_sprite_hi
    sta wozc_hires_sprite_read_ld+2
    lda sprite_hdraw_savebuf_lo
    sta wozc_hires_savebuf_write_st+1
    lda sprite_hdraw_savebuf_hi
    sta wozc_hires_savebuf_write_st+2

    ldy #0
    jsr wozc_hires_sprite_readbyte
    sta wozc_hsprite_w
    ldy #1
    jsr wozc_hires_sprite_readbyte
    sta wozc_hsprite_h

    lda #0
    sta wozc_hsprite_index
    sta wozc_hsprite_row
    lda sprite_hdraw_y
    sta wozc_hsprite_sy
shd_row_loop:
    lda wozc_hsprite_row
    cmp wozc_hsprite_h
    beq shd_done
    lda #0
    sta wozc_hsprite_col
    lda sprite_hdraw_x
    sta wozc_hsprite_sx
shd_col_loop:
    lda wozc_hsprite_col
    cmp wozc_hsprite_w
    beq shd_next_row

    lda wozc_hsprite_sx
    sta wozc_hgx
    lda wozc_hsprite_sy
    sta wozc_hgy
    jsr wozc_hires_getpixel
    ldy wozc_hsprite_index
    jsr wozc_hires_savebuf_writebyte

    lda wozc_hsprite_index
    clc
    adc #2
    tay
    jsr wozc_hires_sprite_readbyte
    cmp #$FF
    beq shd_skip_plot
    sta hcolor_c
    lda wozc_hsprite_sx
    sta hplot_x
    lda wozc_hsprite_sy
    sta hplot_y
    jsr hplot
shd_skip_plot:

    inc wozc_hsprite_index
    inc wozc_hsprite_col
    inc wozc_hsprite_sx
    jmp shd_col_loop
shd_next_row:
    inc wozc_hsprite_row
    inc wozc_hsprite_sy
    jmp shd_row_loop
shd_done:
    rts
.endproc

; sprite_herase(x, y, sprite_lo, sprite_hi, savebuf_lo, savebuf_hi):
; restores the background sprite_hdraw saved at the same (x, y) with the
; same sprite/savebuf. Only reads the sprite's width/height header.
.proc sprite_herase
    lda sprite_herase_sprite_lo
    sta wozc_hires_sprite_read_ld+1
    lda sprite_herase_sprite_hi
    sta wozc_hires_sprite_read_ld+2
    lda sprite_herase_savebuf_lo
    sta wozc_hires_savebuf_read_ld+1
    lda sprite_herase_savebuf_hi
    sta wozc_hires_savebuf_read_ld+2

    ldy #0
    jsr wozc_hires_sprite_readbyte
    sta wozc_hsprite_w
    ldy #1
    jsr wozc_hires_sprite_readbyte
    sta wozc_hsprite_h

    lda #0
    sta wozc_hsprite_index
    sta wozc_hsprite_row
    lda sprite_herase_y
    sta wozc_hsprite_sy
she_row_loop:
    lda wozc_hsprite_row
    cmp wozc_hsprite_h
    beq she_done
    lda #0
    sta wozc_hsprite_col
    lda sprite_herase_x
    sta wozc_hsprite_sx
she_col_loop:
    lda wozc_hsprite_col
    cmp wozc_hsprite_w
    beq she_next_row

    ldy wozc_hsprite_index
    jsr wozc_hires_savebuf_readbyte
    sta hcolor_c
    lda wozc_hsprite_sx
    sta hplot_x
    lda wozc_hsprite_sy
    sta hplot_y
    jsr hplot

    inc wozc_hsprite_index
    inc wozc_hsprite_col
    inc wozc_hsprite_sx
    jmp she_col_loop
she_next_row:
    inc wozc_hsprite_row
    inc wozc_hsprite_sy
    jmp she_row_loop
she_done:
    rts
.endproc

wozc_hires_bitmask:
    .byte $01, $02, $04, $08, $10, $20, $40

; Per-row base addresses within hi-res page 1 ($2000-$3FFF), indexed by
; y (0-191). Page 2 is reached by adding $20 to the high byte (see
; wozc_hires_page_offset in hscreen). Generated from:
;   addr(y) = $2000 + (y/64)*$28 + ((y/8)%8)*$80 + (y%8)*$400
wozc_hires_row_lo:
    .byte $00, $00, $00, $00, $00, $00, $00, $00, $80, $80, $80, $80, $80, $80, $80, $80
    .byte $00, $00, $00, $00, $00, $00, $00, $00, $80, $80, $80, $80, $80, $80, $80, $80
    .byte $00, $00, $00, $00, $00, $00, $00, $00, $80, $80, $80, $80, $80, $80, $80, $80
    .byte $00, $00, $00, $00, $00, $00, $00, $00, $80, $80, $80, $80, $80, $80, $80, $80
    .byte $28, $28, $28, $28, $28, $28, $28, $28, $A8, $A8, $A8, $A8, $A8, $A8, $A8, $A8
    .byte $28, $28, $28, $28, $28, $28, $28, $28, $A8, $A8, $A8, $A8, $A8, $A8, $A8, $A8
    .byte $28, $28, $28, $28, $28, $28, $28, $28, $A8, $A8, $A8, $A8, $A8, $A8, $A8, $A8
    .byte $28, $28, $28, $28, $28, $28, $28, $28, $A8, $A8, $A8, $A8, $A8, $A8, $A8, $A8
    .byte $50, $50, $50, $50, $50, $50, $50, $50, $D0, $D0, $D0, $D0, $D0, $D0, $D0, $D0
    .byte $50, $50, $50, $50, $50, $50, $50, $50, $D0, $D0, $D0, $D0, $D0, $D0, $D0, $D0
    .byte $50, $50, $50, $50, $50, $50, $50, $50, $D0, $D0, $D0, $D0, $D0, $D0, $D0, $D0
    .byte $50, $50, $50, $50, $50, $50, $50, $50, $D0, $D0, $D0, $D0, $D0, $D0, $D0, $D0

wozc_hires_row_hi:
    .byte $20, $24, $28, $2C, $30, $34, $38, $3C, $20, $24, $28, $2C, $30, $34, $38, $3C
    .byte $21, $25, $29, $2D, $31, $35, $39, $3D, $21, $25, $29, $2D, $31, $35, $39, $3D
    .byte $22, $26, $2A, $2E, $32, $36, $3A, $3E, $22, $26, $2A, $2E, $32, $36, $3A, $3E
    .byte $23, $27, $2B, $2F, $33, $37, $3B, $3F, $23, $27, $2B, $2F, $33, $37, $3B, $3F
    .byte $20, $24, $28, $2C, $30, $34, $38, $3C, $20, $24, $28, $2C, $30, $34, $38, $3C
    .byte $21, $25, $29, $2D, $31, $35, $39, $3D, $21, $25, $29, $2D, $31, $35, $39, $3D
    .byte $22, $26, $2A, $2E, $32, $36, $3A, $3E, $22, $26, $2A, $2E, $32, $36, $3A, $3E
    .byte $23, $27, $2B, $2F, $33, $37, $3B, $3F, $23, $27, $2B, $2F, $33, $37, $3B, $3F
    .byte $20, $24, $28, $2C, $30, $34, $38, $3C, $20, $24, $28, $2C, $30, $34, $38, $3C
    .byte $21, $25, $29, $2D, $31, $35, $39, $3D, $21, $25, $29, $2D, $31, $35, $39, $3D
    .byte $22, $26, $2A, $2E, $32, $36, $3A, $3E, $22, $26, $2A, $2E, $32, $36, $3A, $3E
    .byte $23, $27, $2B, $2F, $33, $37, $3B, $3F, $23, $27, $2B, $2F, $33, $37, $3B, $3F

.segment "BSS"
hplot_x: .res 1
hplot_y: .res 1
hcolor_c: .res 1
hscreen_page: .res 1
wozc_hires_page_offset: .res 1
wozc_hires_col: .res 1
wozc_hires_bit: .res 1
wozc_hires_tmp0: .res 1
wozc_hires_tmp1: .res 1
wozc_hires_clear_x: .res 1
wozc_hires_clear_end: .res 1
wozc_hgx: .res 1
wozc_hgy: .res 1
wozc_hsprite_w: .res 1
wozc_hsprite_h: .res 1
wozc_hsprite_row: .res 1
wozc_hsprite_col: .res 1
wozc_hsprite_sx: .res 1
wozc_hsprite_sy: .res 1
wozc_hsprite_index: .res 1
sprite_hdraw_x: .res 1
sprite_hdraw_y: .res 1
sprite_hdraw_sprite_lo: .res 1
sprite_hdraw_sprite_hi: .res 1
sprite_hdraw_savebuf_lo: .res 1
sprite_hdraw_savebuf_hi: .res 1
sprite_herase_x: .res 1
sprite_herase_y: .res 1
sprite_herase_sprite_lo: .res 1
sprite_herase_sprite_hi: .res 1
sprite_herase_savebuf_lo: .res 1
sprite_herase_savebuf_hi: .res 1
hline_x1: .res 1
hline_y1: .res 1
hline_x2: .res 1
hline_y2: .res 1
wozc_hires_dx: .res 1
wozc_hires_ady: .res 1
wozc_hires_ystep_up: .res 1
wozc_hires_err: .res 1
wozc_hires_cur_x: .res 1
wozc_hires_cur_y: .res 1
