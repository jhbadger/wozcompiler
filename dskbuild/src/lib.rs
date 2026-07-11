//! DOS 3.3 .dsk builder.
//!
//! Starts from an existing blank, formatted DOS 3.3 disk image (system
//! tracks 0-2 already contain the DOS boot loader/RWTS -- this tool does
//! not author that boot code) and adds/replaces files in the catalog and
//! free sector space. Mirrors what tools like AppleCommander do. The
//! template lives at dskbuild/templates/blank_dos33.dsk.
//!
//! Rust port of the verified `dskbuild/dos33.py` prototype; see that file's
//! history for the format details this was validated against (booted and
//! ran correctly in the Virtual ][ emulator).

pub const SECTOR_SIZE: usize = 256;
pub const SECTORS_PER_TRACK: u8 = 16;
pub const TRACKS: u8 = 35;

const VTOC_TRACK: u8 = 17;
const VTOC_SECTOR: u8 = 0;

const FILE_TYPE_APPLESOFT: u8 = 0x02;
const FILE_TYPE_BINARY: u8 = 0x04;
const DELETED_MARKER: u8 = 0xFF;

/// Fixed load address DOS uses for Applesoft programs.
const APPLESOFT_LOAD_ADDR: u16 = 0x0801;

pub type DskResult<T> = Result<T, String>;

fn data_tracks() -> Vec<u8> {
    let mut tracks: Vec<u8> = (18..TRACKS).collect();
    tracks.extend((3..=16).rev());
    tracks
}

fn sector_offset(track: u8, sector: u8) -> usize {
    (track as usize * SECTORS_PER_TRACK as usize + sector as usize) * SECTOR_SIZE
}

fn get_sector(image: &[u8], track: u8, sector: u8) -> Vec<u8> {
    let off = sector_offset(track, sector);
    image[off..off + SECTOR_SIZE].to_vec()
}

fn set_sector(image: &mut [u8], track: u8, sector: u8, data: &[u8]) {
    assert!(data.len() <= SECTOR_SIZE);
    let off = sector_offset(track, sector);
    image[off..off + data.len()].copy_from_slice(data);
    for b in &mut image[off + data.len()..off + SECTOR_SIZE] {
        *b = 0;
    }
}

fn bitmap_is_free(vtoc: &[u8], track: u8, sector: u8) -> bool {
    let base = 0x38 + track as usize * 4;
    let (byte, bit) = if sector < 8 {
        (vtoc[base + 1], sector)
    } else {
        (vtoc[base], sector - 8)
    };
    (byte & (1 << bit)) != 0
}

fn bitmap_set(vtoc: &mut [u8], track: u8, sector: u8, free: bool) {
    let base = 0x38 + track as usize * 4;
    let idx = if sector < 8 { base + 1 } else { base };
    let bit = if sector < 8 { sector } else { sector - 8 };
    if free {
        vtoc[idx] |= 1 << bit;
    } else {
        vtoc[idx] &= !(1 << bit);
    }
}

fn allocate_sectors(image: &mut [u8], count: usize) -> DskResult<Vec<(u8, u8)>> {
    let mut vtoc = get_sector(image, VTOC_TRACK, VTOC_SECTOR);
    let mut allocated = Vec::new();
    'outer: for track in data_tracks() {
        for sector in 0..SECTORS_PER_TRACK {
            if allocated.len() >= count {
                break 'outer;
            }
            if bitmap_is_free(&vtoc, track, sector) {
                bitmap_set(&mut vtoc, track, sector, false);
                allocated.push((track, sector));
            }
        }
    }
    if allocated.len() < count {
        return Err("not enough free sectors on disk".to_string());
    }
    set_sector(image, VTOC_TRACK, VTOC_SECTOR, &vtoc);
    Ok(allocated)
}

fn encode_filename(name: &str) -> [u8; 30] {
    let upper = name.to_uppercase();
    let raw = upper.as_bytes();
    let n = raw.len().min(30);
    let mut out = [0xA0u8; 30]; // 0xA0 = space with high bit set
    for i in 0..n {
        out[i] = raw[i] | 0x80;
    }
    out
}

fn find_free_catalog_slot(image: &[u8]) -> DskResult<(u8, u8, usize)> {
    let vtoc = get_sector(image, VTOC_TRACK, VTOC_SECTOR);
    let (mut track, mut sector) = (vtoc[1], vtoc[2]);
    while (track, sector) != (0, 0) {
        let cat = get_sector(image, track, sector);
        for i in 0..7 {
            let off = 0x0B + i * 35;
            if cat[off] == 0x00 {
                return Ok((track, sector, off));
            }
        }
        (track, sector) = (cat[1], cat[2]);
    }
    Err("catalog full".to_string())
}

