//! The official NMOS 6502 instruction set: mnemonic x addressing mode ->
//! opcode byte. Illegal/undocumented opcodes are out of scope, matching
//! ca65's default `.setcpu "6502"` behavior.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddrMode {
    Implied,
    Accumulator,
    Immediate,
    ZeroPage,
    ZeroPageX,
    ZeroPageY,
    Absolute,
    AbsoluteX,
    AbsoluteY,
    Indirect,
    IndirectX,
    IndirectY,
    Relative,
}

impl AddrMode {
    /// Byte length of an instruction using this addressing mode (opcode
    /// byte plus operand bytes). Always fixed regardless of the specific
    /// mnemonic.
    pub fn instr_len(self) -> u16 {
        match self {
            AddrMode::Implied | AddrMode::Accumulator => 1,
            AddrMode::Immediate
            | AddrMode::ZeroPage
            | AddrMode::ZeroPageX
            | AddrMode::ZeroPageY
            | AddrMode::IndirectX
            | AddrMode::IndirectY
            | AddrMode::Relative => 2,
            AddrMode::Absolute | AddrMode::AbsoluteX | AddrMode::AbsoluteY | AddrMode::Indirect => 3,
        }
    }
}

/// (MNEMONIC, mode, opcode byte). Mnemonics are stored uppercase; lookup
/// should uppercase its input first.
static OPCODES: &[(&str, AddrMode, u8)] = &[
    ("ADC", AddrMode::Immediate, 0x69),
    ("ADC", AddrMode::ZeroPage, 0x65),
    ("ADC", AddrMode::ZeroPageX, 0x75),
    ("ADC", AddrMode::Absolute, 0x6D),
    ("ADC", AddrMode::AbsoluteX, 0x7D),
    ("ADC", AddrMode::AbsoluteY, 0x79),
    ("ADC", AddrMode::IndirectX, 0x61),
    ("ADC", AddrMode::IndirectY, 0x71),
    ("AND", AddrMode::Immediate, 0x29),
    ("AND", AddrMode::ZeroPage, 0x25),
    ("AND", AddrMode::ZeroPageX, 0x35),
    ("AND", AddrMode::Absolute, 0x2D),
    ("AND", AddrMode::AbsoluteX, 0x3D),
    ("AND", AddrMode::AbsoluteY, 0x39),
    ("AND", AddrMode::IndirectX, 0x21),
    ("AND", AddrMode::IndirectY, 0x31),
    ("ASL", AddrMode::Accumulator, 0x0A),
    ("ASL", AddrMode::ZeroPage, 0x06),
    ("ASL", AddrMode::ZeroPageX, 0x16),
    ("ASL", AddrMode::Absolute, 0x0E),
    ("ASL", AddrMode::AbsoluteX, 0x1E),
    ("BCC", AddrMode::Relative, 0x90),
    ("BCS", AddrMode::Relative, 0xB0),
    ("BEQ", AddrMode::Relative, 0xF0),
    ("BIT", AddrMode::ZeroPage, 0x24),
    ("BIT", AddrMode::Absolute, 0x2C),
    ("BMI", AddrMode::Relative, 0x30),
    ("BNE", AddrMode::Relative, 0xD0),
    ("BPL", AddrMode::Relative, 0x10),
    ("BRK", AddrMode::Implied, 0x00),
    ("BVC", AddrMode::Relative, 0x50),
    ("BVS", AddrMode::Relative, 0x70),
    ("CLC", AddrMode::Implied, 0x18),
    ("CLD", AddrMode::Implied, 0xD8),
    ("CLI", AddrMode::Implied, 0x58),
    ("CLV", AddrMode::Implied, 0xB8),
    ("CMP", AddrMode::Immediate, 0xC9),
    ("CMP", AddrMode::ZeroPage, 0xC5),
    ("CMP", AddrMode::ZeroPageX, 0xD5),
    ("CMP", AddrMode::Absolute, 0xCD),
    ("CMP", AddrMode::AbsoluteX, 0xDD),
    ("CMP", AddrMode::AbsoluteY, 0xD9),
    ("CMP", AddrMode::IndirectX, 0xC1),
    ("CMP", AddrMode::IndirectY, 0xD1),
    ("CPX", AddrMode::Immediate, 0xE0),
    ("CPX", AddrMode::ZeroPage, 0xE4),
    ("CPX", AddrMode::Absolute, 0xEC),
    ("CPY", AddrMode::Immediate, 0xC0),
    ("CPY", AddrMode::ZeroPage, 0xC4),
    ("CPY", AddrMode::Absolute, 0xCC),
    ("DEC", AddrMode::ZeroPage, 0xC6),
    ("DEC", AddrMode::ZeroPageX, 0xD6),
    ("DEC", AddrMode::Absolute, 0xCE),
    ("DEC", AddrMode::AbsoluteX, 0xDE),
    ("DEX", AddrMode::Implied, 0xCA),
    ("DEY", AddrMode::Implied, 0x88),
    ("EOR", AddrMode::Immediate, 0x49),
    ("EOR", AddrMode::ZeroPage, 0x45),
    ("EOR", AddrMode::ZeroPageX, 0x55),
    ("EOR", AddrMode::Absolute, 0x4D),
    ("EOR", AddrMode::AbsoluteX, 0x5D),
    ("EOR", AddrMode::AbsoluteY, 0x59),
    ("EOR", AddrMode::IndirectX, 0x41),
    ("EOR", AddrMode::IndirectY, 0x51),
    ("INC", AddrMode::ZeroPage, 0xE6),
    ("INC", AddrMode::ZeroPageX, 0xF6),
    ("INC", AddrMode::Absolute, 0xEE),
    ("INC", AddrMode::AbsoluteX, 0xFE),
    ("INX", AddrMode::Implied, 0xE8),
    ("INY", AddrMode::Implied, 0xC8),
    ("JMP", AddrMode::Absolute, 0x4C),
    ("JMP", AddrMode::Indirect, 0x6C),
    ("JSR", AddrMode::Absolute, 0x20),
    ("LDA", AddrMode::Immediate, 0xA9),
    ("LDA", AddrMode::ZeroPage, 0xA5),
    ("LDA", AddrMode::ZeroPageX, 0xB5),
    ("LDA", AddrMode::Absolute, 0xAD),
    ("LDA", AddrMode::AbsoluteX, 0xBD),
    ("LDA", AddrMode::AbsoluteY, 0xB9),
    ("LDA", AddrMode::IndirectX, 0xA1),
    ("LDA", AddrMode::IndirectY, 0xB1),
    ("LDX", AddrMode::Immediate, 0xA2),
    ("LDX", AddrMode::ZeroPage, 0xA6),
    ("LDX", AddrMode::ZeroPageY, 0xB6),
    ("LDX", AddrMode::Absolute, 0xAE),
    ("LDX", AddrMode::AbsoluteY, 0xBE),
    ("LDY", AddrMode::Immediate, 0xA0),
    ("LDY", AddrMode::ZeroPage, 0xA4),
    ("LDY", AddrMode::ZeroPageX, 0xB4),
    ("LDY", AddrMode::Absolute, 0xAC),
    ("LDY", AddrMode::AbsoluteX, 0xBC),
    ("LSR", AddrMode::Accumulator, 0x4A),
    ("LSR", AddrMode::ZeroPage, 0x46),
    ("LSR", AddrMode::ZeroPageX, 0x56),
    ("LSR", AddrMode::Absolute, 0x4E),
    ("LSR", AddrMode::AbsoluteX, 0x5E),
    ("NOP", AddrMode::Implied, 0xEA),
    ("ORA", AddrMode::Immediate, 0x09),
    ("ORA", AddrMode::ZeroPage, 0x05),
    ("ORA", AddrMode::ZeroPageX, 0x15),
    ("ORA", AddrMode::Absolute, 0x0D),
    ("ORA", AddrMode::AbsoluteX, 0x1D),
    ("ORA", AddrMode::AbsoluteY, 0x19),
    ("ORA", AddrMode::IndirectX, 0x01),
    ("ORA", AddrMode::IndirectY, 0x11),
    ("PHA", AddrMode::Implied, 0x48),
    ("PHP", AddrMode::Implied, 0x08),
    ("PLA", AddrMode::Implied, 0x68),
    ("PLP", AddrMode::Implied, 0x28),
    ("ROL", AddrMode::Accumulator, 0x2A),
    ("ROL", AddrMode::ZeroPage, 0x26),
    ("ROL", AddrMode::ZeroPageX, 0x36),
    ("ROL", AddrMode::Absolute, 0x2E),
    ("ROL", AddrMode::AbsoluteX, 0x3E),
    ("ROR", AddrMode::Accumulator, 0x6A),
    ("ROR", AddrMode::ZeroPage, 0x66),
    ("ROR", AddrMode::ZeroPageX, 0x76),
    ("ROR", AddrMode::Absolute, 0x6E),
    ("ROR", AddrMode::AbsoluteX, 0x7E),
    ("RTI", AddrMode::Implied, 0x40),
    ("RTS", AddrMode::Implied, 0x60),
    ("SBC", AddrMode::Immediate, 0xE9),
    ("SBC", AddrMode::ZeroPage, 0xE5),
    ("SBC", AddrMode::ZeroPageX, 0xF5),
    ("SBC", AddrMode::Absolute, 0xED),
    ("SBC", AddrMode::AbsoluteX, 0xFD),
    ("SBC", AddrMode::AbsoluteY, 0xF9),
    ("SBC", AddrMode::IndirectX, 0xE1),
    ("SBC", AddrMode::IndirectY, 0xF1),
    ("SEC", AddrMode::Implied, 0x38),
    ("SED", AddrMode::Implied, 0xF8),
    ("SEI", AddrMode::Implied, 0x78),
    ("STA", AddrMode::ZeroPage, 0x85),
    ("STA", AddrMode::ZeroPageX, 0x95),
    ("STA", AddrMode::Absolute, 0x8D),
    ("STA", AddrMode::AbsoluteX, 0x9D),
    ("STA", AddrMode::AbsoluteY, 0x99),
    ("STA", AddrMode::IndirectX, 0x81),
    ("STA", AddrMode::IndirectY, 0x91),
    ("STX", AddrMode::ZeroPage, 0x86),
    ("STX", AddrMode::ZeroPageY, 0x96),
    ("STX", AddrMode::Absolute, 0x8E),
    ("STY", AddrMode::ZeroPage, 0x84),
    ("STY", AddrMode::ZeroPageX, 0x94),
    ("STY", AddrMode::Absolute, 0x8C),
    ("TAX", AddrMode::Implied, 0xAA),
    ("TAY", AddrMode::Implied, 0xA8),
    ("TSX", AddrMode::Implied, 0xBA),
    ("TXA", AddrMode::Implied, 0x8A),
    ("TXS", AddrMode::Implied, 0x9A),
    ("TYA", AddrMode::Implied, 0x98),
];

