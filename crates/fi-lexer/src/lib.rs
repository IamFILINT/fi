use fi_diagnostics::{Diagnostic, DiagnosticBag, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Fn,
    Let,
    Test,
    Record,
    Prompt,
    Chain,
    Optimize,
    Tool,
    Extern,
    From,
    Ffi,
    Py,
    Candidates,
    Metrics,
    If,
    Else,
    While,
    Return,
    Assert,
    Check,
    Agent,
    Effects,
    True,
    False,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    DotDot,
    Comma,
    Colon,
    Dot,
    Semi,
    AtAt,
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Eq,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Eof,
}

impl TokenKind {
    pub fn display(&self) -> String {
        match self {
            Self::Ident(name) => format!("identifier `{}`", name),
            Self::Int(value) => format!("integer `{}`", value),
            Self::Float(value) => format!("float `{}`", value),
            Self::Str(value) => format!("string `{}`", value),
            Self::Bytes(value) => format!("bytes literal ({} byte(s))", value.len()),
            Self::Eof => "end of file".to_string(),
            other => format!("`{}`", other.symbol()),
        }
    }

    fn symbol(&self) -> &'static str {
        match self {
            Self::Fn => "fn",
            Self::Let => "let",
            Self::Test => "test",
            Self::Record => "record",
            Self::Prompt => "prompt",
            Self::Chain => "chain",
            Self::Optimize => "optimize",
            Self::Tool => "tool",
            Self::Extern => "extern",
            Self::From => "from",
            Self::Ffi => "ffi",
            Self::Py => "py",
            Self::Candidates => "candidates",
            Self::Metrics => "metrics",
            Self::If => "if",
            Self::Else => "else",
            Self::While => "while",
            Self::Return => "return",
            Self::Assert => "assert",
            Self::Check => "check",
            Self::Agent => "agent",
            Self::Effects => "effects",
            Self::True => "true",
            Self::False => "false",
            Self::LParen => "(",
            Self::RParen => ")",
            Self::LBrace => "{",
            Self::RBrace => "}",
            Self::LBracket => "[",
            Self::RBracket => "]",
            Self::DotDot => "..",
            Self::Comma => ",",
            Self::Colon => ":",
            Self::Dot => ".",
            Self::Semi => ";",
            Self::AtAt => "@@",
            Self::Arrow => "->",
            Self::Plus => "+",
            Self::Minus => "-",
            Self::Star => "*",
            Self::Slash => "/",
            Self::Percent => "%",
            Self::Bang => "!",
            Self::Eq => "=",
            Self::EqEq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::AndAnd => "&&",
            Self::OrOr => "||",
            _ => "?",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn tokenize(source: &str) -> (Vec<Token>, DiagnosticBag) {
    let mut lexer = Lexer {
        source,
        pos: 0,
        tokens: Vec::new(),
        diagnostics: DiagnosticBag::new(),
    };
    lexer.run();
    (lexer.tokens, lexer.diagnostics)
}

struct Lexer<'a> {
    source: &'a str,
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: DiagnosticBag,
}

impl<'a> Lexer<'a> {
    fn run(&mut self) {
        while self.pos < self.source.len() {
            let c = self.peek_byte();
            if c.is_ascii_whitespace() {
                self.pos += 1;
                continue;
            }
            if c == b'/' && self.peek_byte_at(1) == Some(b'/') {
                self.skip_line_comment();
                continue;
            }
            if c == b'/' && self.peek_byte_at(1) == Some(b'*') {
                self.skip_block_comment();
                continue;
            }
            let start = self.pos;
            if c == b'b' && self.peek_byte_at(1) == Some(b'"') {
                self.lex_bytes(start);
            } else if c.is_ascii_alphabetic() || c == b'_' {
                self.lex_ident(start);
            } else if c.is_ascii_digit() {
                self.lex_number(start);
            } else if c == b'"' {
                self.lex_string(start);
            } else {
                self.lex_operator(start);
            }
        }
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            span: Span::new(self.source.len(), self.source.len()),
        });
    }

    fn peek_byte(&self) -> u8 {
        self.source.as_bytes()[self.pos]
    }

    fn peek_byte_at(&self, offset: usize) -> Option<u8> {
        self.source.as_bytes().get(self.pos + offset).copied()
    }

    fn skip_line_comment(&mut self) {
        while self.pos < self.source.len() && self.peek_byte() != b'\n' {
            self.pos += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        self.pos += 2;
        loop {
            if self.pos >= self.source.len() {
                self.diagnostics.push(
                    Diagnostic::error("E0101", "unterminated block comment")
                        .label(Span::new(self.pos, self.pos), "comment never closes"),
                );
                return;
            }
            if self.peek_byte() == b'*' && self.peek_byte_at(1) == Some(b'/') {
                self.pos += 2;
                return;
            }
            self.pos += 1;
        }
    }

    fn lex_ident(&mut self, start: usize) {
        while self.pos < self.source.len()
            && (self.peek_byte().is_ascii_alphanumeric() || self.peek_byte() == b'_')
        {
            self.pos += 1;
        }
        let name = &self.source[start..self.pos];
        let kind = match name {
            "fn" => TokenKind::Fn,
            "let" => TokenKind::Let,
            "test" => TokenKind::Test,
            "record" => TokenKind::Record,
            "prompt" => TokenKind::Prompt,
            "chain" => TokenKind::Chain,
            "optimize" => TokenKind::Optimize,
            "tool" => TokenKind::Tool,
            "extern" => TokenKind::Extern,
            "from" => TokenKind::From,
            "ffi" => TokenKind::Ffi,
            "py" => TokenKind::Py,
            "candidates" => TokenKind::Candidates,
            "metrics" => TokenKind::Metrics,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "return" => TokenKind::Return,
            "assert" => TokenKind::Assert,
            "check" => TokenKind::Check,
            "agent" => TokenKind::Agent,
            "effects" => TokenKind::Effects,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            _ => TokenKind::Ident(name.to_string()),
        };
        self.push(kind, start);
    }

    fn lex_number(&mut self, start: usize) {
        while self.pos < self.source.len() && self.peek_byte().is_ascii_digit() {
            self.pos += 1;
        }
        let mut is_float = false;
        if self.peek_byte_at(0) == Some(b'.')
            && self.peek_byte_at(1).is_some_and(|b| b.is_ascii_digit())
        {
            is_float = true;
            self.pos += 1;
            while self.pos < self.source.len() && self.peek_byte().is_ascii_digit() {
                self.pos += 1;
            }
        }
        let text = &self.source[start..self.pos];
        let span = Span::new(start, self.pos);
        let kind = if is_float {
            match text.parse::<f64>() {
                Ok(value) => TokenKind::Float(value),
                Err(_) => {
                    self.diagnostics.push(
                        Diagnostic::error("E0101", "invalid float literal")
                            .label(span, "cannot parse this float"),
                    );
                    TokenKind::Float(0.0)
                }
            }
        } else {
            match text.parse::<i64>() {
                Ok(value) => TokenKind::Int(value),
                Err(_) => {
                    self.diagnostics.push(
                        Diagnostic::error("E0101", "integer literal is too large")
                            .label(span, "Fi integers are signed 64-bit")
                            .help("use a smaller integer literal"),
                    );
                    TokenKind::Int(0)
                }
            }
        };
        self.tokens.push(Token { kind, span });
    }

    fn lex_bytes(&mut self, start: usize) {
        self.pos += 2;
        let mut value = Vec::new();
        while self.pos < self.source.len() {
            let ch = self.source[self.pos..].chars().next().unwrap();
            self.pos += ch.len_utf8();
            match ch {
                '"' => {
                    self.push(TokenKind::Bytes(value), start);
                    return;
                }
                '\\' => {
                    if self.pos >= self.source.len() {
                        break;
                    }
                    let escaped = self.source[self.pos..].chars().next().unwrap();
                    self.pos += escaped.len_utf8();
                    match escaped {
                        '\\' => value.push(b'\\'),
                        '"' => value.push(b'"'),
                        'n' => value.push(b'\n'),
                        't' => value.push(b'\t'),
                        'r' => value.push(b'\r'),
                        'x' => {
                            let mut digits = String::new();
                            for _ in 0..2 {
                                if self.pos >= self.source.len() {
                                    break;
                                }
                                let digit = self.source[self.pos..].chars().next().unwrap();
                                if !digit.is_ascii_hexdigit() {
                                    break;
                                }
                                digits.push(digit);
                                self.pos += digit.len_utf8();
                            }
                            if digits.len() == 2 {
                                value.push(u8::from_str_radix(&digits, 16).unwrap());
                            } else {
                                self.diagnostics.push(
                                    Diagnostic::error("E0103", "invalid bytes escape")
                                        .label(
                                            Span::new(start, self.pos),
                                            "expected two hex digits after `\\x`",
                                        )
                                        .help("write byte escapes as `\\xNN`"),
                                );
                            }
                        }
                        _ => {
                            self.diagnostics.push(
                                Diagnostic::error("E0103", "invalid bytes escape")
                                    .label(
                                        Span::new(start, self.pos),
                                        "unsupported escape sequence",
                                    )
                                    .help(
                                        "supported escapes are \\\\, \\\", \\n, \\t, \\r, and \\xNN",
                                    ),
                            );
                        }
                    }
                }
                '\n' => {
                    self.diagnostics.push(
                        Diagnostic::error("E0102", "unterminated bytes literal").label(
                            Span::new(start, self.pos),
                            "bytes literal ends at the newline",
                        ),
                    );
                    self.push(TokenKind::Bytes(value), start);
                    return;
                }
                _ => {
                    let mut buffer = [0u8; 4];
                    value.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
                }
            }
        }
        self.diagnostics.push(
            Diagnostic::error("E0102", "unterminated bytes literal")
                .label(Span::new(start, self.source.len()), "missing closing quote"),
        );
        self.push(TokenKind::Bytes(value), start);
    }

    fn lex_string(&mut self, start: usize) {
        self.pos += 1;
        let mut value = String::new();
        while self.pos < self.source.len() {
            let ch = self.source[self.pos..].chars().next().unwrap();
            self.pos += ch.len_utf8();
            match ch {
                '"' => {
                    self.push(TokenKind::Str(value), start);
                    return;
                }
                '\\' => {
                    if self.pos >= self.source.len() {
                        break;
                    }
                    let escaped = self.source[self.pos..].chars().next().unwrap();
                    self.pos += escaped.len_utf8();
                    match escaped {
                        '\\' => value.push('\\'),
                        '"' => value.push('"'),
                        'n' => value.push('\n'),
                        't' => value.push('\t'),
                        'r' => value.push('\r'),
                        _ => {
                            self.diagnostics.push(
                                Diagnostic::error("E0103", "invalid string escape")
                                    .label(
                                        Span::new(start, self.pos),
                                        "unsupported escape sequence",
                                    )
                                    .help("supported escapes are \\\\, \\\", \\n, \\t, and \\r"),
                            );
                        }
                    }
                }
                '\n' => {
                    self.diagnostics.push(
                        Diagnostic::error("E0102", "unterminated string literal")
                            .label(Span::new(start, self.pos), "string ends at the newline"),
                    );
                    self.push(TokenKind::Str(value), start);
                    return;
                }
                _ => value.push(ch),
            }
        }
        self.diagnostics.push(
            Diagnostic::error("E0102", "unterminated string literal")
                .label(Span::new(start, self.source.len()), "missing closing quote"),
        );
        self.push(TokenKind::Str(value), start);
    }

    fn lex_operator(&mut self, start: usize) {
        let c = self.peek_byte();
        let next = self.peek_byte_at(1);
        let (kind, len) = match (c, next) {
            (b'-', Some(b'>')) => (TokenKind::Arrow, 2),
            (b'=', Some(b'=')) => (TokenKind::EqEq, 2),
            (b'!', Some(b'=')) => (TokenKind::Ne, 2),
            (b'<', Some(b'=')) => (TokenKind::Le, 2),
            (b'>', Some(b'=')) => (TokenKind::Ge, 2),
            (b'&', Some(b'&')) => (TokenKind::AndAnd, 2),
            (b'|', Some(b'|')) => (TokenKind::OrOr, 2),
            (b'@', Some(b'@')) => (TokenKind::AtAt, 2),
            (b'(', _) => (TokenKind::LParen, 1),
            (b')', _) => (TokenKind::RParen, 1),
            (b'{', _) => (TokenKind::LBrace, 1),
            (b'}', _) => (TokenKind::RBrace, 1),
            (b'[', _) => (TokenKind::LBracket, 1),
            (b']', _) => (TokenKind::RBracket, 1),
            (b',', _) => (TokenKind::Comma, 1),
            (b':', _) => (TokenKind::Colon, 1),
            (b'.', Some(b'.')) => (TokenKind::DotDot, 2),
            (b'.', _) => (TokenKind::Dot, 1),
            (b';', _) => (TokenKind::Semi, 1),
            (b'+', _) => (TokenKind::Plus, 1),
            (b'-', _) => (TokenKind::Minus, 1),
            (b'*', _) => (TokenKind::Star, 1),
            (b'/', _) => (TokenKind::Slash, 1),
            (b'%', _) => (TokenKind::Percent, 1),
            (b'!', _) => (TokenKind::Bang, 1),
            (b'=', _) => (TokenKind::Eq, 1),
            (b'<', _) => (TokenKind::Lt, 1),
            (b'>', _) => (TokenKind::Gt, 1),
            _ => {
                self.pos += ch_len(self.source, self.pos);
                self.diagnostics
                    .push(Diagnostic::error("E0101", "unexpected character").label(
                        Span::new(start, self.pos),
                        "this character is not valid in Fi",
                    ));
                return;
            }
        };
        self.pos += len;
        self.push(kind, start);
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.tokens.push(Token {
            kind,
            span: Span::new(start, self.pos),
        });
    }
}

