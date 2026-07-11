#!/usr/bin/env python3
"""
Prototype DOS 3.3 .dsk builder (milestone-3 smoke test / dskbuild prototype).

Starts from an existing blank, formatted DOS 3.3 disk image (system tracks
0-2 already contain the DOS boot loader/RWTS -- we do not hand-author that
boot code) and adds a binary (BSAVE/BRUN-style) file to the catalog and
free sector space. This mirrors what tools like AppleCommander do.

This is a throwaway prototype to validate the on-disk format end-to-end;
the real `dskbuild` tool will be a Rust port of this logic (see plan
milestone 3), plus its own story for sourcing/licensing the system tracks
of the template image before it's a redistributable tool.
"""
import sys
from pathlib import Path

SECTOR_SIZE = 256
SECTORS_PER_TRACK = 16
TRACKS = 35

VTOC_TRACK, VTOC_SECTOR = 17, 0
DATA_TRACKS = [t for t in range(18, TRACKS)] + [t for t in range(16, 2, -1)]


def sector_offset(track: int, sector: int) -> int:
    return (track * SECTORS_PER_TRACK + sector) * SECTOR_SIZE


def get_sector(image: bytearray, track: int, sector: int) -> bytearray:
    off = sector_offset(track, sector)
    return image[off:off + SECTOR_SIZE]


def set_sector(image: bytearray, track: int, sector: int, data: bytes) -> None:
    assert len(data) <= SECTOR_SIZE
    off = sector_offset(track, sector)
    padded = data + b"\x00" * (SECTOR_SIZE - len(data))
    image[off:off + SECTOR_SIZE] = padded


def bitmap_is_free(vtoc: bytearray, track: int, sector: int) -> bool:
    base = 0x38 + track * 4
    if sector < 8:
        byte, bit = vtoc[base + 1], sector
    else:
        byte, bit = vtoc[base], sector - 8
    return bool(byte & (1 << bit))


def bitmap_set(vtoc: bytearray, track: int, sector: int, free: bool) -> None:
    base = 0x38 + track * 4
    idx = base + 1 if sector < 8 else base
    bit = sector if sector < 8 else sector - 8
    if free:
        vtoc[idx] |= (1 << bit)
    else:
        vtoc[idx] &= ~(1 << bit) & 0xFF


def allocate_sectors(image: bytearray, count: int) -> list[tuple[int, int]]:
    vtoc = get_sector(image, VTOC_TRACK, VTOC_SECTOR)
    allocated = []
    for track in DATA_TRACKS:
        for sector in range(SECTORS_PER_TRACK):
            if len(allocated) >= count:
                break
            if bitmap_is_free(vtoc, track, sector):
                bitmap_set(vtoc, track, sector, free=False)
                allocated.append((track, sector))
        if len(allocated) >= count:
            break
    if len(allocated) < count:
        raise RuntimeError("not enough free sectors on disk")
    set_sector(image, VTOC_TRACK, VTOC_SECTOR, bytes(vtoc))
    return allocated


def encode_filename(name: str) -> bytes:
    name = name.upper()[:30]
    raw = name.encode("ascii")
    padded = raw + b" " * (30 - len(raw))
    return bytes((b | 0x80) for b in padded)


def find_free_catalog_slot(image: bytearray) -> tuple[int, int, int]:
    vtoc = get_sector(image, VTOC_TRACK, VTOC_SECTOR)
    track, sector = vtoc[1], vtoc[2]
    while (track, sector) != (0, 0):
        cat = get_sector(image, track, sector)
        for i in range(7):
            off = 0x0B + i * 35
            if cat[off] == 0x00:
                return track, sector, off
        track, sector = cat[1], cat[2]
    raise RuntimeError("catalog full")


FILE_TYPE_APPLESOFT = 0x02
FILE_TYPE_BINARY = 0x04
DELETED_MARKER = 0xFF


def remove_file(image: bytearray, filename: str) -> None:
    """Frees a file's sectors and marks its catalog entry deleted (DOS 3.3
    convention: track byte -> 0xFF, original track saved in the last name
    byte for undelete)."""
    vtoc = get_sector(image, VTOC_TRACK, VTOC_SECTOR)
    cat_track, cat_sector = vtoc[1], vtoc[2]
    while (cat_track, cat_sector) != (0, 0):
        cat = get_sector(image, cat_track, cat_sector)
        for i in range(7):
            off = 0x0B + i * 35
            entry = cat[off:off + 35]
            if entry[0] in (0x00, DELETED_MARKER):
                continue
            name = bytes(b & 0x7F for b in entry[3:33]).decode("ascii").rstrip()
            if name != filename.upper():
                continue

            tsl_track, tsl_sector = entry[0], entry[1]
            t, s = tsl_track, tsl_sector
            while (t, s) != (0, 0):
                tsl = get_sector(image, t, s)
                bitmap_set(vtoc, t, s, free=True)
                for j in range(0x0C, SECTOR_SIZE, 2):
                    dt, ds = tsl[j], tsl[j + 1]
                    if (dt, ds) != (0, 0):
                        bitmap_set(vtoc, dt, ds, free=True)
                t, s = tsl[1], tsl[2]
            set_sector(image, VTOC_TRACK, VTOC_SECTOR, bytes(vtoc))

            new_entry = bytearray(entry)
            new_entry[32] = new_entry[0]
            new_entry[0] = DELETED_MARKER
            cat[off:off + 35] = new_entry
            set_sector(image, cat_track, cat_sector, bytes(cat))
            return
        cat_track, cat_sector = cat[1], cat[2]
    raise RuntimeError(f"file not found: {filename}")


