use crate::ast::*;
use crate::token::Token;

#[derive(Debug, Clone)]
pub struct ParseError {
    pub msg: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.msg)
    }
}

fn err(msg: impl Into<String>) -> ParseError {
    ParseError { msg: msg.into() }
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) -> Option<&Token> {
        let t = self.tokens.get(self.pos);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn at_end(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn is_ident_ci(tok: &Token, word: &str) -> bool {
        matches!(tok, Token::Ident(s) if s.eq_ignore_ascii_case(word))
    }

    fn parse_line(&mut self) -> Result<ParsedLine, ParseError> {
        let mut line = ParsedLine::default();

        if let Some(Token::Ident(name)) = self.peek() {
            if matches!(self.tokens.get(self.pos + 1), Some(Token::Colon)) {
                line.label = Some(name.clone());
                self.pos += 2;
            }
        }

        if self.at_end() {
            return Ok(line);
        }

        line.content = Some(match self.peek().unwrap() {
            Token::Directive(_) => LineContent::Directive(self.parse_directive()?),
            Token::Ident(_) => self.parse_ident_led()?,
            other => return Err(err(format!("unexpected token {other:?} at start of line"))),
        });

        if !self.at_end() {
            return Err(err(format!(
                "unexpected trailing tokens: {:?}",
                &self.tokens[self.pos..]
            )));
        }

        Ok(line)
    }

    /// Dispatches on whether `IDENT` is followed by `=` (assignment) or
    /// anything else (instruction mnemonic + operand).
    fn parse_ident_led(&mut self) -> Result<LineContent, ParseError> {
        let Some(Token::Ident(name)) = self.advance().cloned() else {
            unreachable!()
        };

        if matches!(self.peek(), Some(Token::Eq)) {
            self.pos += 1;
            let expr = self.parse_expr()?;
            return Ok(LineContent::Assignment { name, expr });
        }

        let operand = self.parse_operand()?;
        Ok(LineContent::Instruction { mnemonic: name, operand })
    }

    fn parse_operand(&mut self) -> Result<Operand, ParseError> {
        if self.at_end() {
            return Ok(Operand::None);
        }

        // Accumulator: a lone "A"/"a" token and nothing else.
        if self.tokens.len() - self.pos == 1 {
            if let Some(tok) = self.peek() {
                if Self::is_ident_ci(tok, "A") {
                    self.pos += 1;
                    return Ok(Operand::Accumulator);
                }
            }
        }

        if matches!(self.peek(), Some(Token::Hash)) {
            self.pos += 1;
            let e = self.parse_expr()?;
            return Ok(Operand::Immediate(e));
        }

        if matches!(self.peek(), Some(Token::LParen)) {
            self.pos += 1;
            let e = self.parse_expr()?;
            match self.advance() {
                Some(Token::Comma) => {
                    // (expr,X)
                    match self.advance() {
                        Some(tok) if Self::is_ident_ci(tok, "X") => {}
                        other => return Err(err(format!("expected 'X' in indexed-indirect operand, found {other:?}"))),
                    }
                    match self.advance() {
                        Some(Token::RParen) => {}
                        other => return Err(err(format!("expected ')' after (expr,X, found {other:?}"))),
                    }
                    Ok(Operand::IndirectX(e))
                }
                Some(Token::RParen) => {
                    // (expr) or (expr),Y
                    if matches!(self.peek(), Some(Token::Comma)) {
                        self.pos += 1;
                        match self.advance() {
                            Some(tok) if Self::is_ident_ci(tok, "Y") => {}
                            other => {
                                return Err(err(format!(
                                    "expected 'Y' in indirect-indexed operand, found {other:?}"
                                )))
                            }
                        }
                        Ok(Operand::IndirectY(e))
                    } else {
                        Ok(Operand::Indirect(e))
                    }
                }
                other => Err(err(format!("expected ',' or ')' in indirect operand, found {other:?}"))),
            }
        } else {
            let e = self.parse_expr()?;
            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
                match self.advance() {
                    Some(tok) if Self::is_ident_ci(tok, "X") => Ok(Operand::AddressX(e)),
                    Some(tok) if Self::is_ident_ci(tok, "Y") => Ok(Operand::AddressY(e)),
                    other => Err(err(format!("expected 'X' or 'Y' after ',', found {other:?}"))),
                }
            } else {
                Ok(Operand::Address(e))
            }
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        let prefix = match self.peek() {
            Some(Token::Lt) => {
                self.pos += 1;
                Some(true)
            }
            Some(Token::Gt) => {
                self.pos += 1;
                Some(false)
            }
            _ => None,
        };

        let primary = match self.advance() {
            Some(Token::Number(n)) => Expr::Number(*n),
            Some(Token::Ident(s)) => Expr::Symbol(s.clone()),
            other => return Err(err(format!("expected a number or symbol, found {other:?}"))),
        };

        let mut result = match prefix {
            Some(true) => Expr::Low(Box::new(primary)),
            Some(false) => Expr::High(Box::new(primary)),
            None => primary,
        };

        result = match self.peek() {
            Some(Token::Plus) => {
                self.pos += 1;
                let Some(Token::Number(n)) = self.advance() else {
                    return Err(err("expected a number after '+'"));
                };
                Expr::Add(Box::new(result), *n)
            }
            Some(Token::Minus) => {
                self.pos += 1;
                let Some(Token::Number(n)) = self.advance() else {
                    return Err(err("expected a number after '-'"));
                };
                Expr::Sub(Box::new(result), *n)
            }
            _ => result,
        };

        Ok(result)
    }

    fn parse_byte_item(&mut self) -> Result<ByteItem, ParseError> {
        match self.peek() {
            Some(Token::StringLit(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(ByteItem::Str(s))
            }
            _ => Ok(ByteItem::Expr(self.parse_expr()?)),
        }
    }

    fn expect_string(&mut self) -> Result<String, ParseError> {
        match self.advance() {
            Some(Token::StringLit(s)) => Ok(s.clone()),
            other => Err(err(format!("expected a string literal, found {other:?}"))),
        }
    }

    fn expect_ident(&mut self) -> Result<String, ParseError> {
        match self.advance() {
            Some(Token::Ident(s)) => Ok(s.clone()),
            other => Err(err(format!("expected an identifier, found {other:?}"))),
        }
    }

    fn parse_ident_list(&mut self) -> Result<Vec<String>, ParseError> {
        let mut names = vec![self.expect_ident()?];
        while matches!(self.peek(), Some(Token::Comma)) {
            self.pos += 1;
            names.push(self.expect_ident()?);
        }
        Ok(names)
    }

    fn parse_directive(&mut self) -> Result<Directive, ParseError> {
        let Some(Token::Directive(name)) = self.advance().cloned() else {
            unreachable!()
        };
        match name.as_str() {
            "setcpu" => Ok(Directive::SetCpu(self.expect_string()?)),
            "segment" => Ok(Directive::Segment(self.expect_string()?)),
            "proc" => Ok(Directive::Proc(self.expect_ident()?)),
            "endproc" => Ok(Directive::EndProc),
            "export" => Ok(Directive::Export(self.parse_ident_list()?)),
            "import" => Ok(Directive::Import(self.parse_ident_list()?)),
            "byte" => {
                let mut items = vec![self.parse_byte_item()?];
                while matches!(self.peek(), Some(Token::Comma)) {
                    self.pos += 1;
                    items.push(self.parse_byte_item()?);
                }
                Ok(Directive::Byte(items))
            }
            "res" => Ok(Directive::Res(self.parse_expr()?)),
            other => Err(err(format!("unsupported directive '.{other}'"))),
        }
    }
}

pub fn parse_line(tokens: &[Token]) -> Result<ParsedLine, ParseError> {
    if tokens.is_empty() {
        return Ok(ParsedLine::default());
    }
    Parser { tokens, pos: 0 }.parse_line()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::tokenize_line;

    fn parse(src: &str) -> ParsedLine {
        parse_line(&tokenize_line(src).unwrap()).unwrap()
    }

    #[test]
    fn parses_label_only() {
        let l = parse("start:");
        assert_eq!(l.label, Some("start".to_string()));
        assert_eq!(l.content, None);
    }

    #[test]
    fn parses_label_and_instruction() {
        let l = parse("loop: LDA #$01");
        assert_eq!(l.label, Some("loop".to_string()));
        assert_eq!(
            l.content,
            Some(LineContent::Instruction {
                mnemonic: "LDA".into(),
                operand: Operand::Immediate(Expr::Number(1)),
            })
        );
    }

    #[test]
    fn parses_implied_instruction() {
        let l = parse("RTS");
        assert_eq!(
            l.content,
            Some(LineContent::Instruction {
                mnemonic: "RTS".into(),
                operand: Operand::None,
            })
        );
    }

    #[test]
    fn parses_accumulator_operand() {
        let l = parse("ASL A");
        assert_eq!(
            l.content,
            Some(LineContent::Instruction {
                mnemonic: "ASL".into(),
                operand: Operand::Accumulator,
            })
        );
    }

    #[test]
    fn parses_indexed_operand() {
        let l = parse("STA $2000,Y");
        assert_eq!(
            l.content,
            Some(LineContent::Instruction {
                mnemonic: "STA".into(),
                operand: Operand::AddressY(Expr::Number(0x2000)),
            })
        );
    }

    #[test]
    fn parses_indirect_operands() {
        assert_eq!(
            parse("JMP ($1234)").content,
            Some(LineContent::Instruction {
                mnemonic: "JMP".into(),
                operand: Operand::Indirect(Expr::Number(0x1234)),
            })
        );
        assert_eq!(
            parse("LDA ($42,X)").content,
            Some(LineContent::Instruction {
                mnemonic: "LDA".into(),
                operand: Operand::IndirectX(Expr::Number(0x42)),
            })
        );
        assert_eq!(
            parse("LDA ($42),Y").content,
            Some(LineContent::Instruction {
                mnemonic: "LDA".into(),
                operand: Operand::IndirectY(Expr::Number(0x42)),
            })
        );
    }

    #[test]
    fn parses_low_high_byte_operators() {
        assert_eq!(
            parse("LDA #<foo").content,
            Some(LineContent::Instruction {
                mnemonic: "LDA".into(),
                operand: Operand::Immediate(Expr::Low(Box::new(Expr::Symbol("foo".into())))),
            })
        );
    }

    #[test]
    fn parses_offset_expression() {
        assert_eq!(
            parse("STA plot_ld+1").content,
            Some(LineContent::Instruction {
                mnemonic: "STA".into(),
                operand: Operand::Address(Expr::Add(Box::new(Expr::Symbol("plot_ld".into())), 1)),
            })
        );
    }

    #[test]
    fn parses_assignment() {
        assert_eq!(
            parse("pitch = beep_pitch").content,
            Some(LineContent::Assignment {
                name: "pitch".into(),
                expr: Expr::Symbol("beep_pitch".into()),
            })
        );
    }

    #[test]
    fn parses_directives() {
        assert_eq!(
            parse(".setcpu \"6502\"").content,
            Some(LineContent::Directive(Directive::SetCpu("6502".into())))
        );
        assert_eq!(
            parse(".segment \"CODE\"").content,
            Some(LineContent::Directive(Directive::Segment("CODE".into())))
        );
        assert_eq!(
            parse(".proc gr").content,
            Some(LineContent::Directive(Directive::Proc("gr".into())))
        );
        assert_eq!(parse(".endproc").content, Some(LineContent::Directive(Directive::EndProc)));
        assert_eq!(
            parse(".export a, b, c").content,
            Some(LineContent::Directive(Directive::Export(vec![
                "a".into(),
                "b".into(),
                "c".into()
            ])))
        );
        assert_eq!(
            parse(".res 1").content,
            Some(LineContent::Directive(Directive::Res(Expr::Number(1))))
        );
    }

    #[test]
    fn parses_byte_directive_mixed() {
        assert_eq!(
            parse(".byte \"HI\", 0, $FF").content,
            Some(LineContent::Directive(Directive::Byte(vec![
                ByteItem::Str("HI".into()),
                ByteItem::Expr(Expr::Number(0)),
                ByteItem::Expr(Expr::Number(0xFF)),
            ])))
        );
    }
}
