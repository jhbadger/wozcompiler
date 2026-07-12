//! AST -> ca65 assembly codegen, v1 scope: `byte`/`bool` only (`int` is
//! parsed but rejected here -- 16-bit arithmetic is deferred rather than
//! shipped half-correct).
//!
//! Memory model: functions are non-recursive, so every global, parameter,
//! and local variable gets its own fixed static storage address (no stack
//! frames needed). Each function is emitted as a ca65 `.proc`, which opens
//! a lexical scope; inside it we alias each param/local's plain name to
//! its mangled `<func>_<name>` storage label, so both our own codegen and
//! raw text from `asm { ... }` blocks can refer to it by its plain .woz
//! name and have ca65 resolve it correctly (shadowing any global of the
//! same name).
//!
//! Expression evaluation always leaves its result in the accumulator (A).
//! Binary operators use a small set of depth-indexed scratch bytes
//! (`wozc_tmp0`, `wozc_tmp1`, ...) as a compile-time-allocated operand
//! stack -- sufficient since expressions in practice are shallow.

use std::collections::{HashMap, HashSet};

use crate::ast::*;

const MAX_TEMP_DEPTH: usize = 16;

/// Builtin functions backed by hand-written routines in runtime/*.s,
/// always linked into every compiled program. Registered into the same
/// `func_sigs` table as user functions, so `Expr::Call` codegen (JSR +
/// param-store) needs no special-casing -- only these signatures and the
/// `.import` list below know about them.
fn builtins() -> Vec<(&'static str, Vec<(&'static str, Type)>)> {
    vec![
        ("gr", vec![]),
        ("color", vec![("c", Type::Byte)]),
        ("plot", vec![("x", Type::Byte), ("y", Type::Byte)]),
        (
            "hlin",
            vec![("x1", Type::Byte), ("x2", Type::Byte), ("y", Type::Byte)],
        ),
        (
            "vlin",
            vec![("y1", Type::Byte), ("y2", Type::Byte), ("x", Type::Byte)],
        ),
        ("cls", vec![("c", Type::Byte)]),
        ("hgr", vec![]),
        ("hclear", vec![]),
        ("hcolor", vec![("c", Type::Byte)]),
        ("hplot", vec![("x", Type::Byte), ("y", Type::Byte)]),
        ("hscreen", vec![("page", Type::Byte)]),
        (
            "hline",
            vec![
                ("x1", Type::Byte),
                ("y1", Type::Byte),
                ("x2", Type::Byte),
                ("y2", Type::Byte),
            ],
        ),
        ("beep", vec![("freq", Type::Byte), ("duration", Type::Byte)]),
        (
            "sprite_draw",
            vec![
                ("x", Type::Byte),
                ("y", Type::Byte),
                ("sprite_lo", Type::Byte),
                ("sprite_hi", Type::Byte),
                ("savebuf_lo", Type::Byte),
                ("savebuf_hi", Type::Byte),
            ],
        ),
        (
            "sprite_erase",
            vec![
                ("x", Type::Byte),
                ("y", Type::Byte),
                ("sprite_lo", Type::Byte),
                ("sprite_hi", Type::Byte),
                ("savebuf_lo", Type::Byte),
                ("savebuf_hi", Type::Byte),
            ],
        ),
        (
            "sprite_hdraw",
            vec![
                ("x", Type::Byte),
                ("y", Type::Byte),
                ("sprite_lo", Type::Byte),
                ("sprite_hi", Type::Byte),
                ("savebuf_lo", Type::Byte),
                ("savebuf_hi", Type::Byte),
            ],
        ),
        (
            "sprite_herase",
            vec![
                ("x", Type::Byte),
                ("y", Type::Byte),
                ("sprite_lo", Type::Byte),
                ("sprite_hi", Type::Byte),
                ("savebuf_lo", Type::Byte),
                ("savebuf_hi", Type::Byte),
            ],
        ),
    ]
}

