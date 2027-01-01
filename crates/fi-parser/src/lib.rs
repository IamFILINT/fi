use fi_diagnostics::{Diagnostic, DiagnosticBag, Span};
use fi_lexer::{Token, TokenKind};
use fi_syntax::{
    BinOp, Block, Effect, Expr, ExternBlock, ExternFunction, Function, Ident, OptimizeDecl, Param,
    Program, PromptDecl, RecordDecl, RecordField, Stmt, TestDecl, ToolDecl, TypeKind, TypeRef,
    UnOp,
};

pub fn parse(tokens: Vec<Token>) -> (Program, DiagnosticBag) {
    let mut parser = Parser {
        tokens,
        pos: 0,
        diagnostics: DiagnosticBag::new(),
        in_test: false,
    };
    parser.program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    diagnostics: DiagnosticBag,
    in_test: bool,
}

impl Parser {
    fn program(&mut self) -> (Program, DiagnosticBag) {
        let mut functions = Vec::new();
        let mut tests = Vec::new();
        let mut records = Vec::new();
        let mut prompts = Vec::new();
        let mut optimizes = Vec::new();
        let mut tools = Vec::new();
        let mut externs = Vec::new();
        while !self.check(&TokenKind::Eof) {
            if self.check(&TokenKind::Fn) {
                functions.push(self.function());
            } else if self.check(&TokenKind::Test) {
                tests.push(self.test_decl());
            } else if self.check(&TokenKind::Record) {
                records.push(self.record_decl());
            } else if self.check(&TokenKind::Prompt) {
                prompts.push(self.prompt_decl());
            } else if self.check(&TokenKind::Optimize) {
                optimizes.push(self.optimize_decl());
            } else if self.check(&TokenKind::Tool) {
                tools.push(self.tool_decl());
            } else if self.check(&TokenKind::Extern) {
                externs.push(self.extern_block());
            } else {
                let token = self.peek().clone();
                self.diagnostics.push(
                    Diagnostic::error("E0201", format!("unexpected {}", token.kind.display()))
                        .label(
                            token.span,
                            "expected `fn`, `record`, `prompt`, `optimize`, `tool`, `extern`, or `test` at the top level",
                        ),
                );
                self.recover_top_level();
            }
        }
        (
            Program {
                functions,
                tests,
                records,
                prompts,
                optimizes,
                tools,
                externs,
            },
            std::mem::take(&mut self.diagnostics),
        )
    }