/// Frees a file's sectors and marks its catalog entry deleted (DOS 3.3
/// convention: track byte -> 0xFF, original track saved in the last name
/// byte for undelete).
pub fn remove_file(image: &mut [u8], filename: &str) -> DskResult<()> {
    let target = filename.to_uppercase();
    let vtoc0 = get_sector(image, VTOC_TRACK, VTOC_SECTOR);
    let (mut cat_track, mut cat_sector) = (vtoc0[1], vtoc0[2]);
    while (cat_track, cat_sector) != (0, 0) {
        let mut cat = get_sector(image, cat_track, cat_sector);
        for i in 0..7 {
            let off = 0x0B + i * 35;
            let entry = &cat[off..off + 35];
            if entry[0] == 0x00 || entry[0] == DELETED_MARKER {
                continue;
            }
            let name: String = entry[3..33]
                .iter()
                .map(|&b| (b & 0x7F) as char)
                .collect::<String>()
                .trim_end()
                .to_string();
            if name != target {
                continue;
            }

            let (tsl_track0, tsl_sector0) = (entry[0], entry[1]);
            let mut vtoc = get_sector(image, VTOC_TRACK, VTOC_SECTOR);
            let (mut t, mut s) = (tsl_track0, tsl_sector0);
            while (t, s) != (0, 0) {
                let tsl = get_sector(image, t, s);
                bitmap_set(&mut vtoc, t, s, true);
                let mut j = 0x0C;
                while j + 1 < SECTOR_SIZE {
                    let (dt, ds) = (tsl[j], tsl[j + 1]);
                    if (dt, ds) != (0, 0) {
                        bitmap_set(&mut vtoc, dt, ds, true);
                    }
                    j += 2;
                }
                (t, s) = (tsl[1], tsl[2]);
            }
            set_sector(image, VTOC_TRACK, VTOC_SECTOR, &vtoc);

            let orig_track = cat[off];
            cat[off + 32] = orig_track;
            cat[off] = DELETED_MARKER;
            set_sector(image, cat_track, cat_sector, &cat);
            return Ok(());
        }
        (cat_track, cat_sector) = (cat[1], cat[2]);
    }
    Err(format!("file not found: {filename}"))
}

fn write_payload_as_file(
    image: &mut [u8],
    filename: &str,
    file_type: u8,
    payload: &[u8],
) -> DskResult<()> {
    let data_sector_count = payload.len().div_ceil(SECTOR_SIZE);
    if data_sector_count > 122 {
        return Err("multi-T/S-list-sector files not supported by this prototype".to_string());
    }

    let sectors = allocate_sectors(image, 1 + data_sector_count)?;
    let (tsl_track, tsl_sector) = sectors[0];
    let data_sectors = &sectors[1..];

    for (i, &(track, sector)) in data_sectors.iter().enumerate() {
        let start = i * SECTOR_SIZE;
        let end = (start + SECTOR_SIZE).min(payload.len());
        set_sector(image, track, sector, &payload[start..end]);
    }

    let mut tsl = vec![0u8; SECTOR_SIZE];
    for (i, &(track, sector)) in data_sectors.iter().enumerate() {
        tsl[0x0C + i * 2] = track;
        tsl[0x0C + i * 2 + 1] = sector;
    }
    set_sector(image, tsl_track, tsl_sector, &tsl);

    let (cat_track, cat_sector, off) = find_free_catalog_slot(image)?;
    let mut cat = get_sector(image, cat_track, cat_sector);
    let mut entry = [0u8; 35];
    entry[0] = tsl_track;
    entry[1] = tsl_sector;
    entry[2] = file_type;
    entry[3..33].copy_from_slice(&encode_filename(filename));
    let total_sectors = (1 + data_sector_count) as u16;
    entry[33] = (total_sectors & 0xFF) as u8;
    entry[34] = (total_sectors >> 8) as u8;
    cat[off..off + 35].copy_from_slice(&entry);
    set_sector(image, cat_track, cat_sector, &cat);
    Ok(())
}

