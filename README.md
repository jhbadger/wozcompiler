# WozCompiler

A small compiled language targeting the Apple ][ (6502 machine code), with
lo-res graphics, hi-res graphics, and sound support. The whole toolchain —
compiler, assembler, and disk-image builder — is self-contained Rust with no
external dependencies (no `ca65`/`ld65`, no third-party crates): just a Rust
toolchain to build it, and an Apple II emulator (or real hardware) to run the
output.

```
.woz source
   │
   ▼
wozc        (lexer, parser, codegen)
   │
   ▼
.s (6502 assembly)
   │
   ▼
asm6502     (two-pass assembler; no ca65/ld65)
   │
   ▼
.bin (flat binary)
   │
   ▼
dskbuild    (DOS 3.3 disk image writer)
   │
   ▼
.dsk  →  boots in AppleWin / OpenEmulator / Virtual ][ / real hardware
```

## Quick start

```sh
./build.sh examples/bouncing_ball.woz --autoboot
```

This compiles the program, assembles it, and writes a bootable disk image to
`build/bouncing_ball.dsk`. Mount it in an Apple II emulator and it boots
straight into the program (`--autoboot` makes the disk's `HELLO` launcher
`BRUN` it automatically; omit the flag to `BRUN <name>` manually from the DOS
prompt instead).

## The language

`byte`/`int`/`bool` types (`int` is parsed but not yet supported by codegen —
see Limitations), fixed-size arrays (including array-literal initializers,
global scope only: `byte sprite[4] = {1, 1, 0, 1};`), globals, non-recursive
functions, `if`/`else`, `while`, counted `for`, and an `asm { ... }` escape
hatch for hand-written 6502 where you need it:

```c
byte total;

fn add(byte lhs, byte rhs) -> byte {
    return lhs + rhs;
}

fn main() {
    byte sum = 0;
    for (i = 1 to 5) {
        sum = sum + i;
    }
    total = add(sum, 10);

    asm {
        LDA total
        CLC
        ADC #65
        ORA #$80
        JSR $FDED
    }
}
```

See `examples/` for more, including `bouncing_ball.woz`, a hi-res bouncing
ball with sound that exercises the whole language and runtime.

### Builtins

Always linked in from `runtime/*.s`:

| | |
|---|---|
| **Lo-res** (`runtime/lores.s`) | `gr()`, `cls(c)`, `color(c)`, `plot(x,y)`, `hlin(x1,x2,y)`, `vlin(y1,y2,x)` |
| **Hi-res** (`runtime/hires.s`) | `hgr()`, `hclear()`, `hcolor(c)`, `hplot(x,y)`, `hline(x1,y1,x2,y2)` (Bresenham), `hscreen(page)` |
| **Sound** (`runtime/sound.s`) | `beep(freq, duration)` |
| **Sprites** | `sprite_draw`/`sprite_erase` (lo-res), `sprite_hdraw`/`sprite_herase` (hi-res) — see below |

### Sprites

Software sprites with save-under background restore (the Apple II has no
hardware sprites). A sprite is a plain byte array literal, self-describing:
`{width, height, pixel0, pixel1, ...}` row-major, one byte per pixel
(0-15 for lo-res color / 0-1 for hi-res on-off, or `255` for a transparent
pixel that lets the background show through). Pass sprite/save-buffer data
to the draw/erase builtins via `lo(name)`/`hi(name)`, which split a global
array's address into its low/high bytes at compile time (the language has
no pointer type of its own yet):

```c
byte cross[27] = {
    5, 5,
    255,255,15,255,255,
    255,255,15,255,255,
    15,15,15,15,15,
    255,255,15,255,255,
    255,255,15,255,255
};
byte crossbuf[25];   // >= width*height bytes

fn main() {
    gr();
    sprite_draw(10, 10, lo(cross), hi(cross), lo(crossbuf), hi(crossbuf));
    // move it:
    sprite_erase(10, 10, lo(cross), hi(cross), lo(crossbuf), hi(crossbuf));
    sprite_draw(11, 10, lo(cross), hi(cross), lo(crossbuf), hi(crossbuf));
}
```

`sprite_hdraw`/`sprite_herase` (hi-res) take the same argument shape and give
true 1-pixel horizontal positioning (not snapped to 7-pixel byte columns),
implemented via per-pixel `hplot()` calls rather than a byte-level
shift-and-OR blit — simpler and lower-risk than the classic technique, at
the cost of being slower for large sprites. Max sprite size is 255 pixels
(width×height) for both modes.

## Project layout

- `compiler/` (`wozc`) — lexer, recursive-descent parser, AST-to-6502 codegen.
- `asm6502/` — the native 6502 assembler (two-pass, ca65-compatible syntax
  subset, full official instruction set), replacing `ca65`/`ld65`.
- `dskbuild/` — DOS 3.3 disk image builder (VTOC/catalog/T-S-list
  manipulation, binary and Applesoft file writers, autoboot support).
  `dskbuild/dos33.py` is the original prototype, kept for reference; the
  Rust version in `src/` is what's actually used.
- `dskbuild/templates/blank_dos33.dsk` — a blank, pre-formatted DOS 3.3
  image (system boot tracks intact) that new disk images are built from.
- `runtime/` — hand-written 6502 runtime libraries (graphics, sound),
  always linked into compiled programs.
- `examples/` — example `.woz` programs, including integration tests that
  were validated by actually booting them in an emulator.
- `build.sh` — the default build pipeline (wozc → asm6502 → dskbuild).

## Known limitations

- No 16-bit `int` support in codegen yet (`byte`/`bool` only). This also
  caps hi-res `x` coordinates at 255 instead of the full 279-pixel width.
- No keyboard or paddle input builtins yet.
- Functions are non-recursive; every global, parameter, and local variable
  gets fixed static storage (no call stack, no re-entrancy).
- `hgr()`/`hclear()` only clear the page you tell them to; page 2 isn't
  auto-cleared on `hscreen()` (matters for double-buffered animation).

## License

MIT — see [LICENSE](LICENSE). Note that `dskbuild/templates/blank_dos33.dsk`
contains Apple's original DOS 3.3 boot code (RWTS and the boot loader),
which is not covered by this project's own license.