pub fn generate(program: &Program) -> Result<String, String> {
    let mut cg = Codegen::new();
    cg.run(program)?;
    Ok(cg.finish())
}

struct Codegen {
    code: String,
    /// Compile-time-constant data (currently: global array literals),
    /// emitted as `.byte` tables at the end of the CODE segment. Kept
    /// separate from `code` so it can be appended after every function
    /// and the runtime helpers, never in a straight-line fall-through
    /// path (every function/entry routine ends in RTS, so nothing ever
    /// executes into this data).
    rodata: String,
    bss: String,
    label_counter: usize,
    temp_depth: usize,
    current_func: String,
    reserved_in_func: HashSet<String>,
    func_sigs: HashMap<String, Vec<(String, Type)>>,
    builtin_names: HashSet<String>,
}

impl Codegen {
    fn new() -> Self {
        Codegen {
            code: String::new(),
            rodata: String::new(),
            bss: String::new(),
            label_counter: 0,
            temp_depth: 0,
            current_func: String::new(),
            reserved_in_func: HashSet::new(),
            func_sigs: HashMap::new(),
            builtin_names: HashSet::new(),
        }
    }

    fn finish(self) -> String {
        let mut imports = String::new();
        for (name, params) in builtins() {
            imports.push_str(&format!(".import {name}\n"));
            for (pname, _) in &params {
                imports.push_str(&format!(".import {name}_{pname}\n"));
            }
        }
        format!(
            "{imports}\n.setcpu \"6502\"\n\n.segment \"CODE\"\n\nstart:\n{}{}\n.segment \"BSS\"\n{}",
            self.code, self.rodata, self.bss
        )
    }

    // ---- emission helpers ----

    fn line(&mut self, s: impl AsRef<str>) {
        self.code.push_str("    ");
        self.code.push_str(s.as_ref());
        self.code.push('\n');
    }

    fn raw(&mut self, s: &str) {
        self.code.push_str(s);
        self.code.push('\n');
    }

    fn label(&mut self, name: &str) {
        self.code.push_str(name);
        self.code.push_str(":\n");
    }

    fn new_label(&mut self) -> String {
        let n = self.label_counter;
        self.label_counter += 1;
        format!("L{n}")
    }

    fn reserve_bss(&mut self, label: &str, size: usize) {
        self.bss.push_str(&format!("{label}: .res {size}\n"));
    }