/// Writes `code` as a DOS 3.3 binary (BSAVE/BRUN-style) file: a 4-byte
/// header (load address, length) followed by the raw bytes.
pub fn add_binary_file(
    image: &mut [u8],
    filename: &str,
    load_addr: u16,
    code: &[u8],
) -> DskResult<()> {
    let mut payload = Vec::with_capacity(4 + code.len());
    payload.extend_from_slice(&load_addr.to_le_bytes());
    payload.extend_from_slice(&(code.len() as u16).to_le_bytes());
    payload.extend_from_slice(code);
    write_payload_as_file(image, filename, FILE_TYPE_BINARY, &payload)
}

/// Builds a tiny tokenized Applesoft one-liner:
///   10 PRINT CHR$(4)"<command>"
/// which, saved as HELLO, DOS's Autostart ROM will LOAD+RUN on boot,
/// issuing `command` (e.g. "BRUN WOZTEST") as a DOS command.
///
/// Applesoft's end-of-program sentinel is a standalone next_line_ptr==0
/// word *after* the last line -- a line's own next_line_ptr must point to
/// that terminator's address, not be zero itself (zero there makes the
/// line invisible, i.e. an empty-looking program).
///
/// Only keyword tokens use the high-bit range (0x80+); quote marks and
/// string-literal contents are stored as plain 7-bit ASCII. (0xA2, which
/// a high-bit '"' would collide with, is actually the VTAB token.)
pub fn encode_applesoft_dos_command(command: &str) -> Vec<u8> {
    let mut tokens = Vec::new();
    tokens.push(0xBA); // PRINT token
    tokens.push(0x22); // opening quote (plain ASCII, not high-bit)
    tokens.push(0x04); // Ctrl-D: DOS command prefix
    for ch in command.to_uppercase().chars() {
        tokens.push(ch as u8); // plain ASCII inside string literal
    }
    tokens.push(0x22); // closing quote
    tokens.push(0x00); // end of statement

    let line_number: u16 = 10;
    let mut body = Vec::new();
    body.extend_from_slice(&line_number.to_le_bytes());
    body.extend_from_slice(&tokens);

    let next_line_ptr = APPLESOFT_LOAD_ADDR + 2 + body.len() as u16;
    let mut line = Vec::new();
    line.extend_from_slice(&next_line_ptr.to_le_bytes());
    line.extend_from_slice(&body);
    line.extend_from_slice(&[0u8, 0u8]); // end-of-program sentinel

    let mut out = Vec::new();
    out.extend_from_slice(&(line.len() as u16).to_le_bytes());
    out.extend_from_slice(&line);
    out
}

pub fn add_applesoft_hello(image: &mut [u8], command: &str) -> DskResult<()> {
    let payload = encode_applesoft_dos_command(command);
    write_payload_as_file(image, "HELLO", FILE_TYPE_APPLESOFT, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_round_trips() {
        let mut vtoc = vec![0u8; SECTOR_SIZE];
        assert!(!bitmap_is_free(&vtoc, 18, 5));
        bitmap_set(&mut vtoc, 18, 5, true);
        assert!(bitmap_is_free(&vtoc, 18, 5));
        bitmap_set(&mut vtoc, 18, 5, false);
        assert!(!bitmap_is_free(&vtoc, 18, 5));

        // sectors 8-15 live in the first bitmap byte, 0-7 in the second
        bitmap_set(&mut vtoc, 18, 14, true);
        assert!(bitmap_is_free(&vtoc, 18, 14));
        assert!(!bitmap_is_free(&vtoc, 18, 6));
    }

    #[test]
    fn filename_encoding_matches_known_bytes() {
        // Verified against the real BlankDOS.dsk template's HELLO entry.
        let enc = encode_filename("HELLO");
        assert_eq!(&enc[0..5], &[0xC8, 0xC5, 0xCC, 0xCC, 0xCF]);
        assert_eq!(enc[5], 0xA0);
        assert_eq!(enc[29], 0xA0);
    }

    #[test]
    fn applesoft_hello_matches_verified_bytes() {
        // Byte-for-byte match against what was hand-verified and
        // successfully booted in the Virtual ][ emulator.
        let payload = encode_applesoft_dos_command("BRUN WOZTEST");
        let expected: Vec<u8> = vec![
            0x17, 0x00, // length = 23
            0x16, 0x08, // next_line_ptr = $0816
            0x0A, 0x00, // line number 10
            0xBA, 0x22, 0x04, // PRINT "  ^D
            b'B', b'R', b'U', b'N', b' ', b'W', b'O', b'Z', b'T', b'E', b'S', b'T',
            0x22, 0x00, // closing quote, end of statement
            0x00, 0x00, // end-of-program sentinel
        ];
        assert_eq!(payload, expected);
    }
}