fn ch_len(source: &str, pos: usize) -> usize {
    source[pos..].chars().next().map_or(1, char::len_utf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_program() {
        let (tokens, errors) = tokenize("fn main() -> int { let x: int = 42; x }");
        assert!(!errors.has_errors());
        assert_eq!(tokens[0].kind, TokenKind::Fn);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Int(42)));
        assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
    }

    #[test]
    fn lexes_test_assertion() {
        let (tokens, errors) = tokenize("test \"t\" { @@assert true; }");
        assert!(!errors.has_errors());
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Test));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::AtAt));
    }

    #[test]
    fn lexes_record_and_field_access() {
        let (tokens, errors) = tokenize("record Person { name: str, } p.name");
        assert!(!errors.has_errors());
        assert_eq!(tokens[0].kind, TokenKind::Record);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Dot));
    }

    #[test]
    fn lexes_prompt_and_chain() {
        let (tokens, errors) =
            tokenize("prompt Greet(name: str) -> str { name } chain \"flow\" { }");
        assert!(!errors.has_errors());
        assert_eq!(tokens[0].kind, TokenKind::Prompt);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Chain));
    }

    #[test]
    fn lexes_optimize_keywords() {
        let (tokens, errors) = tokenize("optimize \"best\" { candidates \"a\"; metrics \"m\"; }");
        assert!(!errors.has_errors());
        assert_eq!(tokens[0].kind, TokenKind::Optimize);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Candidates));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Metrics));
    }

    #[test]
    fn lexes_tool_keyword() {
        let (tokens, errors) = tokenize("tool Search(query: str) -> str { query }");
        assert!(!errors.has_errors());
        assert_eq!(tokens[0].kind, TokenKind::Tool);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Arrow));
    }

    #[test]
    fn lexes_bytes_literal() {
        let (tokens, errors) = tokenize("b\"fi\\x00\\n\"");
        assert!(!errors.has_errors());
        assert_eq!(tokens[0].kind, TokenKind::Bytes(b"fi\x00\n".to_vec()));
    }

    #[test]
    fn reports_bad_escape() {
        let (_, errors) = tokenize("\"\\q\"");
        assert!(errors.has_errors());
    }

    #[test]
    fn reports_unexpected_character() {
        let (_, errors) = tokenize("@");
        assert!(errors.has_errors());
    }
}
