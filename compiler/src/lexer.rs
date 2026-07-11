use crate::token::{keyword, Token, TokenKind};

#[derive(Debug, Clone)]
pub struct LexError {
    pub msg: String,
    pub line: usize,
    pub col: usize,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.col, self.msg)
    }
}

pub struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Lexer {
            chars: source.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        Ok(tokens)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.advance();
                }
                Some('/') if self.peek_at(1) == Some('/') => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.advance();
                    }
                }
                _ => break,
            }
        }
    }

    fn error(&self, msg: impl Into<String>) -> LexError {
        LexError {
            msg: msg.into(),
            line: self.line,
            col: self.col,
        }
    }

    fn next_token(&mut self) -> Result<Token, LexError> {
        self.skip_whitespace_and_comments();
        let (line, col) = (self.line, self.col);

        let Some(c) = self.peek() else {
            return Ok(Token {
                kind: TokenKind::Eof,
                line,
                col,
            });
        };

        if c.is_ascii_digit() {
            return self.lex_number(line, col);
        }
        if c.is_alphabetic() || c == '_' {
            return self.lex_ident_or_keyword(line, col);
        }

        self.advance();
        let kind = match c {
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semicolon,
            '+' => TokenKind::Plus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '-' => {
                if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::Arrow
                } else {
                    TokenKind::Minus
                }
            }
            '=' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::EqEq
                } else {
                    TokenKind::Assign
                }
            }
            '!' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::NotEq
                } else {
                    TokenKind::Bang
                }
            }
            '<' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::Le
                } else {
                    TokenKind::Lt
                }
            }
            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::Ge
                } else {
                    TokenKind::Gt
                }
            }
            '&' if self.peek() == Some('&') => {
                self.advance();
                TokenKind::AndAnd
            }
            '|' if self.peek() == Some('|') => {
                self.advance();
                TokenKind::OrOr
            }
            other => return Err(self.error(format!("unexpected character '{other}'"))),
        };

        Ok(Token { kind, line, col })
    }

    fn lex_number(&mut self, line: usize, col: usize) -> Result<Token, LexError> {
        if self.peek() == Some('0') && self.peek_at(1) == Some('x') {
            self.advance();
            self.advance();
            let start = self.pos;
            while matches!(self.peek(), Some(c) if c.is_ascii_hexdigit()) {
                self.advance();
            }
            let text: String = self.chars[start..self.pos].iter().collect();
            if text.is_empty() {
                return Err(self.error("expected hex digits after 0x"));
            }
            let value = i64::from_str_radix(&text, 16)
                .map_err(|e| self.error(format!("invalid hex literal: {e}")))?;
            return Ok(Token {
                kind: TokenKind::IntLiteral(value),
                line,
                col,
            });
        }

        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.advance();
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let value: i64 = text
            .parse()
            .map_err(|e| self.error(format!("invalid integer literal: {e}")))?;
        Ok(Token {
            kind: TokenKind::IntLiteral(value),
            line,
            col,
        })
    }

    fn lex_ident_or_keyword(&mut self, line: usize, col: usize) -> Result<Token, LexError> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_alphanumeric() || c == '_') {
            self.advance();
        }
        let text: String = self.chars[start..self.pos].iter().collect();

        if text == "asm" {
            return self.lex_asm_block(line, col);
        }

        let kind = keyword(&text).unwrap_or(TokenKind::Ident(text));
        Ok(Token { kind, line, col })
    }

    /// Captures everything between a matching `{ ... }` pair verbatim, for
    /// the `asm { ... }` escape hatch. Brace nesting is tracked so raw asm
    /// text containing `{`/`}` (unusual, but not unheard of in macros)
    /// doesn't terminate the block early.
    fn lex_asm_block(&mut self, line: usize, col: usize) -> Result<Token, LexError> {
        self.skip_whitespace_and_comments();
        if self.peek() != Some('{') {
            return Err(self.error("expected '{' after 'asm'"));
        }
        self.advance(); // consume '{'

        let start = self.pos;
        let mut depth = 1;
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated asm block")),
                Some('{') => {
                    depth += 1;
                    self.advance();
                }
                Some('}') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    self.advance();
                }
                Some(_) => {
                    self.advance();
                }
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        self.advance(); // consume closing '}'

        Ok(Token {
            kind: TokenKind::AsmBlock(text),
            line,
            col,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        Lexer::new(src)
            .tokenize()
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn lexes_basic_tokens() {
        use TokenKind::*;
        assert_eq!(
            kinds("byte x = 10;"),
            vec![KwByte, Ident("x".into()), Assign, IntLiteral(10), Semicolon, Eof]
        );
    }

    #[test]
    fn lexes_hex_literal() {
        use TokenKind::*;
        assert_eq!(kinds("0x2000"), vec![IntLiteral(0x2000), Eof]);
    }

    #[test]
    fn lexes_operators() {
        use TokenKind::*;
        assert_eq!(
            kinds("== != <= >= && || ->"),
            vec![EqEq, NotEq, Le, Ge, AndAnd, OrOr, Arrow, Eof]
        );
    }

    #[test]
    fn skips_line_comments() {
        use TokenKind::*;
        assert_eq!(kinds("1 // comment\n2"), vec![IntLiteral(1), IntLiteral(2), Eof]);
    }

    #[test]
    fn captures_raw_asm_block() {
        use TokenKind::*;
        let toks = kinds("asm { LDA #$01\nSTA $C030 }");
        assert_eq!(
            toks,
            vec![AsmBlock(" LDA #$01\nSTA $C030 ".to_string()), Eof]
        );
    }
}