/// Looks up the opcode byte for a mnemonic + addressing mode. Mnemonic
/// lookup is case-insensitive.
pub fn lookup(mnemonic: &str, mode: AddrMode) -> Option<u8> {
    let upper = mnemonic.to_ascii_uppercase();
    OPCODES
        .iter()
        .find(|(m, md, _)| *m == upper && *md == mode)
        .map(|(_, _, op)| *op)
}

/// True if `mnemonic` is a recognized instruction (in any addressing mode).
pub fn is_mnemonic(mnemonic: &str) -> bool {
    let upper = mnemonic.to_ascii_uppercase();
    OPCODES.iter().any(|(m, _, _)| *m == upper)
}

/// All addressing modes `mnemonic` supports, for error messages.
pub fn modes_for(mnemonic: &str) -> Vec<AddrMode> {
    let upper = mnemonic.to_ascii_uppercase();
    OPCODES
        .iter()
        .filter(|(m, _, _)| *m == upper)
        .map(|(_, md, _)| *md)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_entries() {
        let mut seen = std::collections::HashSet::new();
        for (m, mode, _) in OPCODES {
            assert!(seen.insert((*m, *mode)), "duplicate entry for {m} {mode:?}");
        }
    }

    #[test]
    fn no_duplicate_opcode_bytes() {
        let mut seen = std::collections::HashMap::new();
        for (m, mode, op) in OPCODES {
            if let Some(prev) = seen.insert(*op, (*m, *mode)) {
                panic!("opcode ${op:02X} used by both {prev:?} and {:?}", (*m, *mode));
            }
        }
    }

    #[test]
    fn exactly_151_official_opcodes() {
        // Sanity check against the well-known total count of legal NMOS
        // 6502 opcodes (256 possible byte values, 151 are defined,
        // 105 are illegal/undocumented and intentionally excluded).
        assert_eq!(OPCODES.len(), 151);
    }
}
