use crate::ast::*;
use crate::token::{Token, TokenKind};

#[derive(Debug, Clone)]
pub struct ParseError {
    pub msg: String,
    pub line: usize,
    pub col: usize,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.col, self.msg)
    }
}

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Parser { tokens, pos: 0 }
    }

    pub fn parse_program(&mut self) -> Result<Program, ParseError> {
        let mut decls = Vec::new();
        while !self.check(&TokenKind::Eof) {
            decls.push(self.parse_decl()?);
        }
        Ok(Program { decls })
    }

    // ---- token stream helpers ----

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn check(&self, kind: &TokenKind) -> bool {
        self.peek_kind() == kind
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: TokenKind, what: &str) -> Result<Token, ParseError> {
        if self.check(&kind) {
            Ok(self.advance())
        } else {
            Err(self.error(format!(
                "expected {what}, found {:?}",
                self.peek_kind()
            )))
        }
    }

    fn expect_ident(&mut self, what: &str) -> Result<String, ParseError> {
        if let TokenKind::Ident(name) = self.peek_kind().clone() {
            self.advance();
            Ok(name)
        } else {
            Err(self.error(format!("expected {what}, found {:?}", self.peek_kind())))
        }
    }

    fn expect_int_literal(&mut self, what: &str) -> Result<i64, ParseError> {
        if let TokenKind::IntLiteral(v) = self.peek_kind().clone() {
            self.advance();
            Ok(v)
        } else {
            Err(self.error(format!("expected {what}, found {:?}", self.peek_kind())))
        }
    }

    fn error(&self, msg: impl Into<String>) -> ParseError {
        ParseError {
            msg: msg.into(),
            line: self.peek().line,
            col: self.peek().col,
        }
    }

    // ---- declarations ----

    fn parse_decl(&mut self) -> Result<Decl, ParseError> {
        if self.check(&TokenKind::KwFn) {
            Ok(Decl::Func(self.parse_func_decl()?))
        } else {
            let vd = self.parse_var_decl_no_semi()?;
            self.expect(TokenKind::Semicolon, "';' after variable declaration")?;
            Ok(Decl::Var(vd))
        }
    }

    fn parse_type(&mut self) -> Result<Type, ParseError> {
        let ty = match self.peek_kind() {
            TokenKind::KwByte => Type::Byte,
            TokenKind::KwInt => Type::Int,
            TokenKind::KwBool => Type::Bool,
            other => return Err(self.error(format!("expected a type, found {other:?}"))),
        };
        self.advance();
        Ok(ty)
    }

    fn parse_var_decl_no_semi(&mut self) -> Result<VarDecl, ParseError> {
        let mut ty = self.parse_type()?;
        let name = self.expect_ident("variable name")?;

        if self.eat(&TokenKind::LBracket) {
            let len = self.expect_int_literal("array length")?;
            self.expect(TokenKind::RBracket, "']' after array length")?;
            ty = Type::Array(Box::new(ty), len as usize);
        }

        let init = if self.eat(&TokenKind::Assign) {
            if self.check(&TokenKind::LBrace) {
                Some(Initializer::ArrayLiteral(self.parse_array_literal()?))
            } else {
                Some(Initializer::Expr(self.parse_expr()?))
            }
        } else {
            None
        };

        Ok(VarDecl { ty, name, init })
    }

    fn parse_array_literal(&mut self) -> Result<Vec<Expr>, ParseError> {
        self.expect(TokenKind::LBrace, "'{'")?;
        let mut items = Vec::new();
        if !self.check(&TokenKind::RBrace) {
            items.push(self.parse_expr()?);
            while self.eat(&TokenKind::Comma) {
                items.push(self.parse_expr()?);
            }
        }
        self.expect(TokenKind::RBrace, "'}' after array literal")?;
        Ok(items)
    }

    fn parse_param(&mut self) -> Result<Param, ParseError> {
        let ty = self.parse_type()?;
        let name = self.expect_ident("parameter name")?;
        Ok(Param { ty, name })
    }

    fn parse_func_decl(&mut self) -> Result<FuncDecl, ParseError> {
        self.expect(TokenKind::KwFn, "'fn'")?;
        let name = self.expect_ident("function name")?;
        self.expect(TokenKind::LParen, "'(' after function name")?;

        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            params.push(self.parse_param()?);
            while self.eat(&TokenKind::Comma) {
                params.push(self.parse_param()?);
            }
        }
        self.expect(TokenKind::RParen, "')' after parameters")?;

        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };

        let body = self.parse_block()?;
        Ok(FuncDecl {
            name,
            params,
            ret,
            body,
        })
    }

    // ---- statements ----

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        self.expect(TokenKind::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(TokenKind::RBrace, "'}'")?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        match self.peek_kind() {
            TokenKind::KwByte | TokenKind::KwInt | TokenKind::KwBool => {
                let vd = self.parse_var_decl_no_semi()?;
                self.expect(TokenKind::Semicolon, "';' after variable declaration")?;
                Ok(Stmt::VarDecl(vd))
            }
            TokenKind::KwIf => self.parse_if(),
            TokenKind::KwWhile => self.parse_while(),
            TokenKind::KwFor => self.parse_for(),
            TokenKind::KwReturn => {
                self.advance();
                let value = if self.check(&TokenKind::Semicolon) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect(TokenKind::Semicolon, "';' after return")?;
                Ok(Stmt::Return(value))
            }
            TokenKind::AsmBlock(_) => {
                let tok = self.advance();
                let TokenKind::AsmBlock(text) = tok.kind else {
                    unreachable!()
                };
                Ok(Stmt::Asm(text))
            }
            TokenKind::LBrace => Ok(Stmt::Block(self.parse_block()?)),
            TokenKind::Ident(_) => self.parse_assign_or_expr_stmt(),
            other => Err(self.error(format!("unexpected token in statement: {other:?}"))),
        }
    }

    /// Ident-led statements are ambiguous between an assignment
    /// (`x = ...;`, `arr[i] = ...;`) and a plain expression statement
    /// (`f(x);`). Tries an lvalue parse first; on failure to find a
    /// following `=`, rewinds and reparses as a general expression.
    fn parse_assign_or_expr_stmt(&mut self) -> Result<Stmt, ParseError> {
        let checkpoint = self.pos;

        if let Some(target) = self.try_parse_lvalue() {
            if self.eat(&TokenKind::Assign) {
                let value = self.parse_expr()?;
                self.expect(TokenKind::Semicolon, "';' after assignment")?;
                return Ok(Stmt::Assign { target, value });
            }
        }

        self.pos = checkpoint;
        let expr = self.parse_expr()?;
        self.expect(TokenKind::Semicolon, "';' after expression statement")?;
        Ok(Stmt::ExprStmt(expr))
    }

    fn try_parse_lvalue(&mut self) -> Option<LValue> {
        let TokenKind::Ident(name) = self.peek_kind().clone() else {
            return None;
        };
        self.advance();

        let index = if self.check(&TokenKind::LBracket) {
            self.advance();
            let idx = self.parse_expr().ok()?;
            if !self.check(&TokenKind::RBracket) {
                return None;
            }
            self.advance();
            Some(idx)
        } else {
            None
        };

        Some(LValue { name, index })
    }

    fn parse_if(&mut self) -> Result<Stmt, ParseError> {
        self.expect(TokenKind::KwIf, "'if'")?;
        self.expect(TokenKind::LParen, "'(' after 'if'")?;
        let cond = self.parse_expr()?;
        self.expect(TokenKind::RParen, "')' after condition")?;
        let then_block = self.parse_block()?;

        let else_block = if self.eat(&TokenKind::KwElse) {
            if self.check(&TokenKind::KwIf) {
                Some(vec![self.parse_if()?])
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };

        Ok(Stmt::If {
            cond,
            then_block,
            else_block,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt, ParseError> {
        self.expect(TokenKind::KwWhile, "'while'")?;
        self.expect(TokenKind::LParen, "'(' after 'while'")?;
        let cond = self.parse_expr()?;
        self.expect(TokenKind::RParen, "')' after condition")?;
        let body = self.parse_block()?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_for(&mut self) -> Result<Stmt, ParseError> {
        self.expect(TokenKind::KwFor, "'for'")?;
        self.expect(TokenKind::LParen, "'(' after 'for'")?;
        let var = self.expect_ident("loop variable")?;
        self.expect(TokenKind::Assign, "'=' after loop variable")?;
        let start = self.parse_expr()?;
        self.expect(TokenKind::KwTo, "'to' in for-loop range")?;
        let end = self.parse_expr()?;
        self.expect(TokenKind::RParen, "')' after for-loop range")?;
        let body = self.parse_block()?;
        Ok(Stmt::For {
            var,
            start,
            end,
            body,
        })
    }

    // ---- expressions (precedence climbing) ----

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and()?;
        while self.check(&TokenKind::OrOr) {
            self.advance();
            let right = self.parse_and()?;
            left = Expr::Binary(BinOp::Or, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_equality()?;
        while self.check(&TokenKind::AndAnd) {
            self.advance();
            let right = self.parse_equality()?;
            left = Expr::Binary(BinOp::And, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_relational()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::NotEq => BinOp::Ne,
                _ => break,
            };
            self.advance();
            let right = self.parse_relational()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_relational(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_additive()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let right = self.parse_additive()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek_kind() {
            TokenKind::Minus => {
                self.advance();
                Ok(Expr::Unary(UnaryOp::Neg, Box::new(self.parse_unary()?)))
            }
            TokenKind::Bang => {
                self.advance();
                Ok(Expr::Unary(UnaryOp::Not, Box::new(self.parse_unary()?)))
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        match self.peek_kind().clone() {
            TokenKind::IntLiteral(v) => {
                self.advance();
                Ok(Expr::IntLiteral(v))
            }
            TokenKind::KwTrue => {
                self.advance();
                Ok(Expr::BoolLiteral(true))
            }
            TokenKind::KwFalse => {
                self.advance();
                Ok(Expr::BoolLiteral(false))
            }
            TokenKind::LParen => {
                self.advance();
                let e = self.parse_expr()?;
                self.expect(TokenKind::RParen, "')' after expression")?;
                Ok(e)
            }
            TokenKind::Ident(name) => {
                self.advance();
                if self.eat(&TokenKind::LParen) {
                    let mut args = Vec::new();
                    if !self.check(&TokenKind::RParen) {
                        args.push(self.parse_expr()?);
                        while self.eat(&TokenKind::Comma) {
                            args.push(self.parse_expr()?);
                        }
                    }
                    self.expect(TokenKind::RParen, "')' after call arguments")?;
                    Ok(Expr::Call(name, args))
                } else if self.eat(&TokenKind::LBracket) {
                    let idx = self.parse_expr()?;
                    self.expect(TokenKind::RBracket, "']' after array index")?;
                    Ok(Expr::Index(Box::new(Expr::Ident(name)), Box::new(idx)))
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            other => Err(self.error(format!("expected an expression, found {other:?}"))),
        }
    }
}

pub fn parse(tokens: Vec<Token>) -> Result<Program, ParseError> {
    Parser::new(tokens).parse_program()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse_src(src: &str) -> Program {
        let tokens = Lexer::new(src).tokenize().expect("lex failed");
        parse(tokens).expect("parse failed")
    }

    #[test]
    fn parses_global_var_decl() {
        let prog = parse_src("byte x = 10;");
        assert_eq!(
            prog.decls,
            vec![Decl::Var(VarDecl {
                ty: Type::Byte,
                name: "x".into(),
                init: Some(Initializer::Expr(Expr::IntLiteral(10))),
            })]
        );
    }

    #[test]
    fn parses_array_decl() {
        let prog = parse_src("byte buf[10];");
        assert_eq!(
            prog.decls,
            vec![Decl::Var(VarDecl {
                ty: Type::Array(Box::new(Type::Byte), 10),
                name: "buf".into(),
                init: None,
            })]
        );
    }

    #[test]
    fn parses_array_literal_initializer() {
        let prog = parse_src("byte sprite[4] = {1, 1, 0, 1};");
        assert_eq!(
            prog.decls,
            vec![Decl::Var(VarDecl {
                ty: Type::Array(Box::new(Type::Byte), 4),
                name: "sprite".into(),
                init: Some(Initializer::ArrayLiteral(vec![
                    Expr::IntLiteral(1),
                    Expr::IntLiteral(1),
                    Expr::IntLiteral(0),
                    Expr::IntLiteral(1),
                ])),
            })]
        );
    }

    #[test]
    fn parses_expr_precedence() {
        let prog = parse_src("byte x = 1 + 2 * 3;");
        let Decl::Var(vd) = &prog.decls[0] else {
            panic!()
        };
        assert_eq!(
            vd.init,
            Some(Initializer::Expr(Expr::Binary(
                BinOp::Add,
                Box::new(Expr::IntLiteral(1)),
                Box::new(Expr::Binary(
                    BinOp::Mul,
                    Box::new(Expr::IntLiteral(2)),
                    Box::new(Expr::IntLiteral(3)),
                )),
            )))
        );
    }

    #[test]
    fn parses_if_else_while_for() {
        let src = r#"
            fn main() {
                if (x == 0) {
                    x = 1;
                } else {
                    x = 2;
                }
                while (x < 10) {
                    x = x + 1;
                }
                for (i = 0 to 9) {
                    plot(i);
                }
            }
        "#;
        let prog = parse_src(src);
        let Decl::Func(f) = &prog.decls[0] else {
            panic!()
        };
        assert_eq!(f.body.len(), 3);
        assert!(matches!(f.body[0], Stmt::If { .. }));
        assert!(matches!(f.body[1], Stmt::While { .. }));
        assert!(matches!(f.body[2], Stmt::For { .. }));
    }

    #[test]
    fn parses_array_assignment() {
        let prog = parse_src("fn main() { buf[0] = 5; }");
        let Decl::Func(f) = &prog.decls[0] else {
            panic!()
        };
        assert_eq!(
            f.body[0],
            Stmt::Assign {
                target: LValue {
                    name: "buf".into(),
                    index: Some(Expr::IntLiteral(0)),
                },
                value: Expr::IntLiteral(5),
            }
        );
    }

    #[test]
    fn parses_call_expr_statement() {
        let prog = parse_src("fn main() { plot(x, y); }");
        let Decl::Func(f) = &prog.decls[0] else {
            panic!()
        };
        assert_eq!(
            f.body[0],
            Stmt::ExprStmt(Expr::Call(
                "plot".into(),
                vec![Expr::Ident("x".into()), Expr::Ident("y".into())],
            ))
        );
    }

    #[test]
    fn parses_asm_block_statement() {
        let prog = parse_src("fn main() { asm { LDA #$01\nSTA $C030 } }");
        let Decl::Func(f) = &prog.decls[0] else {
            panic!()
        };
        assert_eq!(f.body[0], Stmt::Asm(" LDA #$01\nSTA $C030 ".to_string()));
    }

    #[test]
    fn parses_function_with_params_and_return_type() {
        let prog = parse_src("fn add(byte a, byte b) -> byte { return a + b; }");
        let Decl::Func(f) = &prog.decls[0] else {
            panic!()
        };
        assert_eq!(f.params.len(), 2);
        assert_eq!(f.ret, Some(Type::Byte));
        assert_eq!(
            f.body[0],
            Stmt::Return(Some(Expr::Binary(
                BinOp::Add,
                Box::new(Expr::Ident("a".into())),
                Box::new(Expr::Ident("b".into())),
            )))
        );
    }
}
