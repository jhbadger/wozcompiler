//! Two-pass assembler: combines what ca65 (assemble) and ld65 (link)
//! would do into one step, since we always assemble a fixed, known set
//! of files into one flat binary (see module docs in lib.rs for why).
//!
//! Addressing-mode selection: for symbol-based operands, always chooses
//! Absolute/AbsoluteX/AbsoluteY (never ZeroPage) -- correct for every
//! symbol we ever define (all static storage lives at $8000+, never in
//! zero page), and sidesteps the classic two-pass "phase error" problem
//! (you can't know a zero-page-vs-absolute instruction's length until
//! you know the target's value, but you can't know some forward-declared
//! target's value until you've laid out the addresses that depend on
//! that length). For literal numeric operands, the value is known
//! immediately, so zero-page is selected normally when the value fits
//! and the mnemonic supports it. This is a deliberate, documented
//! simplification versus ca65's exact rules (which also consider literal
//! hex-digit-count forcing and backward-reference zero-page symbols) --
//! it doesn't affect any of our own source, which never uses zero page.

use std::collections::HashMap;

use crate::ast::*;
use crate::opcodes::{self, AddrMode};
use crate::parser;
use crate::token;

#[derive(Debug, Clone)]
pub struct AsmError {
    pub msg: String,
}

impl std::fmt::Display for AsmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.msg)
    }
}

fn err(msg: impl Into<String>) -> AsmError {
    AsmError { msg: msg.into() }
}