    fn function(&mut self) -> Function {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Fn, "`fn`");
        let name = self.ident("function name");
        let params = self.params();
        self.expect(&TokenKind::Arrow, "`->` before the return type");
        let ret = self.type_ref();
        let effects = self.effects();
        let body = self.block();
        let span = Span::new(start, body.span.end);
        Function {
            name,
            params,
            ret,
            effects,
            body,
            span,
        }
    }

    fn test_decl(&mut self) -> TestDecl {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Test, "`test`");
        let name_token = self.peek().clone();
        let name = match &name_token.kind {
            TokenKind::Str(name) => {
                self.pos += 1;
                name.clone()
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0202", "expected a string test name")
                        .label(name_token.span, "write e.g. `test \"adds\" { ... }`"),
                );
                String::new()
            }
        };
        let previous = self.in_test;
        self.in_test = true;
        let body = self.block();
        self.in_test = previous;
        let span = Span::new(start, body.span.end);
        TestDecl {
            name,
            name_span: name_token.span,
            body,
            span,
        }
    }

    fn record_decl(&mut self) -> RecordDecl {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Record, "`record`");
        let name = self.ident("record name");
        self.expect(&TokenKind::LBrace, "`{` to start a record");
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let field_name = self.ident("field name");
            self.expect(&TokenKind::Colon, "`:` before field type");
            let ty = self.type_ref();
            fields.push(RecordField {
                name: field_name,
                ty,
            });
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        let span = Span::new(start, self.peek().span.end);
        self.expect(&TokenKind::RBrace, "`}` to close the record");
        RecordDecl { name, fields, span }
    }

    fn prompt_decl(&mut self) -> PromptDecl {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Prompt, "`prompt`");
        let name = self.ident("prompt name");
        let params = self.params();
        self.expect(&TokenKind::Arrow, "`->` before the prompt return type");
        let ret = self.type_ref();
        self.expect(&TokenKind::LBrace, "`{` to start the prompt body");
        let body = self.expr();
        let span = Span::new(start, self.peek().span.end);
        self.expect(&TokenKind::RBrace, "`}` to close the prompt body");
        PromptDecl {
            name,
            params,
            ret,
            body: Box::new(body),
            span,
        }
    }

    fn optimize_decl(&mut self) -> OptimizeDecl {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Optimize, "`optimize`");
        let name_token = self.peek().clone();
        let name = match &name_token.kind {
            TokenKind::Str(name) => {
                self.pos += 1;
                name.clone()
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0202", "expected a string optimize name")
                        .label(name_token.span, "write e.g. `optimize \"best\" { ... }`"),
                );
                String::new()
            }
        };
        self.expect(&TokenKind::LBrace, "`{` to start an optimize block");
        self.expect(&TokenKind::Prompt, "`prompt` in optimize block");
        let prompt = self.ident("prompt name");
        self.expect(&TokenKind::Semi, "`;` after optimize prompt");
        self.expect(&TokenKind::Candidates, "`candidates` in optimize block");
        let candidates = self.string_list("candidate");
        self.expect(&TokenKind::Semi, "`;` after candidates");
        self.expect(&TokenKind::Metrics, "`metrics` in optimize block");
        let metrics = self.string_list("metric");
        self.expect(&TokenKind::Semi, "`;` after metrics");
        let end = self.peek().span.end;
        self.expect(&TokenKind::RBrace, "`}` to close the optimize block");
        OptimizeDecl {
            name,
            prompt,
            candidates,
            metrics,
            span: Span::new(start, end),
        }
    }

    fn tool_decl(&mut self) -> ToolDecl {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Tool, "`tool`");
        let name = self.ident("tool name");
        let params = self.params();
        self.expect(&TokenKind::Arrow, "`->` before the tool return type");
        let ret = self.type_ref();
        let body = self.block();
        let span = Span::new(start, body.span.end);
        ToolDecl {
            name,
            params,
            ret,
            body,
            span,
        }
    }

    fn extern_block(&mut self) -> ExternBlock {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Extern, "`extern`");
        let abi_token = self.peek().clone();
        let abi = match &abi_token.kind {
            TokenKind::Str(s) => {
                self.pos += 1;
                s.clone()
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0202", "expected an ABI string after `extern`").label(
                        abi_token.span,
                        "write e.g. `extern \"C\" from \"lib.so\" { ... }`",
                    ),
                );
                String::new()
            }
        };
        self.expect(&TokenKind::From, "`from` in extern block");
        let lib_token = self.peek().clone();
        let library = match &lib_token.kind {
            TokenKind::Str(s) => {
                self.pos += 1;
                s.clone()
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0202", "expected a library path string after `from`")
                        .label(lib_token.span, "write e.g. `from \"libmath.so\"`"),
                );
                String::new()
            }
        };
        self.expect(&TokenKind::LBrace, "`{` to start extern block");
        let mut functions = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.check(&TokenKind::Fn) {
                let fstart = self.peek().span.start;
                self.expect(&TokenKind::Fn, "`fn`");
                let name = self.ident("extern function name");
                let params = self.params();
                self.expect(&TokenKind::Arrow, "`->` before return type");
                let ret = self.type_ref();
                let end = self.peek().span.end;
                self.expect(&TokenKind::Semi, "`;` after extern function declaration");
                functions.push(ExternFunction {
                    name,
                    params,
                    ret,
                    span: Span::new(fstart, end),
                });
            } else {
                let token = self.peek().clone();
                self.diagnostics.push(
                    Diagnostic::error("E0201", format!("unexpected {}", token.kind.display()))
                        .label(token.span, "expected `fn` declaration in extern block"),
                );
                self.pos += 1;
            }
        }
        let end = self.peek().span.end;
        self.expect(&TokenKind::RBrace, "`}` to close extern block");
        ExternBlock {
            abi,
            library,
            functions,
            span: Span::new(start, end),
        }
    }

    fn string_list(&mut self, item: &str) -> Vec<String> {
        let mut values = Vec::new();
        loop {
            let token = self.peek().clone();
            match &token.kind {
                TokenKind::Str(value) => {
                    self.pos += 1;
                    values.push(value.clone());
                }
                _ => {
                    self.diagnostics.push(
                        Diagnostic::error("E0202", format!("expected a string {}", item))
                            .label(token.span, format!("write e.g. \"{}\"", item)),
                    );
                    break;
                }
            }
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        values
    }

    fn params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        if !self.match_token(&TokenKind::LParen) {
            self.diagnostics.push(
                Diagnostic::error("E0202", "expected `(` after function name")
                    .label(self.peek().span, "missing parameter list"),
            );
            return params;
        }
        while !self.check(&TokenKind::RParen) && !self.check(&TokenKind::Eof) {
            let name = self.ident("parameter name");
            self.expect(&TokenKind::Colon, "`:` before parameter type");
            let ty = self.type_ref();
            params.push(Param { name, ty });
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)` after parameters");
        params
    }

    fn effects(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        if !self.match_token(&TokenKind::Effects) {
            return effects;
        }
        loop {
            let token = self.peek().clone();
            match &token.kind {
                TokenKind::Ident(name) => {
                    self.pos += 1;
                    match Effect::parse(name) {
                        Some(effect) => effects.push(effect),
                        None => self.diagnostics.push(
                            Diagnostic::error("E0402", format!("unknown effect `{}`", name)).label(
                                token.span,
                                "valid effects are `io`, `agent`, `ffi`, and `py`",
                            ),
                        ),
                    }
                }
                TokenKind::Agent => {
                    self.pos += 1;
                    effects.push(Effect::Agent);
                }
                TokenKind::Ffi => {
                    self.pos += 1;
                    effects.push(Effect::Ffi);
                }
                TokenKind::Py => {
                    self.pos += 1;
                    effects.push(Effect::Py);
                }
                _ => {
                    self.diagnostics.push(
                        Diagnostic::error("E0202", "expected effect name")
                            .label(token.span, "write `io`, `agent`, `ffi`, or `py`"),
                    );
                    break;
                }
            }
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        effects
    }

    fn type_ref(&mut self) -> TypeRef {
        let token = self.peek().clone();
        let (kind, span) = match &token.kind {
            TokenKind::Ident(name) if name == "int" => {
                self.pos += 1;
                (TypeKind::Int, token.span)
            }
            TokenKind::Ident(name) if name == "float" => {
                self.pos += 1;
                (TypeKind::Float, token.span)
            }
            TokenKind::Ident(name) if name == "bool" => {
                self.pos += 1;
                (TypeKind::Bool, token.span)
            }
            TokenKind::Ident(name) if name == "str" => {
                self.pos += 1;
                (TypeKind::Str, token.span)
            }
            TokenKind::Ident(name) if name == "bytes" => {
                self.pos += 1;
                (TypeKind::Bytes, token.span)
            }
            TokenKind::Ident(name) if name == "unit" => {
                self.pos += 1;
                (TypeKind::Unit, token.span)
            }
            TokenKind::Ident(name) if name == "tensor" => {
                self.pos += 1;
                self.expect(&TokenKind::LBracket, "`[` after `tensor`");
                let mut dims = Vec::new();
                loop {
                    let dim = self.peek().clone();
                    match dim.kind {
                        TokenKind::Int(value) if value > 0 => {
                            self.pos += 1;
                            dims.push(value as usize);
                        }
                        TokenKind::Int(_) => {
                            self.pos += 1;
                            self.diagnostics.push(
                                Diagnostic::error("E0202", "tensor dimensions must be positive")
                                    .label(dim.span, "this dimension is not positive"),
                            );
                            dims.push(1);
                        }
                        _ => {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    "E0202",
                                    "tensor dimensions must be integer literals",
                                )
                                .label(dim.span, "expected a positive integer literal"),
                            );
                            dims.push(1);
                        }
                    }
                    if !self.match_token(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket, "`]` after tensor dimensions");
                if dims.is_empty() {
                    self.diagnostics.push(
                        Diagnostic::error("E0202", "tensor needs at least one dimension")
                            .label(token.span, "write e.g. `tensor[3, 2]`"),
                    );
                    dims.push(1);
                }
                (
                    TypeKind::Tensor(dims),
                    token.span.merge(self.tokens[self.pos - 1].span),
                )
            }
            TokenKind::Ident(name) => {
                self.pos += 1;
                (TypeKind::Named(name.clone()), token.span)
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0202", "expected a type")
                        .label(token.span, "expected a type name here"),
                );
                (TypeKind::Named("?".to_string()), token.span)
            }
        };
        TypeRef { kind, span }
    }

    fn block(&mut self) -> Block {
        let start = self.peek().span.start;
        if !self.match_token(&TokenKind::LBrace) {
            self.expect(&TokenKind::LBrace, "`{` to start a block");
            return Block {
                stmts: Vec::new(),
                tail: None,
                span: Span::new(start, start),
            };
        }
        let mut stmts = Vec::new();
        let mut tail = None;
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.check(&TokenKind::Let) {
                stmts.push(self.let_stmt());
                continue;
            }
            if self.check(&TokenKind::Return) {
                stmts.push(self.return_stmt());
                continue;
            }
            if self.check(&TokenKind::While) {
                stmts.push(self.while_stmt());
                continue;
            }
            if self.in_test && self.check(&TokenKind::AtAt) {
                stmts.push(self.test_assert_stmt());
                continue;
            }
            if self.check(&TokenKind::Assert) || self.check(&TokenKind::Check) {
                stmts.push(self.validation_stmt());
                continue;
            }
            if matches!(&self.peek().kind, TokenKind::Ident(_))
                && self
                    .tokens
                    .get(self.pos + 1)
                    .is_some_and(|t| t.kind == TokenKind::Eq)
            {
                stmts.push(self.assign_stmt());
                continue;
            }
            let expr = self.expr();
            if self.match_token(&TokenKind::Semi) {
                stmts.push(Stmt::Expr {
                    span: expr.span(),
                    value: expr,
                });
            } else {
                tail = Some(Box::new(expr));
                break;
            }
        }
        let end_token = self.peek().clone();
        self.expect(&TokenKind::RBrace, "`}` to close the block");
        let end = if end_token.kind == TokenKind::RBrace {
            end_token.span.end
        } else {
            end_token.span.start
        };
        Block {
            stmts,
            tail,
            span: Span::new(start, end),
        }
    }

    fn let_stmt(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Let, "`let`");
        let mutable = matches!(&self.peek().kind, TokenKind::Ident(name) if name == "mut")
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            );
        if mutable {
            self.pos += 1;
        }
        let name = self.ident("variable name");
        let ty = if self.match_token(&TokenKind::Colon) {
            Some(self.type_ref())
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "`=` in `let` binding");
        let value = self.expr();
        let end = self.peek().span.start;
        self.expect(&TokenKind::Semi, "`;` after `let` binding");
        Stmt::Let {
            name,
            mutable,
            ty,
            value,
            span: Span::new(start, end),
        }
    }

    fn assign_stmt(&mut self) -> Stmt {
        let name = self.ident("variable name");
        let start = name.span.start;
        self.expect(&TokenKind::Eq, "`=` in assignment");
        let value = self.expr();
        let end = self.peek().span.start;
        self.expect(&TokenKind::Semi, "`;` after assignment");
        Stmt::Assign {
            name,
            value,
            span: Span::new(start, end),
        }
    }

    fn return_stmt(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.expect(&TokenKind::Return, "`return`");
        let value = self.expr();
        let end = self.peek().span.start;
        self.expect(&TokenKind::Semi, "`;` after `return`");
        Stmt::Return {
            value,
            span: Span::new(start, end),
        }
    }

    fn while_stmt(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.expect(&TokenKind::While, "`while`");
        let cond = self.expr();
        let body = self.block();
        let end = body.span.end;
        Stmt::While {
            cond,
            body,
            span: Span::new(start, end),
        }
    }

    fn test_assert_stmt(&mut self) -> Stmt {
        let start = self.peek().span.start;
        self.expect(&TokenKind::AtAt, "`@@`");
        self.expect(&TokenKind::Assert, "`assert` after `@@`");
        let cond = self.expr();
        let message = self.validation_message();
        self.expect(&TokenKind::Semi, "`;` after test assertion");
        let span = Span::new(start, self.peek().span.start);
        Stmt::Assert {
            cond,
            message,
            span,
        }
    }

    fn validation_stmt(&mut self) -> Stmt {
        let start = self.peek().span.start;
        let is_assert = if self.match_token(&TokenKind::Assert) {
            true
        } else {
            self.expect(&TokenKind::Check, "`check`");
            false
        };
        let cond = self.expr();
        let message = self.validation_message();
        self.expect(&TokenKind::Semi, "`;` after validation statement");
        let span = Span::new(start, self.peek().span.start);
        if is_assert {
            Stmt::Assert {
                cond,
                message,
                span,
            }
        } else {
            Stmt::Check {
                cond,
                message,
                span,
            }
        }
    }

    fn validation_message(&mut self) -> Option<String> {
        if !self.match_token(&TokenKind::Comma) {
            return None;
        }
        let token = self.peek().clone();
        if let TokenKind::Str(value) = &token.kind {
            self.pos += 1;
            Some(value.clone())
        } else {
            self.diagnostics.push(
                Diagnostic::error("E0202", "expected a string validation message")
                    .label(token.span, "write `, \"message\"` here"),
            );
            None
        }
    }

    fn expr(&mut self) -> Expr {
        self.or_expr()
    }

    fn or_expr(&mut self) -> Expr {
        let mut lhs = self.and_expr();
        while self.match_token(&TokenKind::OrOr) {
            let rhs = self.and_expr();
            lhs = binary(BinOp::Or, lhs, rhs);
        }
        lhs
    }

    fn and_expr(&mut self) -> Expr {
        let mut lhs = self.equality_expr();
        while self.match_token(&TokenKind::AndAnd) {
            let rhs = self.equality_expr();
            lhs = binary(BinOp::And, lhs, rhs);
        }
        lhs
    }

    fn equality_expr(&mut self) -> Expr {
        let mut lhs = self.comparison_expr();
        loop {
            let op = if self.match_token(&TokenKind::EqEq) {
                BinOp::Eq
            } else if self.match_token(&TokenKind::Ne) {
                BinOp::Ne
            } else {
                break;
            };
            let rhs = self.comparison_expr();
            lhs = binary(op, lhs, rhs);
        }
        lhs
    }

    fn comparison_expr(&mut self) -> Expr {
        let mut lhs = self.term_expr();
        loop {
            let op = if self.match_token(&TokenKind::Lt) {
                BinOp::Lt
            } else if self.match_token(&TokenKind::Le) {
                BinOp::Le
            } else if self.match_token(&TokenKind::Gt) {
                BinOp::Gt
            } else if self.match_token(&TokenKind::Ge) {
                BinOp::Ge
            } else {
                break;
            };
            let rhs = self.term_expr();
            lhs = binary(op, lhs, rhs);
        }
        lhs
    }

    fn term_expr(&mut self) -> Expr {
        let mut lhs = self.factor_expr();
        loop {
            let op = if self.match_token(&TokenKind::Plus) {
                BinOp::Add
            } else if self.match_token(&TokenKind::Minus) {
                BinOp::Sub
            } else {
                break;
            };
            let rhs = self.factor_expr();
            lhs = binary(op, lhs, rhs);
        }
        lhs
    }

    fn factor_expr(&mut self) -> Expr {
        let mut lhs = self.unary_expr();
        loop {
            let op = if self.match_token(&TokenKind::Star) {
                BinOp::Mul
            } else if self.match_token(&TokenKind::Slash) {
                BinOp::Div
            } else if self.match_token(&TokenKind::Percent) {
                BinOp::Mod
            } else {
                break;
            };
            let rhs = self.unary_expr();
            lhs = binary(op, lhs, rhs);
        }
        lhs
    }

    fn unary_expr(&mut self) -> Expr {
        let token = self.peek().clone();
        let op = if self.match_token(&TokenKind::Minus) {
            Some(UnOp::Neg)
        } else if self.match_token(&TokenKind::Bang) {
            Some(UnOp::Not)
        } else {
            None
        };
        if let Some(op) = op {
            let expr = self.unary_expr();
            let span = token.span.merge(expr.span());
            return Expr::Unary {
                op,
                expr: Box::new(expr),
                span,
            };
        }
        self.call_expr()
    }

    fn call_expr(&mut self) -> Expr {
        let mut expr = self.primary();
        loop {
            if self.match_token(&TokenKind::LParen) {
                let mut args = Vec::new();
                while !self.check(&TokenKind::RParen) && !self.check(&TokenKind::Eof) {
                    args.push(self.expr());
                    if !self.match_token(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.peek().span.end;
                self.expect(&TokenKind::RParen, "`)` after call arguments");
                let span = expr.span().merge(Span::new(end.saturating_sub(1), end));
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                    span,
                };
                continue;
            }
            if self.match_token(&TokenKind::Dot) {
                let name = self.ident("field name");
                let span = expr.span().merge(name.span);
                expr = Expr::FieldAccess {
                    value: Box::new(expr),
                    name,
                    span,
                };
                continue;
            }
            if self.match_token(&TokenKind::LBracket) {
                let start_expr = self.expr();
                if self.match_token(&TokenKind::DotDot) {
                    let end_expr = self.expr();
                    let end = self.peek().span.end;
                    self.expect(&TokenKind::RBracket, "`]` after slice");
                    let span = expr.span().merge(Span::new(end.saturating_sub(1), end));
                    expr = Expr::Slice {
                        value: Box::new(expr),
                        start: Box::new(start_expr),
                        end: Box::new(end_expr),
                        span,
                    };
                } else {
                    let end = self.peek().span.end;
                    self.expect(&TokenKind::RBracket, "`]` after index");
                    let span = expr.span().merge(Span::new(end.saturating_sub(1), end));
                    expr = Expr::Index {
                        value: Box::new(expr),
                        index: Box::new(start_expr),
                        span,
                    };
                }
                continue;
            }
            break;
        }
        expr
    }

    fn primary(&mut self) -> Expr {
        let token = self.peek().clone();
        match token.kind {
            TokenKind::Int(value) => {
                self.pos += 1;
                Expr::Int(value, token.span)
            }
            TokenKind::Float(value) => {
                self.pos += 1;
                Expr::Float(value, token.span)
            }
            TokenKind::Str(value) => {
                self.pos += 1;
                Expr::Str(value, token.span)
            }
            TokenKind::Bytes(value) => {
                self.pos += 1;
                Expr::Bytes(value.clone(), token.span)
            }
            TokenKind::True => {
                self.pos += 1;
                Expr::Bool(true, token.span)
            }
            TokenKind::False => {
                self.pos += 1;
                Expr::Bool(false, token.span)
            }
            TokenKind::Ident(ref name) => {
                if self.record_literal_ahead() {
                    self.record_literal(token.clone())
                } else {
                    self.pos += 1;
                    Expr::Var(Ident::new(name.clone(), token.span))
                }
            }
            TokenKind::LParen => {
                self.pos += 1;
                let expr = self.expr();
                self.expect(&TokenKind::RParen, "`)` after expression");
                expr
            }
            TokenKind::LBrace => Expr::Block(self.block()),
            TokenKind::LBracket => {
                self.pos += 1;
                let mut items = Vec::new();
                while !self.check(&TokenKind::RBracket) && !self.check(&TokenKind::Eof) {
                    items.push(self.expr());
                    if !self.match_token(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.peek().span.end;
                self.expect(&TokenKind::RBracket, "`]` after tensor literal");
                Expr::Tensor(items, Span::new(token.span.start, end))
            }
            TokenKind::If => {
                self.pos += 1;
                let cond = self.expr();
                let then_branch = self.block();
                let else_branch = if self.match_token(&TokenKind::Else) {
                    if self.check(&TokenKind::If) {
                        let nested = self.primary();
                        let span = nested.span();
                        Some(Block {
                            stmts: Vec::new(),
                            tail: Some(Box::new(nested)),
                            span,
                        })
                    } else {
                        Some(self.block())
                    }
                } else {
                    None
                };
                let end = else_branch
                    .as_ref()
                    .map_or(then_branch.span.end, |b| b.span.end);
                Expr::If {
                    cond: Box::new(cond),
                    then_branch,
                    else_branch,
                    span: Span::new(token.span.start, end),
                }
            }
            TokenKind::Agent => {
                self.pos += 1;
                let name = match self.peek().kind.clone() {
                    TokenKind::Str(name) => {
                        self.pos += 1;
                        name
                    }
                    _ => {
                        self.diagnostics.push(
                            Diagnostic::error("E0202", "expected a string agent name")
                                .label(self.peek().span, "write `agent \"name\" { ... }`"),
                        );
                        String::new()
                    }
                };
                let body = self.block();
                let span = token.span.merge(body.span);
                Expr::Agent { name, body, span }
            }
            TokenKind::Chain => {
                self.pos += 1;
                let name = match self.peek().kind.clone() {
                    TokenKind::Str(name) => {
                        self.pos += 1;
                        name
                    }
                    _ => {
                        self.diagnostics.push(
                            Diagnostic::error("E0202", "expected a string chain name")
                                .label(self.peek().span, "write `chain \"name\" { ... }`"),
                        );
                        String::new()
                    }
                };
                let body = self.block();
                let span = token.span.merge(body.span);
                Expr::Chain { name, body, span }
            }
            TokenKind::Eof => {
                self.diagnostics.push(
                    Diagnostic::error("E0203", "unexpected end of file")
                        .label(token.span, "the expression is incomplete"),
                );
                Expr::Unit(token.span)
            }
            _ => {
                self.pos += 1;
                self.diagnostics.push(
                    Diagnostic::error("E0201", format!("unexpected {}", token.kind.display()))
                        .label(token.span, "expected an expression here"),
                );
                Expr::Unit(token.span)
            }
        }
    }

    fn record_literal_ahead(&self) -> bool {
        if !matches!(
            self.token_at(self.pos + 1).map(|token| &token.kind),
            Some(TokenKind::LBrace)
        ) {
            return false;
        }
        match self.token_at(self.pos + 2).map(|token| &token.kind) {
            Some(TokenKind::RBrace) => true,
            Some(TokenKind::Ident(_)) => matches!(
                self.token_at(self.pos + 3).map(|token| &token.kind),
                Some(TokenKind::Colon)
            ),
            _ => false,
        }
    }

    fn token_at(&self, index: usize) -> Option<&Token> {
        self.tokens.get(index)
    }

    fn record_literal(&mut self, token: Token) -> Expr {
        let name = match token.kind.clone() {
            TokenKind::Ident(name) => name,
            _ => String::new(),
        };
        self.pos += 1;
        self.expect(&TokenKind::LBrace, "`{` to start a record literal");
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let field_name = self.ident("field name");
            self.expect(&TokenKind::Colon, "`:` after record field name");
            let value = self.expr();
            fields.push((field_name, value));
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        let end = self.peek().span.end;
        self.expect(&TokenKind::RBrace, "`}` to close a record literal");
        Expr::RecordLiteral {
            name: Ident::new(name, token.span),
            fields,
            span: Span::new(token.span.start, end),
        }
    }

    fn ident(&mut self, what: &str) -> Ident {
        let token = self.peek().clone();
        if let TokenKind::Ident(name) = &token.kind {
            self.pos += 1;
            Ident::new(name.clone(), token.span)
        } else {
            self.diagnostics.push(
                Diagnostic::error("E0202", format!("expected {}", what))
                    .label(token.span, "an identifier is required here"),
            );
            Ident::new(String::from("?"), token.span)
        }
    }

    fn expect(&mut self, expected: &TokenKind, what: &str) {
        if self.check(expected) {
            self.pos += 1;
        } else {
            let token = self.peek().clone();
            self.diagnostics.push(
                Diagnostic::error("E0202", format!("expected {}", what))
                    .label(token.span, format!("found {}", token.kind.display())),
            );
        }
    }

    fn match_token(&mut self, expected: &TokenKind) -> bool {
        if self.check(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn check(&self, expected: &TokenKind) -> bool {
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(expected)
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn recover_top_level(&mut self) {
        while !self.check(&TokenKind::Eof)
            && !self.check(&TokenKind::Fn)
            && !self.check(&TokenKind::Record)
            && !self.check(&TokenKind::Prompt)
            && !self.check(&TokenKind::Optimize)
            && !self.check(&TokenKind::Tool)
            && !self.check(&TokenKind::Test)
        {
            self.pos += 1;
        }
    }
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span().merge(rhs.span());
    Expr::Binary {
        op,
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
        span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_source(source: &str) -> (Program, DiagnosticBag) {
        let (tokens, mut errors) = fi_lexer::tokenize(source);
        let (program, parser_errors) = parse(tokens);
        errors.extend(parser_errors);
        (program, errors)
    }

    #[test]
    fn parses_function() {
        let (program, errors) =
            parse_source("fn main() -> int { let x: int = 1 + 2 * 3; if x > 0 { x } else { 0 } }");
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.functions.len(), 1);
        assert_eq!(program.functions[0].body.stmts.len(), 1);
    }

    #[test]
    fn parses_effects_and_agent() {
        let (program, errors) = parse_source(
            "fn run() -> unit effects agent { agent \"a\" { let s: str = ask(\"q\"); emit(s); } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.functions[0].effects, vec![Effect::Agent]);
    }

    #[test]
    fn reports_missing_brace() {
        let (_, errors) = parse_source("fn main() -> int { 1");
        assert!(errors.has_errors());
    }

    #[test]
    fn parses_tensor_dimensions() {
        let (program, errors) = parse_source("fn f() -> tensor[2, 3] { [1.0, 2.0] }");
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.functions[0].ret.kind, TypeKind::Tensor(vec![2, 3]));
    }

    #[test]
    fn parses_test_block() {
        let (program, errors) = parse_source("test \"adds\" { @@assert 1 + 1 == 2, \"math\"; }");
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.tests.len(), 1);
        assert_eq!(program.tests[0].name, "adds");
        assert!(matches!(
            program.tests[0].body.stmts[0],
            Stmt::Assert { .. }
        ));
    }

    #[test]
    fn recovers_to_next_test_declaration() {
        let (program, errors) = parse_source("; test \"recovered\" { @@assert true; }");
        assert!(errors.has_errors());
        assert_eq!(program.tests.len(), 1);
        assert_eq!(program.tests[0].name, "recovered");
    }

    #[test]
    fn parses_record_declaration_and_field_access() {
        let (program, errors) = parse_source(
            "record Person { name: str, age: int, } fn name(p: Person) -> str { p.name }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.records.len(), 1);
        assert_eq!(program.records[0].fields.len(), 2);
        assert!(matches!(
            program.functions[0].body.tail.as_deref(),
            Some(Expr::FieldAccess { .. })
        ));
    }

    #[test]
    fn parses_record_literals() {
        let (program, errors) = parse_source(
            "record Person { name: str, age: int, } fn make(p: str, a: int) -> Person { Person { name: p, age: a } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        let Some(Expr::RecordLiteral { name, fields, .. }) =
            program.functions[0].body.tail.as_deref()
        else {
            panic!("expected record literal");
        };
        assert_eq!(name.name, "Person");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].0.name, "name");
        assert_eq!(fields[1].0.name, "age");
    }

    #[test]
    fn keeps_if_blocks_from_record_literal_lookahead() {
        let (program, errors) =
            parse_source("fn pick(flag: bool) -> int { if flag { 1 } else { 2 } }");
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert!(matches!(
            program.functions[0].body.tail.as_deref(),
            Some(Expr::If { .. })
        ));
    }

    #[test]
    fn parses_prompt_declaration_and_chain_expression() {
        let (program, errors) = parse_source(
            "prompt Greet(name: str) -> str { \"Hello, \" + name } fn run() -> str effects agent { agent \"a\" { chain \"flow\" { ask(\"q\", choices(\"yes\")) } } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.prompts.len(), 1);
        let Some(Expr::Agent { body, .. }) = program.functions[0].body.tail.as_deref() else {
            panic!("expected agent expression");
        };
        assert!(matches!(body.tail.as_deref(), Some(Expr::Chain { .. })));
    }

    #[test]
    fn parses_optimize_block() {
        let (program, errors) = parse_source(
            "optimize \"best\" { prompt Greet; candidates \"Hello, \", \"Hi, \"; metrics \"greeting\"; }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.optimizes.len(), 1);
        assert_eq!(program.optimizes[0].name, "best");
        assert_eq!(program.optimizes[0].prompt.name, "Greet");
        assert_eq!(program.optimizes[0].candidates.len(), 2);
        assert_eq!(program.optimizes[0].metrics, vec!["greeting"]);
    }

    #[test]
    fn parses_tool_declaration_and_tools_call() {
        let (program, errors) = parse_source(
            "tool Search(query: str) -> str { \"result \" + query } fn main() -> unit effects agent { agent \"a\" { let answer: str = ask_tool(\"q\", tools(Search)); } }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.tools.len(), 1);
        assert_eq!(program.tools[0].name.name, "Search");
        assert_eq!(program.tools[0].params.len(), 1);
    }

    #[test]
    fn recovers_to_next_record_declaration() {
        let (program, errors) = parse_source("; record Person { name: str, }");
        assert!(errors.has_errors());
        assert_eq!(program.records.len(), 1);
        assert_eq!(program.records[0].name.name, "Person");
    }

    #[test]
    fn recovers_next_function_after_missing_return_type() {
        let (program, errors) = parse_source("fn a()\nfn b() -> int { 1 }");
        assert!(errors.has_errors());
        assert!(program
            .functions
            .iter()
            .any(|function| function.name.name == "b"));
    }

    #[test]
    fn reports_tensor_dimension_syntax_errors_as_parser_errors() {
        let (_, errors) = parse_source("fn f() -> tensor[0] { [1.0] }");
        assert!(errors.render_all("", "t.fi").contains("E0202"));
    }

    #[test]
    fn parses_extern_c_block() {
        let (program, errors) = parse_source(
            "extern \"C\" from \"libm.so.6\" { fn sqrt(x: float) -> float; }\nfn main() -> float { sqrt(4.0) }",
        );
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        assert_eq!(program.externs.len(), 1);
        assert_eq!(program.externs[0].abi, "C");
        assert_eq!(program.externs[0].functions[0].name.name, "sqrt");
    }
}