def _write_payload_as_file(image: bytearray, filename: str, file_type: int, payload: bytes) -> None:
    data_sector_count = (len(payload) + SECTOR_SIZE - 1) // SECTOR_SIZE
    if data_sector_count > 122:
        raise NotImplementedError("multi-T/S-list-sector files not supported by this prototype")

    sectors = allocate_sectors(image, 1 + data_sector_count)
    tsl_track, tsl_sector = sectors[0]
    data_sectors = sectors[1:]

    for i, (track, sector) in enumerate(data_sectors):
        chunk = payload[i * SECTOR_SIZE:(i + 1) * SECTOR_SIZE]
        set_sector(image, track, sector, chunk)

    tsl = bytearray(SECTOR_SIZE)
    for i, (track, sector) in enumerate(data_sectors):
        tsl[0x0C + i * 2] = track
        tsl[0x0C + i * 2 + 1] = sector
    set_sector(image, tsl_track, tsl_sector, bytes(tsl))

    cat_track, cat_sector, off = find_free_catalog_slot(image)
    cat = get_sector(image, cat_track, cat_sector)
    entry = bytearray(35)
    entry[0] = tsl_track
    entry[1] = tsl_sector
    entry[2] = file_type
    entry[3:33] = encode_filename(filename)
    total_sectors = 1 + data_sector_count
    entry[33] = total_sectors & 0xFF
    entry[34] = (total_sectors >> 8) & 0xFF
    cat[off:off + 35] = entry
    set_sector(image, cat_track, cat_sector, bytes(cat))


def add_binary_file(image: bytearray, filename: str, load_addr: int, code: bytes) -> None:
    payload = load_addr.to_bytes(2, "little") + len(code).to_bytes(2, "little") + code
    _write_payload_as_file(image, filename, FILE_TYPE_BINARY, payload)


APPLESOFT_LOAD_ADDR = 0x0801  # fixed load address DOS uses for Applesoft programs


def encode_applesoft_dos_command(command: str) -> bytes:
    """Builds a tiny tokenized Applesoft one-liner:
    10 PRINT CHR$(4)"<command>"
    which, saved as HELLO, DOS's Autostart ROM will LOAD+RUN on boot,
    issuing <command> (e.g. "BRUN WOZTEST") as a DOS command.

    Applesoft's end-of-program sentinel is a standalone next_line_ptr==0
    word *after* the last line -- a line's own next_line_ptr must point to
    that terminator's address, not be zero itself (zero there makes the
    line invisible, i.e. an empty-looking program).

    Only keyword tokens use the high-bit range (0x80+); quote marks and
    string-literal contents are stored as plain 7-bit ASCII. (0xA2, which
    a high-bit '"' would collide with, is actually the VTAB token.)"""
    tokens = bytearray()
    tokens.append(0xBA)  # PRINT token
    tokens.append(0x22)  # opening quote (plain ASCII, not high-bit)
    tokens.append(0x04)  # Ctrl-D: DOS command prefix
    for ch in command.upper():
        tokens.append(ord(ch))  # plain ASCII inside string literal
    tokens.append(0x22)  # closing quote
    tokens.append(0x00)  # end of statement

    line_number = 10
    body = line_number.to_bytes(2, "little") + bytes(tokens)
    next_line_ptr = APPLESOFT_LOAD_ADDR + 2 + len(body)  # address just past this line
    line = next_line_ptr.to_bytes(2, "little") + body
    terminator = bytes(2)  # 0x0000: end-of-program sentinel
    image = line + terminator
    return len(image).to_bytes(2, "little") + image


def add_applesoft_hello(image: bytearray, command: str) -> None:
    payload = encode_applesoft_dos_command(command)
    _write_payload_as_file(image, "HELLO", FILE_TYPE_APPLESOFT, payload)


def main() -> None:
    args = sys.argv[1:]
    autoboot = "--autoboot" in args
    if autoboot:
        args.remove("--autoboot")

    if len(args) != 4:
        print(f"usage: {sys.argv[0]} [--autoboot] <template.dsk> <output.dsk> <binary.bin> <load_addr_hex>")
        print("  --autoboot: rewrite HELLO as a 1-line Applesoft launcher that BRUNs")
        print("              this binary, so it runs automatically on boot")
        sys.exit(1)

    template_path, out_path, bin_path, load_addr_hex = args
    load_addr = int(load_addr_hex, 16)

    image = bytearray(Path(template_path).read_bytes())
    assert len(image) == TRACKS * SECTORS_PER_TRACK * SECTOR_SIZE, "unexpected image size"

    code = Path(bin_path).read_bytes()
    filename = Path(bin_path).stem
    add_binary_file(image, filename, load_addr, code)

    if autoboot:
        remove_file(image, "HELLO")
        add_applesoft_hello(image, f"BRUN {filename.upper()}")

    Path(out_path).write_bytes(image)
    mode = " (autoboot)" if autoboot else ""
    print(f"wrote {out_path}: added {filename}{mode} ({len(code)} bytes) as DOS 3.3 binary file, load ${load_addr:04X}")


if __name__ == "__main__":
    main()
