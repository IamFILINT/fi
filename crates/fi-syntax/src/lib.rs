pub use fi_diagnostics::Span;

#[derive(Clone, Debug)]
pub struct Program {
    pub functions: Vec<Function>,
    pub tests: Vec<TestDecl>,
    pub records: Vec<RecordDecl>,
    pub prompts: Vec<PromptDecl>,
    pub optimizes: Vec<OptimizeDecl>,
    pub tools: Vec<ToolDecl>,
    pub externs: Vec<ExternBlock>,
}

#[derive(Clone, Debug)]
pub struct RecordField {
    pub name: Ident,
    pub ty: TypeRef,
}

#[derive(Clone, Debug)]
pub struct RecordDecl {
    pub name: Ident,
    pub fields: Vec<RecordField>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct PromptDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: TypeRef,
    pub body: Box<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ToolDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: TypeRef,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ExternBlock {
    pub abi: String,
    pub library: String,
    pub functions: Vec<ExternFunction>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ExternFunction {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: TypeRef,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct OptimizeDecl {
    pub name: String,
    pub prompt: Ident,
    pub candidates: Vec<String>,
    pub metrics: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct TestDecl {
    pub name: String,
    pub name_span: Span,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    Io,
    Agent,
    Ffi,
    Py,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::Agent => "agent",
            Self::Ffi => "ffi",
            Self::Py => "py",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "io" => Some(Self::Io),
            "agent" => Some(Self::Agent),
            "ffi" => Some(Self::Ffi),
            "py" => Some(Self::Py),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

impl Ident {
    pub fn new(name: String, span: Span) -> Self {
        Self { name, span }
    }
}

#[derive(Clone, Debug)]
pub struct TypeRef {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeKind {
    Int,
    Float,
    Bool,
    Str,
    Bytes,
    Unit,
    Tensor(Vec<usize>),
    Named(String),
}

impl TypeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Float => "float",
            Self::Bool => "bool",
            Self::Str => "str",
            Self::Bytes => "bytes",
            Self::Unit => "unit",
            Self::Tensor(_) => "tensor",
            Self::Named(_) => "named type",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeRef,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: TypeRef,
    pub effects: Vec<Effect>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let {
        name: Ident,
        mutable: bool,
        ty: Option<TypeRef>,
        value: Expr,
        span: Span,
    },
    Assign {
        name: Ident,
        value: Expr,
        span: Span,
    },
    Expr {
        value: Expr,
        span: Span,
    },
    Return {
        value: Expr,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    Assert {
        cond: Expr,
        message: Option<String>,
        span: Span,
    },
    Check {
        cond: Expr,
        message: Option<String>,
        span: Span,
    },
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Self::Let { span, .. }
            | Self::Assign { span, .. }
            | Self::Expr { span, .. }
            | Self::Return { span, .. }
            | Self::While { span, .. }
            | Self::Assert { span, .. }
            | Self::Check { span, .. } => *span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::And => "&&",
            Self::Or => "||",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Expr {
    Int(i64, Span),
    Float(f64, Span),
    Bool(bool, Span),
    Str(String, Span),
    Bytes(Vec<u8>, Span),
    Unit(Span),
    Var(Ident),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        span: Span,
    },
    If {
        cond: Box<Expr>,
        then_branch: Block,
        else_branch: Option<Block>,
        span: Span,
    },
    Block(Block),
    Tensor(Vec<Expr>, Span),
    Agent {
        name: String,
        body: Block,
        span: Span,
    },
    Chain {
        name: String,
        body: Block,
        span: Span,
    },
    FieldAccess {
        value: Box<Expr>,
        name: Ident,
        span: Span,
    },
    Index {
        value: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Slice {
        value: Box<Expr>,
        start: Box<Expr>,
        end: Box<Expr>,
        span: Span,
    },
    RecordLiteral {
        name: Ident,
        fields: Vec<(Ident, Expr)>,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Self::Int(_, s)
            | Self::Float(_, s)
            | Self::Bool(_, s)
            | Self::Str(_, s)
            | Self::Bytes(_, s)
            | Self::Unit(s)
            | Self::Unary { span: s, .. }
            | Self::Binary { span: s, .. }
            | Self::Call { span: s, .. }
            | Self::If { span: s, .. }
            | Self::Tensor(_, s)
            | Self::Agent { span: s, .. }
            | Self::Chain { span: s, .. }
            | Self::FieldAccess { span: s, .. }
            | Self::Index { span: s, .. }
            | Self::Slice { span: s, .. }
            | Self::RecordLiteral { span: s, .. } => *s,
            Self::Var(id) => id.span,
            Self::Block(block) => block.span,
        }
    }
}
