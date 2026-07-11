//! Line-oriented tokenizer. 6502 assembly is one statement per physical
//! line, so unlike the .woz compiler's lexer this only ever tokenizes a
//! single already-comment-stripped line at a time -- no newline token
//! needed.

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Ident(String),
    /// A directive keyword, e.g. `.segment` -> "segment" (leading dot
    /// stripped).
    Directive(String),
    Number(i64),
    StringLit(String),
    Comma,
    Colon,
    Hash,
    LParen,
    RParen,
    Lt,
    Gt,
    Plus,
    Minus,
    Eq,
}

#[derive(Debug, Clone)]
pub struct LexError {
    pub msg: String,
    pub col: usize,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "col {}: {}", self.col, self.msg)
    }
}

/// Strips a `;`-to-end-of-line comment, respecting string literals (a
/// `;` inside `"..."` doesn't start a comment).
pub fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_string = !in_string,
            ';' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

pub fn tokenize_line(line: &str) -> Result<Vec<Token>, LexError> {
    let chars: Vec<char> = line.chars().collect();
    let mut pos = 0;
    let mut tokens = Vec::new();

    while pos < chars.len() {
        let c = chars[pos];
        if c.is_whitespace() {
            pos += 1;
            continue;
        }
        match c {
            ',' => {
                tokens.push(Token::Comma);
                pos += 1;
            }
            ':' => {
                tokens.push(Token::Colon);
                pos += 1;
            }
            '#' => {
                tokens.push(Token::Hash);
                pos += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                pos += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                pos += 1;
            }
            '<' => {
                tokens.push(Token::Lt);
                pos += 1;
            }
            '>' => {
                tokens.push(Token::Gt);
                pos += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                pos += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                pos += 1;
            }
            '=' => {
                tokens.push(Token::Eq);
                pos += 1;
            }
            '"' => {
                let start = pos + 1;
                let mut end = start;
                while end < chars.len() && chars[end] != '"' {
                    end += 1;
                }
                if end >= chars.len() {
                    return Err(LexError {
                        msg: "unterminated string literal".to_string(),
                        col: pos + 1,
                    });
                }
                let text: String = chars[start..end].iter().collect();
                tokens.push(Token::StringLit(text));
                pos = end + 1;
            }
            '$' => {
                let start = pos + 1;
                let mut end = start;
                while end < chars.len() && chars[end].is_ascii_hexdigit() {
                    end += 1;
                }
                if end == start {
                    return Err(LexError {
                        msg: "expected hex digits after '$'".to_string(),
                        col: pos + 1,
                    });
                }
                let text: String = chars[start..end].iter().collect();
                let value = i64::from_str_radix(&text, 16).map_err(|e| LexError {
                    msg: format!("invalid hex literal: {e}"),
                    col: pos + 1,
                })?;
                tokens.push(Token::Number(value));
                pos = end;
            }
            '.' => {
                let start = pos + 1;
                let mut end = start;
                while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                if end == start {
                    return Err(LexError {
                        msg: "expected directive name after '.'".to_string(),
                        col: pos + 1,
                    });
                }
                let text: String = chars[start..end].iter().collect();
                tokens.push(Token::Directive(text.to_ascii_lowercase()));
                pos = end;
            }
            c if c.is_ascii_digit() => {
                let start = pos;
                let mut end = start;
                while end < chars.len() && chars[end].is_ascii_digit() {
                    end += 1;
                }
                let text: String = chars[start..end].iter().collect();
                let value: i64 = text.parse().map_err(|e| LexError {
                    msg: format!("invalid decimal literal: {e}"),
                    col: pos + 1,
                })?;
                tokens.push(Token::Number(value));
                pos = end;
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = pos;
                let mut end = start;
                while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                let text: String = chars[start..end].iter().collect();
                tokens.push(Token::Ident(text));
                pos = end;
            }
            other => {
                return Err(LexError {
                    msg: format!("unexpected character '{other}'"),
                    col: pos + 1,
                })
            }
        }
    }

    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_outside_strings() {
        assert_eq!(strip_comment("LDA #1 ; comment"), "LDA #1 ");
        assert_eq!(strip_comment(".byte \"a;b\", 0"), ".byte \"a;b\", 0");
    }

    #[test]
    fn tokenizes_basic_instruction() {
        let toks = tokenize_line("LDA #$42").unwrap();
        assert_eq!(
            toks,
            vec![Token::Ident("LDA".into()), Token::Hash, Token::Number(0x42)]
        );
    }

    #[test]
    fn tokenizes_directive_and_string() {
        let toks = tokenize_line(".byte \"HI\", 0").unwrap();
        assert_eq!(
            toks,
            vec![
                Token::Directive("byte".into()),
                Token::StringLit("HI".into()),
                Token::Comma,
                Token::Number(0),
            ]
        );
    }

    #[test]
    fn tokenizes_label_with_colon() {
        let toks = tokenize_line("start:").unwrap();
        assert_eq!(toks, vec![Token::Ident("start".into()), Token::Colon]);
    }

    #[test]
    fn tokenizes_offset_expression() {
        let toks = tokenize_line("sta plot_ld+1").unwrap();
        assert_eq!(
            toks,
            vec![
                Token::Ident("sta".into()),
                Token::Ident("plot_ld".into()),
                Token::Plus,
                Token::Number(1),
            ]
        );
    }
}
