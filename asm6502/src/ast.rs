#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(i64),
    Symbol(String),
    Low(Box<Expr>),
    High(Box<Expr>),
    Add(Box<Expr>, i64),
    Sub(Box<Expr>, i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    None,
    Accumulator,
    Immediate(Expr),
    Address(Expr),
    AddressX(Expr),
    AddressY(Expr),
    Indirect(Expr),
    IndirectX(Expr),
    IndirectY(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ByteItem {
    Str(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Directive {
    SetCpu(String),
    Segment(String),
    Proc(String),
    EndProc,
    Export(Vec<String>),
    Import(Vec<String>),
    Byte(Vec<ByteItem>),
    Res(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum LineContent {
    Instruction { mnemonic: String, operand: Operand },
    Directive(Directive),
    Assignment { name: String, expr: Expr },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedLine {
    pub label: Option<String>,
    pub content: Option<LineContent>,
}