    /// Emits a global array-literal initializer as `.byte` data in the
    /// CODE segment. Elements must be integer literals (a compile-time
    /// constant subset) -- ca65/asm6502 `.byte` operands must be
    /// resolvable at assembly time, and this is the only case our
    /// language actually needs (sprite/table data), so a general
    /// constant-folding expression evaluator isn't worth building yet.
    fn emit_array_literal_global(&mut self, vd: &VarDecl, items: &[Expr]) -> Result<(), String> {
        let Type::Array(inner, declared_len) = &vd.ty else {
            return Err(format!(
                "'{}': array-literal initializer requires an array type",
                vd.name
            ));
        };
        if !matches!(inner.as_ref(), Type::Byte | Type::Bool) {
            return Err(format!(
                "'{}': array-literal initializers only support byte/bool element types",
                vd.name
            ));
        }
        if items.len() != *declared_len {
            return Err(format!(
                "'{}': array literal has {} element(s), but the declared size is {}",
                vd.name,
                items.len(),
                declared_len
            ));
        }
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Expr::IntLiteral(v) => values.push((*v as i64) & 0xFF),
                _ => {
                    return Err(format!(
                        "'{}': array literal elements must be integer literals",
                        vd.name
                    ))
                }
            }
        }
        let bytes = values.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", ");
        self.rodata.push_str(&format!("{}:\n    .byte {bytes}\n", vd.name));
        Ok(())
    }

    // ---- type checking (v1: byte/bool only) ----

    fn storage_size(ty: &Type) -> Result<usize, String> {
        match ty {
            Type::Byte | Type::Bool => Ok(1),
            Type::Int => {
                Err("type 'int' is not yet supported by codegen (byte/bool only in this milestone)"
                    .to_string())
            }
            Type::Array(inner, n) => {
                let inner_size = Self::storage_size(inner)?;
                Ok(inner_size * n)
            }
        }
    }

    /// ca65 reserves `a`/`x`/`y` (case-insensitive) as the accumulator and
    /// index-register keywords -- they're rejected even as label names,
    /// not just in operand position. Since our codegen emits identifiers
    /// verbatim as ca65 symbols, these names can never be used.
    fn check_identifier(name: &str) -> Result<(), String> {
        if matches!(name.to_ascii_lowercase().as_str(), "a" | "x" | "y") {
            Err(format!(
                "'{name}' can't be used as a name: ca65 reserves 'a'/'x'/'y' \
                 (case-insensitive) as 6502 register keywords"
            ))
        } else {
            Ok(())
        }
    }

    // ---- top level ----

    fn run(&mut self, program: &Program) -> Result<(), String> {
        for (name, params) in builtins() {
            self.func_sigs.insert(
                name.to_string(),
                params.into_iter().map(|(p, t)| (p.to_string(), t)).collect(),
            );
            self.builtin_names.insert(name.to_string());
        }
        // lo/hi are compile-time address-of pseudo-functions (see
        // gen_expr's Expr::Call handling), not real callables with a
        // func_sigs entry -- still reserved so user code can't shadow them.
        self.builtin_names.insert("lo".to_string());
        self.builtin_names.insert("hi".to_string());

        for decl in &program.decls {
            if let Decl::Func(f) = decl {
                Self::check_identifier(&f.name)?;
                if self.builtin_names.contains(&f.name) {
                    return Err(format!("'{}' is a reserved builtin name", f.name));
                }
                for p in &f.params {
                    Self::check_identifier(&p.name)?;
                }
                self.func_sigs.insert(
                    f.name.clone(),
                    f.params.iter().map(|p| (p.name.clone(), p.ty.clone())).collect(),
                );
            }
        }

        for decl in &program.decls {
            if let Decl::Var(vd) = decl {
                Self::check_identifier(&vd.name)?;
                if let Some(Initializer::ArrayLiteral(items)) = &vd.init {
                    // Compile-time-constant data: lives as `.byte` in the
                    // CODE segment, not BSS -- no reservation, no runtime
                    // init needed (the .byte data *is* the value).
                    self.emit_array_literal_global(vd, items)?;
                } else {
                    let size = Self::storage_size(&vd.ty)?;
                    self.reserve_bss(&vd.name, size);
                }
            }
        }

        self.reserve_bss("wozc_tmp_r", 1);
        for i in 0..MAX_TEMP_DEPTH {
            self.reserve_bss(&format!("wozc_tmp{i}"), 1);
        }
        self.reserve_bss("wozc_mul_a", 1);
        self.reserve_bss("wozc_mul_b", 1);
        self.reserve_bss("wozc_mul_res", 1);
        self.reserve_bss("wozc_div_a", 1);
        self.reserve_bss("wozc_div_b", 1);
        self.reserve_bss("wozc_div_rem", 1);

        // Entry routine: zero-initialize (or run initializers for) every
        // BSS global, deterministically -- BSS storage on real hardware
        // is not guaranteed to start zeroed. Array-literal globals live
        // as CODE-segment .byte data (see above) and need no runtime
        // init at all.
        for decl in &program.decls {
            if let Decl::Var(vd) = decl {
                match &vd.init {
                    Some(Initializer::ArrayLiteral(_)) => {}
                    Some(Initializer::Expr(init)) => {
                        self.gen_expr(init)?;
                        self.line(format!("STA {}", vd.name));
                    }
                    None => {
                        self.line("LDA #0");
                        self.line(format!("STA {}", vd.name));
                    }
                }
            }
        }
        if !self.func_sigs.contains_key("main") {
            return Err("no 'main' function declared".to_string());
        }
        self.line("JSR main");
        self.line("RTS");

        for decl in &program.decls {
            if let Decl::Func(f) = decl {
                self.gen_func(f)?;
            }
        }

        self.emit_runtime_helpers();
        Ok(())
    }

    fn gen_func(&mut self, f: &FuncDecl) -> Result<(), String> {
        self.current_func = f.name.clone();
        self.reserved_in_func.clear();

        self.raw(&format!(".proc {}", f.name));
        for param in &f.params {
            self.declare_local(&param.name, &param.ty)?;
        }
        for stmt in &f.body {
            self.gen_stmt(stmt)?;
        }
        self.line("RTS");
        self.raw(".endproc");
        Ok(())
    }

    /// Reserves static storage for a param/local/for-loop variable (once
    /// per function) and aliases its plain name to that storage within
    /// the enclosing `.proc` scope.
    fn declare_local(&mut self, name: &str, ty: &Type) -> Result<(), String> {
        if self.reserved_in_func.contains(name) {
            return Ok(());
        }
        Self::check_identifier(name)?;
        let size = Self::storage_size(ty)?;
        let mangled = format!("{}_{}", self.current_func, name);
        self.reserve_bss(&mangled, size);
        self.raw(&format!("{name} = {mangled}"));
        self.reserved_in_func.insert(name.to_string());
        Ok(())
    }

    fn func_param_label(&self, func: &str, index: usize) -> Result<String, String> {
        let sig = self
            .func_sigs
            .get(func)
            .ok_or_else(|| format!("call to undeclared function '{func}'"))?;
        let (pname, _) = sig
            .get(index)
            .ok_or_else(|| format!("too many arguments in call to '{func}'"))?;
        Ok(format!("{func}_{pname}"))
    }

    // ---- statements ----

    fn gen_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::VarDecl(vd) => {
                self.declare_local(&vd.name, &vd.ty)?;
                match &vd.init {
                    Some(Initializer::ArrayLiteral(_)) => {
                        return Err(format!(
                            "'{}': array-literal initializers are only supported on global variables",
                            vd.name
                        ))
                    }
                    Some(Initializer::Expr(init)) => {
                        self.gen_expr(init)?;
                        self.line(format!("STA {}", vd.name));
                    }
                    None => {}
                }
                Ok(())
            }
            Stmt::Assign { target, value } => {
                match &target.index {
                    None => {
                        self.gen_expr(value)?;
                        self.line(format!("STA {}", target.name));
                    }
                    Some(idx) => {
                        self.gen_expr(value)?;
                        self.line("STA wozc_tmp_r");
                        self.gen_expr(idx)?;
                        self.line("TAX");
                        self.line("LDA wozc_tmp_r");
                        self.line(format!("STA {},X", target.name));
                    }
                }
                Ok(())
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => {
                self.gen_expr(cond)?;
                self.line("CMP #0");
                let else_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.line(format!("BEQ {else_lbl}"));
                for s in then_block {
                    self.gen_stmt(s)?;
                }
                self.line(format!("JMP {end_lbl}"));
                self.label(&else_lbl);
                if let Some(eb) = else_block {
                    for s in eb {
                        self.gen_stmt(s)?;
                    }
                }
                self.label(&end_lbl);
                Ok(())
            }
            Stmt::While { cond, body } => {
                let start_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.label(&start_lbl);
                self.gen_expr(cond)?;
                self.line("CMP #0");
                self.line(format!("BEQ {end_lbl}"));
                for s in body {
                    self.gen_stmt(s)?;
                }
                self.line(format!("JMP {start_lbl}"));
                self.label(&end_lbl);
                Ok(())
            }
            Stmt::For {
                var,
                start,
                end,
                body,
            } => {
                self.declare_local(var, &Type::Byte)?;
                let bound = format!("{}_{}_bound", self.current_func, var);
                if !self.reserved_in_func.contains(&bound) {
                    self.reserve_bss(&bound, 1);
                    self.reserved_in_func.insert(bound.clone());
                }

                self.gen_expr(start)?;
                self.line(format!("STA {var}"));
                self.gen_expr(end)?;
                self.line(format!("STA {bound}"));

                let start_lbl = self.new_label();
                let body_lbl = self.new_label();
                let end_lbl = self.new_label();
                self.label(&start_lbl);
                self.line(format!("LDA {var}"));
                self.line(format!("CMP {bound}"));
                self.line(format!("BCC {body_lbl}")); // var < bound
                self.line(format!("BEQ {body_lbl}")); // var == bound
                self.line(format!("JMP {end_lbl}"));
                self.label(&body_lbl);
                for s in body {
                    self.gen_stmt(s)?;
                }
                self.line(format!("INC {var}"));
                self.line(format!("JMP {start_lbl}"));
                self.label(&end_lbl);
                Ok(())
            }
            Stmt::ExprStmt(e) => {
                self.gen_expr(e)?;
                Ok(())
            }
            Stmt::Return(value) => {
                if let Some(e) = value {
                    self.gen_expr(e)?;
                }
                self.line("RTS");
                Ok(())
            }
            Stmt::Asm(text) => {
                self.raw(text.trim_end());
                Ok(())
            }
            Stmt::Block(stmts) => {
                for s in stmts {
                    self.gen_stmt(s)?;
                }
                Ok(())
            }
        }
    }

    // ---- expressions (result always ends up in A) ----

    fn gen_expr(&mut self, expr: &Expr) -> Result<(), String> {
        match expr {
            Expr::IntLiteral(v) => {
                self.line(format!("LDA #{}", (*v as i64) & 0xFF));
                Ok(())
            }
            Expr::BoolLiteral(b) => {
                self.line(format!("LDA #{}", if *b { 1 } else { 0 }));
                Ok(())
            }
            Expr::Ident(name) => {
                self.line(format!("LDA {name}"));
                Ok(())
            }
            Expr::Index(base, idx) => {
                let Expr::Ident(base_name) = base.as_ref() else {
                    return Err("array base must be a simple identifier".to_string());
                };
                self.gen_expr(idx)?;
                self.line("TAX");
                self.line(format!("LDA {base_name},X"));
                Ok(())
            }
            Expr::Call(name, args) => {
                // lo(sym)/hi(sym): compile-time address-of, not a real
                // call -- emits the low/high byte of sym's address
                // directly. This is how array data (e.g. sprite bitmaps
                // authored via array literals) gets passed to builtins
                // that need a runtime pointer, since the language has no
                // pointer type of its own (no 16-bit support yet).
                if (name == "lo" || name == "hi") && args.len() == 1 {
                    if let Expr::Ident(target) = &args[0] {
                        let op = if name == "lo" { "<" } else { ">" };
                        self.line(format!("LDA #{op}{target}"));
                        return Ok(());
                    }
                    return Err(format!("{name}(...) requires a plain identifier argument"));
                }

                let sig_len = self
                    .func_sigs
                    .get(name)
                    .ok_or_else(|| format!("call to undeclared function '{name}'"))?
                    .len();
                if args.len() != sig_len {
                    return Err(format!(
                        "'{name}' expects {sig_len} argument(s), got {}",
                        args.len()
                    ));
                }
                for (i, arg) in args.iter().enumerate() {
                    self.gen_expr(arg)?;
                    let param_label = self.func_param_label(name, i)?;
                    self.line(format!("STA {param_label}"));
                }
                self.line(format!("JSR {name}"));
                Ok(())
            }
            Expr::Unary(op, inner) => {
                self.gen_expr(inner)?;
                match op {
                    UnaryOp::Neg => {
                        self.line("STA wozc_tmp0");
                        self.line("LDA #0");
                        self.line("SEC");
                        self.line("SBC wozc_tmp0");
                    }
                    UnaryOp::Not => {
                        self.line("EOR #$01");
                    }
                }
                Ok(())
            }
            Expr::Binary(op, l, r) => self.gen_binary(*op, l, r),
        }
    }

    fn gen_binary(&mut self, op: BinOp, l: &Expr, r: &Expr) -> Result<(), String> {
        // Multiply/divide go through dedicated runtime routines with
        // their own fixed operand slots.
        match op {
            BinOp::Mul => {
                self.gen_expr(l)?;
                self.line("STA wozc_mul_a");
                self.gen_expr(r)?;
                self.line("STA wozc_mul_b");
                self.line("JSR wozc_mul8");
                return Ok(());
            }
            BinOp::Div => {
                self.gen_expr(l)?;
                self.line("STA wozc_div_a");
                self.gen_expr(r)?;
                self.line("STA wozc_div_b");
                self.line("JSR wozc_udiv8");
                return Ok(());
            }
            _ => {}
        }

        if self.temp_depth >= MAX_TEMP_DEPTH {
            return Err("expression nested too deeply for codegen's temp budget".to_string());
        }
        let tmp = format!("wozc_tmp{}", self.temp_depth);
        self.gen_expr(l)?;
        self.line(format!("STA {tmp}"));
        self.temp_depth += 1;
        self.gen_expr(r)?;
        self.temp_depth -= 1;
        self.line("STA wozc_tmp_r");
        self.line(format!("LDA {tmp}"));

        match op {
            BinOp::Add => {
                self.line("CLC");
                self.line("ADC wozc_tmp_r");
            }
            BinOp::Sub => {
                self.line("SEC");
                self.line("SBC wozc_tmp_r");
            }
            BinOp::And => self.line("AND wozc_tmp_r"),
            BinOp::Or => self.line("ORA wozc_tmp_r"),
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.gen_comparison(op);
            }
            BinOp::Mul | BinOp::Div => unreachable!("handled above"),
        }
        Ok(())
    }

    /// A (left) and wozc_tmp_r (right) hold the operands; materializes a
    /// 0/1 boolean result in A via CMP + a short branch (unsigned compare,
    /// matching `byte`'s unsigned semantics).
    fn gen_comparison(&mut self, op: BinOp) {
        self.line("CMP wozc_tmp_r");
        let true_lbl = self.new_label();
        let done_lbl = self.new_label();

        match op {
            BinOp::Eq => self.line(format!("BEQ {true_lbl}")),
            BinOp::Ne => self.line(format!("BNE {true_lbl}")),
            BinOp::Lt => self.line(format!("BCC {true_lbl}")),
            BinOp::Ge => self.line(format!("BCS {true_lbl}")),
            BinOp::Le => {
                self.line(format!("BCC {true_lbl}"));
                self.line(format!("BEQ {true_lbl}"));
            }
            BinOp::Gt => {
                let false_lbl = self.new_label();
                self.line(format!("BEQ {false_lbl}"));
                self.line(format!("BCS {true_lbl}"));
                self.label(&false_lbl);
                self.line("LDA #0");
                self.line(format!("JMP {done_lbl}"));
                self.label(&true_lbl);
                self.line("LDA #1");
                self.label(&done_lbl);
                return;
            }
            _ => unreachable!(),
        }
        self.line("LDA #0");
        self.line(format!("JMP {done_lbl}"));
        self.label(&true_lbl);
        self.line("LDA #1");
        self.label(&done_lbl);
    }

    fn emit_runtime_helpers(&mut self) {
        self.raw(
            r#"
; A = wozc_mul_a * wozc_mul_b (unsigned, 8-bit truncated result)
wozc_mul8:
    lda #0
    sta wozc_mul_res
    ldx #8
wozc_mul8_loop:
    lsr wozc_mul_b
    bcc wozc_mul8_skip
    lda wozc_mul_res
    clc
    adc wozc_mul_a
    sta wozc_mul_res
wozc_mul8_skip:
    asl wozc_mul_a
    dex
    bne wozc_mul8_loop
    lda wozc_mul_res
    rts

; A = wozc_div_a / wozc_div_b (unsigned, 8-bit, truncating division)
wozc_udiv8:
    lda #0
    sta wozc_div_rem
    ldx #8
wozc_udiv8_loop:
    asl wozc_div_a
    rol wozc_div_rem
    lda wozc_div_rem
    sec
    sbc wozc_div_b
    bcc wozc_udiv8_skip
    sta wozc_div_rem
    inc wozc_div_a
wozc_udiv8_skip:
    dex
    bne wozc_udiv8_loop
    lda wozc_div_a
    rts
"#,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::parse;

    fn compile(src: &str) -> Result<String, String> {
        let tokens = Lexer::new(src).tokenize().map_err(|e| e.to_string())?;
        let program = parse(tokens).map_err(|e| e.to_string())?;
        generate(&program)
    }

    #[test]
    fn rejects_reserved_register_names() {
        for src in [
            "byte a; fn main() {}",
            "fn main(byte x) {}",
            "fn main() { byte y = 1; }",
        ] {
            let err = compile(src).unwrap_err();
            assert!(err.contains("reserves"), "unexpected error: {err}");
        }
    }

    #[test]
    fn rejects_redefining_builtin_name() {
        let err = compile("fn plot(byte n) {} fn main() {}").unwrap_err();
        assert!(err.contains("reserved builtin"), "unexpected error: {err}");
    }

    #[test]
    fn imports_builtins() {
        let asm = compile("fn main() { plot(1, 2); }").unwrap();
        assert!(asm.contains(".import plot\n"));
        assert!(asm.contains(".import plot_x\n"));
        assert!(asm.contains(".import plot_y\n"));
        assert!(asm.contains("JSR plot"));
    }

    #[test]
    fn rejects_int_type() {
        let err = compile("int n; fn main() {}").unwrap_err();
        assert!(err.contains("int"), "unexpected error: {err}");
    }

    #[test]
    fn requires_main() {
        let err = compile("byte n;").unwrap_err();
        assert!(err.contains("main"), "unexpected error: {err}");
    }

    #[test]
    fn generates_start_and_segments() {
        let asm = compile("fn main() { }").unwrap();
        assert!(asm.contains("start:"));
        assert!(asm.contains(".proc main"));
        assert!(asm.contains(".segment \"BSS\""));
    }

    #[test]
    fn array_literal_emits_rodata_not_bss() {
        let asm = compile("byte sprite[4] = {1, 1, 0, 1}; fn main() { }").unwrap();
        assert!(asm.contains("sprite:\n    .byte 1, 1, 0, 1"));
        assert!(!asm.contains("sprite: .res"));
    }

    #[test]
    fn rejects_array_literal_size_mismatch() {
        let err = compile("byte sprite[3] = {1, 1, 0, 1}; fn main() { }").unwrap_err();
        assert!(err.contains("4 element(s)"), "unexpected error: {err}");
        assert!(err.contains("declared size is 3"), "unexpected error: {err}");
    }

    #[test]
    fn rejects_array_literal_on_local_var() {
        let err = compile("fn main() { byte sprite[2] = {1, 0}; }").unwrap_err();
        assert!(err.contains("only supported on global variables"), "unexpected error: {err}");
    }

    #[test]
    fn rejects_non_literal_array_elements() {
        let err = compile("byte n; byte sprite[2] = {n, 0}; fn main() { }").unwrap_err();
        assert!(err.contains("must be integer literals"), "unexpected error: {err}");
    }

    #[test]
    fn lo_hi_emit_address_bytes() {
        let asm = compile("byte sprite[2] = {1, 0}; fn main() { byte n = lo(sprite); n = hi(sprite); }").unwrap();
        assert!(asm.contains("LDA #<sprite"), "missing lo(): {asm}");
        assert!(asm.contains("LDA #>sprite"), "missing hi(): {asm}");
    }

    #[test]
    fn rejects_redefining_lo_hi() {
        let err = compile("fn lo(byte n) {} fn main() {}").unwrap_err();
        assert!(err.contains("reserved builtin"), "unexpected error: {err}");
    }
}