const BRANCH_MNEMONICS: &[&str] = &["BCC", "BCS", "BEQ", "BNE", "BPL", "BMI", "BVC", "BVS"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment {
    Code,
    Bss,
}

#[derive(Debug, Clone)]
struct Line {
    file: String,
    lineno: usize,
    label: Option<String>,
    content: Option<LineContent>,
}

/// A line annotated with the state (segment, scope, address) it was
/// assigned during pass 1, so pass 2 can revisit it without recomputing
/// control flow.
#[derive(Debug, Clone)]
struct AnnotatedLine {
    line: Line,
    segment: Segment,
    proc_scope: Option<String>,
    address: u16,
}

enum ExprKind {
    Literal(i64),
    SymbolBased,
}

fn expr_kind(e: &Expr) -> ExprKind {
    match e {
        Expr::Number(n) => ExprKind::Literal(*n),
        Expr::Symbol(_) => ExprKind::SymbolBased,
        Expr::Low(inner) => match expr_kind(inner) {
            ExprKind::Literal(v) => ExprKind::Literal(v & 0xFF),
            ExprKind::SymbolBased => ExprKind::SymbolBased,
        },
        Expr::High(inner) => match expr_kind(inner) {
            ExprKind::Literal(v) => ExprKind::Literal((v >> 8) & 0xFF),
            ExprKind::SymbolBased => ExprKind::SymbolBased,
        },
        Expr::Add(inner, n) => match expr_kind(inner) {
            ExprKind::Literal(v) => ExprKind::Literal(v + n),
            ExprKind::SymbolBased => ExprKind::SymbolBased,
        },
        Expr::Sub(inner, n) => match expr_kind(inner) {
            ExprKind::Literal(v) => ExprKind::Literal(v - n),
            ExprKind::SymbolBased => ExprKind::SymbolBased,
        },
    }
}

fn byte_len(items: &[ByteItem]) -> u16 {
    items
        .iter()
        .map(|it| match it {
            ByteItem::Str(s) => s.len() as u16,
            ByteItem::Expr(_) => 1,
        })
        .sum()
}

fn pick_zp_or_abs(mnemonic: &str, e: &Expr, zp_mode: AddrMode, abs_mode: AddrMode) -> Result<AddrMode, AsmError> {
    let supports_zp = opcodes::lookup(mnemonic, zp_mode).is_some();
    let supports_abs = opcodes::lookup(mnemonic, abs_mode).is_some();
    match expr_kind(e) {
        ExprKind::Literal(v) if supports_zp && (0..=255).contains(&v) => Ok(zp_mode),
        _ if supports_abs => Ok(abs_mode),
        _ if supports_zp => Ok(zp_mode),
        _ => Err(err(format!("{mnemonic}: no addressing mode fits this operand"))),
    }
}

fn resolve_addr_mode(mnemonic: &str, operand: &Operand) -> Result<AddrMode, AsmError> {
    let upper = mnemonic.to_ascii_uppercase();
    if BRANCH_MNEMONICS.contains(&upper.as_str()) {
        if let Operand::Address(_) = operand {
            return Ok(AddrMode::Relative);
        }
        return Err(err(format!("{mnemonic}: branch instructions take a plain address operand")));
    }
    match operand {
        Operand::None => Ok(AddrMode::Implied),
        Operand::Accumulator => Ok(AddrMode::Accumulator),
        Operand::Immediate(_) => Ok(AddrMode::Immediate),
        Operand::Indirect(_) => Ok(AddrMode::Indirect),
        Operand::IndirectX(_) => Ok(AddrMode::IndirectX),
        Operand::IndirectY(_) => Ok(AddrMode::IndirectY),
        Operand::Address(e) => pick_zp_or_abs(mnemonic, e, AddrMode::ZeroPage, AddrMode::Absolute),
        Operand::AddressX(e) => pick_zp_or_abs(mnemonic, e, AddrMode::ZeroPageX, AddrMode::AbsoluteX),
        Operand::AddressY(e) => pick_zp_or_abs(mnemonic, e, AddrMode::ZeroPageY, AddrMode::AbsoluteY),
    }
}

fn operand_expr(operand: &Operand) -> Option<&Expr> {
    match operand {
        Operand::None | Operand::Accumulator => None,
        Operand::Immediate(e)
        | Operand::Address(e)
        | Operand::AddressX(e)
        | Operand::AddressY(e)
        | Operand::Indirect(e)
        | Operand::IndirectX(e)
        | Operand::IndirectY(e) => Some(e),
    }
}

pub struct Assembler {
    code_org: u16,
    bss_org: u16,
    global_symbols: HashMap<String, u16>,
    proc_locals: HashMap<String, HashMap<String, u16>>,
    code_bytes: Vec<u8>,
}

impl Assembler {
    pub fn new(code_org: u16, bss_org: u16) -> Self {
        Assembler {
            code_org,
            bss_org,
            global_symbols: HashMap::new(),
            proc_locals: HashMap::new(),
            code_bytes: Vec::new(),
        }
    }

    fn define_symbol(&mut self, name: &str, value: u16, scope: &Option<String>) {
        match scope {
            Some(proc_name) => {
                self.proc_locals
                    .entry(proc_name.clone())
                    .or_default()
                    .insert(name.to_string(), value);
            }
            None => {
                self.global_symbols.insert(name.to_string(), value);
            }
        }
    }

    fn resolve_symbol(&self, name: &str, scope: &Option<String>) -> Option<u16> {
        if let Some(proc_name) = scope {
            if let Some(v) = self.proc_locals.get(proc_name).and_then(|locals| locals.get(name)) {
                return Some(*v);
            }
        }
        self.global_symbols.get(name).copied()
    }

    fn resolve_expr(&self, e: &Expr, scope: &Option<String>) -> Result<i64, AsmError> {
        match e {
            Expr::Number(n) => Ok(*n),
            Expr::Symbol(s) => self
                .resolve_symbol(s, scope)
                .map(|v| v as i64)
                .ok_or_else(|| err(format!("undefined symbol '{s}'"))),
            Expr::Low(inner) => Ok(self.resolve_expr(inner, scope)? & 0xFF),
            Expr::High(inner) => Ok((self.resolve_expr(inner, scope)? >> 8) & 0xFF),
            Expr::Add(inner, n) => Ok(self.resolve_expr(inner, scope)? + n),
            Expr::Sub(inner, n) => Ok(self.resolve_expr(inner, scope)? - n),
        }
    }

    pub fn assemble(mut self, files: &[(&str, &str)]) -> Result<Vec<u8>, AsmError> {
        let lines = Self::parse_all(files)?;
        let annotated = self.pass1(lines)?;
        self.pass2(&annotated)?;
        Ok(self.code_bytes)
    }

    fn parse_all(files: &[(&str, &str)]) -> Result<Vec<Line>, AsmError> {
        let mut out = Vec::new();
        for (fname, source) in files {
            for (lineno, raw_line) in source.lines().enumerate() {
                let stripped = token::strip_comment(raw_line);
                if stripped.trim().is_empty() {
                    continue;
                }
                let tokens = token::tokenize_line(stripped)
                    .map_err(|e| err(format!("{fname}:{}: {e}", lineno + 1)))?;
                if tokens.is_empty() {
                    continue;
                }
                let parsed = parser::parse_line(&tokens)
                    .map_err(|e| err(format!("{fname}:{}: {e}", lineno + 1)))?;
                out.push(Line {
                    file: fname.to_string(),
                    lineno: lineno + 1,
                    label: parsed.label,
                    content: parsed.content,
                });
            }
        }
        Ok(out)
    }

    fn pass1(&mut self, lines: Vec<Line>) -> Result<Vec<AnnotatedLine>, AsmError> {
        let mut segment = Segment::Code;
        let mut proc_scope: Option<String> = None;
        let mut code_addr = self.code_org;
        let mut bss_addr = self.bss_org;
        let mut out = Vec::with_capacity(lines.len());
        let mut deferred_assignments: Vec<(String, Expr, Option<String>, Line)> = Vec::new();

        for line in lines {
            let cur_addr = match segment {
                Segment::Code => code_addr,
                Segment::Bss => bss_addr,
            };

            if let Some(label) = &line.label {
                self.define_symbol(label, cur_addr, &proc_scope);
            }

            let mut advance: u16 = 0;
            if let Some(content) = &line.content {
                match content {
                    LineContent::Directive(Directive::SetCpu(cpu)) => {
                        if cpu != "6502" {
                            return Err(self.loc_err(&line, format!("unsupported .setcpu \"{cpu}\" (only \"6502\")")));
                        }
                    }
                    LineContent::Directive(Directive::Segment(name)) => {
                        segment = match name.as_str() {
                            "CODE" => Segment::Code,
                            "BSS" => Segment::Bss,
                            other => return Err(self.loc_err(&line, format!("unknown segment \"{other}\"" ))),
                        };
                    }
                    LineContent::Directive(Directive::Proc(name)) => {
                        if proc_scope.is_some() {
                            return Err(self.loc_err(&line, "nested .proc is not supported"));
                        }
                        // .proc NAME implicitly defines NAME as a global
                        // label at the current address, equivalent to a
                        // `NAME:` line right before entering the scope --
                        // this is what makes `JSR name` resolve.
                        self.define_symbol(name, cur_addr, &None);
                        proc_scope = Some(name.clone());
                    }
                    LineContent::Directive(Directive::EndProc) => {
                        if proc_scope.is_none() {
                            return Err(self.loc_err(&line, ".endproc without matching .proc"));
                        }
                        proc_scope = None;
                    }
                    LineContent::Directive(Directive::Export(_)) => {}
                    LineContent::Directive(Directive::Import(_)) => {}
                    LineContent::Directive(Directive::Byte(items)) => {
                        advance = byte_len(items);
                    }
                    LineContent::Directive(Directive::Res(e)) => {
                        let n = self.resolve_expr(e, &proc_scope).map_err(|e| self.loc_err(&line, e.msg))?;
                        advance = n as u16;
                    }
                    LineContent::Assignment { name, expr } => {
                        // Deferred rather than resolved immediately: our
                        // own codegen emits proc-local aliases (e.g.
                        // `pitch = beep_pitch`) *before* the BSS
                        // reservation they point to (functions come
                        // before the trailing BSS segment in the
                        // generated file), so the target often isn't
                        // defined yet at this point in the pass.
                        deferred_assignments.push((name.clone(), expr.clone(), proc_scope.clone(), line.clone()));
                    }
                    LineContent::Instruction { mnemonic, operand } => {
                        let mode = resolve_addr_mode(mnemonic, operand).map_err(|e| self.loc_err(&line, e.msg))?;
                        advance = mode.instr_len();
                    }
                }
            }

            out.push(AnnotatedLine {
                address: cur_addr,
                segment,
                proc_scope: proc_scope.clone(),
                line,
            });

            match segment {
                Segment::Code => code_addr += advance,
                Segment::Bss => bss_addr += advance,
            }
        }

        for (name, expr, scope, line) in deferred_assignments {
            let v = self.resolve_expr(&expr, &scope).map_err(|e| self.loc_err(&line, e.msg))?;
            self.define_symbol(&name, v as u16, &scope);
        }

        Ok(out)
    }

    fn pass2(&mut self, lines: &[AnnotatedLine]) -> Result<(), AsmError> {
        for al in lines {
            if al.segment != Segment::Code {
                continue;
            }
            let Some(content) = &al.line.content else { continue };
            match content {
                LineContent::Directive(Directive::Byte(items)) => {
                    for item in items {
                        match item {
                            ByteItem::Str(s) => self.code_bytes.extend(s.bytes()),
                            ByteItem::Expr(e) => {
                                let v = self
                                    .resolve_expr(e, &al.proc_scope)
                                    .map_err(|e| self.loc_err(&al.line, e.msg))?;
                                self.code_bytes.push((v & 0xFF) as u8);
                            }
                        }
                    }
                }
                LineContent::Instruction { mnemonic, operand } => {
                    self.emit_instruction(mnemonic, operand, al)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn emit_instruction(&mut self, mnemonic: &str, operand: &Operand, al: &AnnotatedLine) -> Result<(), AsmError> {
        let mode = resolve_addr_mode(mnemonic, operand).map_err(|e| self.loc_err(&al.line, e.msg))?;
        let opcode = opcodes::lookup(mnemonic, mode)
            .ok_or_else(|| self.loc_err(&al.line, format!("{mnemonic}: no encoding for addressing mode {mode:?}")))?;

        let value = match operand_expr(operand) {
            Some(e) => self.resolve_expr(e, &al.proc_scope).map_err(|err| self.loc_err(&al.line, err.msg))?,
            None => 0,
        };

        self.code_bytes.push(opcode);
        match mode {
            AddrMode::Implied | AddrMode::Accumulator => {}
            AddrMode::Immediate
            | AddrMode::ZeroPage
            | AddrMode::ZeroPageX
            | AddrMode::ZeroPageY
            | AddrMode::IndirectX
            | AddrMode::IndirectY => {
                if !(0..=0xFF).contains(&value) {
                    return Err(self.loc_err(&al.line, format!("operand ${value:X} does not fit in a byte")));
                }
                self.code_bytes.push((value & 0xFF) as u8);
            }
            AddrMode::Absolute | AddrMode::AbsoluteX | AddrMode::AbsoluteY | AddrMode::Indirect => {
                self.code_bytes.push((value & 0xFF) as u8);
                self.code_bytes.push(((value >> 8) & 0xFF) as u8);
            }
            AddrMode::Relative => {
                let next_instr_addr = al.address as i32 + 2;
                let disp = value as i32 - next_instr_addr;
                if !(-128..=127).contains(&disp) {
                    return Err(self.loc_err(
                        &al.line,
                        format!("branch target out of range ({disp} bytes; must be -128..127)"),
                    ));
                }
                self.code_bytes.push(disp as i8 as u8);
            }
        }
        Ok(())
    }

    fn loc_err(&self, line: &Line, msg: impl Into<String>) -> AsmError {
        err(format!("{}:{}: {}", line.file, line.lineno, msg.into()))
    }
}

pub fn assemble(files: &[(&str, &str)], code_org: u16, bss_org: u16) -> Result<Vec<u8>, AsmError> {
    Assembler::new(code_org, bss_org).assemble(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_simple_program() {
        let src = r#"
.setcpu "6502"
.segment "CODE"
start:
    lda #$41
    jsr print
    rts
print:
    rts
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        // start=$6000: lda#(2B)=$6000-1, jsr(3B)=$6002-4, rts=$6005, print=$6006
        assert_eq!(bytes, vec![0xA9, 0x41, 0x20, 0x06, 0x60, 0x60, 0x60]);
    }

    #[test]
    fn proc_name_is_a_callable_global_label() {
        // .proc NAME must implicitly define NAME as a global label at
        // that address -- this is what our own codegen relies on for
        // `JSR main` etc. to resolve.
        let src = r#"
.segment "CODE"
start:
    jsr main
    rts
.proc main
    rts
.endproc
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        // main is at $6004 (right after the 3-byte JSR + 1-byte RTS)
        assert_eq!(bytes, vec![0x20, 0x04, 0x60, 0x60, 0x60]);
    }

    #[test]
    fn resolves_forward_reference_absolute() {
        let src = r#"
.segment "CODE"
start:
    jmp target
target:
    rts
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        // JMP $6003 (target is right after the 3-byte JMP instruction)
        assert_eq!(bytes, vec![0x4C, 0x03, 0x60, 0x60]);
    }

    #[test]
    fn relative_branch_forward_and_backward() {
        let src = r#"
.segment "CODE"
loop:
    nop
    bne loop
    beq done
done:
    rts
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        // NOP; BNE loop (back 3: disp = -3); BEQ done (fwd 0: disp = 0); RTS
        assert_eq!(bytes, vec![0xEA, 0xD0, (-3i8) as u8, 0xF0, 0x00, 0x60]);
    }

    #[test]
    fn proc_scoping_shadows_correctly() {
        let src = r#"
.segment "CODE"
.proc foo
pitch = foo_pitch
    lda pitch
    rts
.endproc
.proc bar
pitch = bar_pitch
    lda pitch
    rts
.endproc
.segment "BSS"
foo_pitch: .res 1
bar_pitch: .res 1
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        // foo_pitch = $8000, bar_pitch = $8001
        assert_eq!(
            bytes,
            vec![0xAD, 0x00, 0x80, 0x60, 0xAD, 0x01, 0x80, 0x60]
        );
    }

    #[test]
    fn bss_reserves_address_space_without_emitting_bytes() {
        let src = r#"
.segment "CODE"
start:
    lda value
    rts
.segment "BSS"
value: .res 1
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        assert_eq!(bytes, vec![0xAD, 0x00, 0x80, 0x60]);
    }

    #[test]
    fn byte_directive_with_string_and_numbers() {
        let src = r#"
.segment "CODE"
    .byte "HI", 0, $FF
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        assert_eq!(bytes, vec![b'H', b'I', 0x00, 0xFF]);
    }

    #[test]
    fn self_modifying_offset_patch_pattern() {
        // Mirrors the runtime/*.s pattern: patch the operand bytes of a
        // later instruction via label+1 / label+2.
        let src = r#"
.segment "CODE"
start:
    lda #$00
    sta patch+1
patch:
    lda $ffff
    rts
"#;
        let bytes = assemble(&[("t.s", src)], 0x6000, 0x8000).unwrap();
        // patch label is at $6005 (after the first 5 bytes)
        assert_eq!(bytes, vec![0xA9, 0x00, 0x8D, 0x06, 0x60, 0xAD, 0xFF, 0xFF, 0x60]);
    }

    #[test]
    fn out_of_range_branch_errors() {
        let mut src = String::from(".segment \"CODE\"\nstart:\n    beq target\n");
        for _ in 0..200 {
            src.push_str("    nop\n");
        }
        src.push_str("target:\n    rts\n");
        let result = assemble(&[("t.s", &src)], 0x6000, 0x8000);
        assert!(result.is_err());
        assert!(result.unwrap_err().msg.contains("out of range"));
    }

    #[test]
    fn multiple_files_concatenate_code_segment() {
        let f1 = ".segment \"CODE\"\nstart:\n    jsr helper\n    rts\n";
        let f2 = ".segment \"CODE\"\nhelper:\n    rts\n";
        let bytes = assemble(&[("f1.s", f1), ("f2.s", f2)], 0x6000, 0x8000).unwrap();
        // helper is at $6004 (after JSR+RTS = 4 bytes from f1)
        assert_eq!(bytes, vec![0x20, 0x04, 0x60, 0x60, 0x60]);
    }
}
