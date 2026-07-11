#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    IntLiteral(i64),
    Ident(String),
    /// Raw text captured verbatim between the braces of an `asm { ... }`
    /// block -- not tokenized as .woz source, passed straight to ca65.
    AsmBlock(String),

    // keywords
    KwFn,
    KwByte,
    KwInt,
    KwBool,
    KwIf,
    KwElse,
    KwWhile,
    KwFor,
    KwTo,
    KwReturn,
    KwTrue,
    KwFalse,

    // punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semicolon,
    Arrow,

    // operators
    Plus,
    Minus,
    Star,
    Slash,
    Assign,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,

    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub col: usize,
}

pub fn keyword(word: &str) -> Option<TokenKind> {
    use TokenKind::*;
    Some(match word {
        "fn" => KwFn,
        "byte" => KwByte,
        "int" => KwInt,
        "bool" => KwBool,
        "if" => KwIf,
        "else" => KwElse,
        "while" => KwWhile,
        "for" => KwFor,
        "to" => KwTo,
        "return" => KwReturn,
        "true" => KwTrue,
        "false" => KwFalse,
        _ => return None,
    })
}
