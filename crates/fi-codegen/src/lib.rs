use std::collections::HashMap;

use fi_ir::{
    test_function_name, tool_function_name, Function as IrFunction, Op, Program as IrProgram, Value,
};
use fi_syntax::{
    BinOp, Block, Expr, ExternBlock, Function, Ident, Program, RecordDecl, Stmt, TestDecl,
    ToolDecl, TypeKind, TypeRef, UnOp,
};

pub fn compile(program: &Program) -> IrProgram {
    let mut schemas = HashMap::new();
    for record in &program.records {
        schemas.insert(record.name.name.clone(), encode_schema(record));
    }
    let mut prompts = HashMap::new();
    for prompt in &program.prompts {
        let params = prompt
            .params
            .iter()
            .map(|param| param.name.name.clone())
            .collect();
        prompts.insert(prompt.name.name.clone(), (params, (*prompt.body).clone()));
    }
    let mut tools = HashMap::new();
    for tool in &program.tools {
        let params = tool
            .params
            .iter()
            .map(|param| format!("{}:{}", param.name.name, encode_type(&param.ty)))
            .collect::<Vec<_>>()
            .join(",");
        tools.insert(
            tool.name.name.clone(),
            format!(
                "{}\u{1f}{}\u{1f}{}",
                tool.name.name,
                encode_type(&tool.ret),
                params
            ),
        );
    }
    let mut result = IrProgram::default();
    for function in &program.functions {
        let compiled = Compiler::new(&schemas, &prompts, &tools).function(function);
        result.functions.insert(compiled.name.clone(), compiled);
    }
    for test in &program.tests {
        let compiled = Compiler::new(&schemas, &prompts, &tools).test(test);
        result.functions.insert(compiled.name.clone(), compiled);
    }
    for tool in &program.tools {
        let compiled = Compiler::new(&schemas, &prompts, &tools).tool(tool);
        result.functions.insert(compiled.name.clone(), compiled);
    }
    for ext in &program.externs {
        for func in &ext.functions {
            let compiled = compile_extern(ext, func);
            result.functions.insert(compiled.name.clone(), compiled);
        }
    }
    result
}

fn encode_schema(record: &RecordDecl) -> String {
    let fields = record
        .fields
        .iter()
        .map(|field| format!("{}={}", field.name.name, encode_type(&field.ty)))
        .collect::<Vec<_>>()
        .join("\u{1e}");
    format!("{}\u{1f}{}", record.name.name, fields)
}

fn encode_type(ty: &TypeRef) -> &'static str {
    match &ty.kind {
        TypeKind::Int => "int",
        TypeKind::Float => "float",
        TypeKind::Bool => "bool",
        TypeKind::Str => "str",
        TypeKind::Bytes => "bytes",
        TypeKind::Unit => "unit",
        TypeKind::Tensor(_) => "tensor",
        TypeKind::Named(name) if name == "?" => "?",
        TypeKind::Named(_) => "record",
    }
}

struct Compiler<'a> {
    code: Vec<Op>,
    schemas: &'a HashMap<String, String>,
    prompts: &'a HashMap<String, (Vec<String>, Expr)>,
    tools: &'a HashMap<String, String>,
    scopes: Vec<(HashMap<String, u16>, u16)>,
    next_slot: u16,
    max_slots: u16,
}

impl<'a> Compiler<'a> {
    fn new(
        schemas: &'a HashMap<String, String>,
        prompts: &'a HashMap<String, (Vec<String>, Expr)>,
        tools: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            code: Vec::new(),
            schemas,
            prompts,
            tools,
            scopes: Vec::new(),
            next_slot: 0,
            max_slots: 0,
        }
    }

    fn function(mut self, function: &Function) -> IrFunction {
        self.scopes.push((HashMap::new(), 0));
        for param in &function.params {
            let slot = self.allocate();
            self.declare(&param.name, slot);
        }
        self.finish(function.name.name.clone(), &function.body)
    }

    fn test(mut self, test: &TestDecl) -> IrFunction {
        self.scopes.push((HashMap::new(), 0));
        self.finish(test_function_name(&test.name), &test.body)
    }

    fn tool(mut self, tool: &ToolDecl) -> IrFunction {
        self.scopes.push((HashMap::new(), 0));
        for param in &tool.params {
            let slot = self.allocate();
            self.declare(&param.name, slot);
        }
        self.finish(tool_function_name(&tool.name.name), &tool.body)
    }

    fn finish(mut self, name: String, body: &Block) -> IrFunction {
        self.block(body);
        self.emit(Op::Ret);
        IrFunction {
            name,
            slots: self.max_slots,
            code: self.code,
        }
    }

    fn allocate(&mut self) -> u16 {
        let slot = self.next_slot;
        self.next_slot = self.next_slot.saturating_add(1);
        self.max_slots = self.max_slots.max(self.next_slot);
        slot
    }

    fn declare(&mut self, name: &Ident, slot: u16) {
        if let Some((scope, _)) = self.scopes.last_mut() {
            scope.insert(name.name.clone(), slot);
        }
    }

    fn lookup(&self, name: &str) -> Option<u16> {
        self.scopes
            .iter()
            .rev()
            .find_map(|(scope, _)| scope.get(name).copied())
    }

    fn prompt_call(&mut self, params: &[String], args: &[Expr], body: &Expr) {
        let mut substitutions = Vec::with_capacity(args.len());
        for arg in args {
            self.expr(arg);
            let slot = self.allocate();
            let name = format!("$prompt_arg_{}", slot);
            self.emit(Op::Store(slot));
            self.declare(&Ident::new(name.clone(), arg.span()), slot);
            substitutions.push(Expr::Var(Ident::new(name, arg.span())));
        }
        let substituted = substitute_expr(body, params, &substitutions);
        self.expr(&substituted);
    }

    fn emit(&mut self, op: Op) {
        self.emit_at(op);
    }

    fn emit_at(&mut self, op: Op) -> usize {
        let index = self.code.len();
        self.code.push(op);
        index
    }

    fn patch(&mut self, index: usize, new_target: usize) {
        match &mut self.code[index] {
            Op::Jump(target) => *target = new_target,
            Op::JumpIfFalse(target) => *target = new_target,
            _ => unreachable!("jump patch target is not a jump"),
        }
    }

    fn block(&mut self, block: &Block) {
        let base = self.next_slot;
        self.scopes.push((HashMap::new(), base));
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let { name, value, .. } => {
                    self.expr(value);
                    let slot = self.allocate();
                    self.emit(Op::Store(slot));
                    self.declare(name, slot);
                }
                Stmt::Assign { name, value, .. } => {
                    self.expr(value);
                    if let Some(slot) = self.lookup(&name.name) {
                        self.emit(Op::Store(slot));
                    } else {
                        self.emit(Op::Pop);
                    }
                }
                Stmt::Expr { value, .. } => {
                    self.expr(value);
                    self.emit(Op::Pop);
                }
                Stmt::Return { value, .. } => {
                    self.expr(value);
                    self.emit(Op::Ret);
                }
                Stmt::While { cond, body, .. } => {
                    let start = self.code.len();
                    self.expr(cond);
                    let exit = self.emit_at(Op::JumpIfFalse(usize::MAX));
                    self.block(body);
                    self.emit(Op::Pop);
                    self.emit(Op::Jump(start));
                    self.patch(exit, self.code.len());
                }
                Stmt::Assert { cond, message, .. } => {
                    self.expr(cond);
                    self.emit(Op::Assert {
                        message: message
                            .clone()
                            .unwrap_or_else(|| "assertion failed".to_string()),
                    });
                }
                Stmt::Check { cond, message, .. } => {
                    self.expr(cond);
                    self.emit(Op::Check {
                        message: message
                            .clone()
                            .unwrap_or_else(|| "check failed".to_string()),
                    });
                }
            }
        }
        match &block.tail {
            Some(expr) => self.expr(expr),
            None => self.emit(Op::Push(Value::Unit)),
        }
        if let Some((_, base)) = self.scopes.pop() {
            self.next_slot = base;
        }
    }

    fn expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Int(value, _) => self.emit(Op::Push(Value::Int(*value))),
            Expr::Float(value, _) => self.emit(Op::Push(Value::Float(*value))),
            Expr::Bool(value, _) => self.emit(Op::Push(Value::Bool(*value))),
            Expr::Str(value, _) => self.emit(Op::Push(Value::Str(value.clone()))),
            Expr::Bytes(value, _) => self.emit(Op::Push(Value::Bytes(value.clone()))),
            Expr::Unit(_) => self.emit(Op::Push(Value::Unit)),
            Expr::Var(id) => {
                if let Some(slot) = self.lookup(&id.name) {
                    self.emit(Op::Load(slot));
                } else {
                    self.emit(Op::Push(Value::Unit));
                }
            }
            Expr::Unary { op, expr, .. } => {
                self.expr(expr);
                self.emit(match op {
                    UnOp::Neg => Op::Neg,
                    UnOp::Not => Op::Not,
                });
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
                self.emit(match op {
                    BinOp::Add => Op::Add,
                    BinOp::Sub => Op::Sub,
                    BinOp::Mul => Op::Mul,
                    BinOp::Div => Op::Div,
                    BinOp::Mod => Op::Mod,
                    BinOp::Eq => Op::Eq,
                    BinOp::Ne => Op::Ne,
                    BinOp::Lt => Op::Lt,
                    BinOp::Le => Op::Le,
                    BinOp::Gt => Op::Gt,
                    BinOp::Ge => Op::Ge,
                    BinOp::And => Op::And,
                    BinOp::Or => Op::Or,
                });
            }
            Expr::Call { callee, args, .. } => {
                if let Expr::Var(id) = &**callee {
                    let prompt = self.prompts.get(&id.name).cloned();
                    if let Some((params, body)) = prompt {
                        if params.len() == args.len() {
                            self.prompt_call(&params, args, &body);
                            return;
                        }
                    }
                }
                if let Expr::Var(id) = &**callee {
                    if id.name == "tools" {
                        let entries = args
                            .iter()
                            .map(|arg| match arg {
                                Expr::Var(name) => self
                                    .tools
                                    .get(&name.name)
                                    .cloned()
                                    .unwrap_or_else(|| format!("{}\u{1f}?\u{1f}", name.name)),
                                _ => String::from("?\u{1f}?\u{1f}"),
                            })
                            .collect::<Vec<_>>()
                            .join("\u{1e}");
                        self.emit(Op::Push(Value::Str(format!("tools\u{1f}{}", entries))));
                        return;
                    }
                }
                if let Expr::Var(id) = &**callee {
                    if id.name == "tensor_fill" && args.len() >= 2 {
                        let dims: Vec<usize> = args[..args.len() - 1]
                            .iter()
                            .map(|arg| match arg {
                                Expr::Int(value, _) => (*value).max(0) as usize,
                                _ => 1,
                            })
                            .collect();
                        self.expr(args.last().unwrap());
                        self.emit(Op::TensorFill { dims });
                        return;
                    }
                }
                if let Expr::Var(id) = &**callee {
                    if id.name == "schema" {
                        if let Some(Expr::Str(name, _)) = args.first() {
                            let encoded = self
                                .schemas
                                .get(name)
                                .cloned()
                                .unwrap_or_else(|| format!("{}\u{1f}", name));
                            self.emit(Op::Push(Value::Str(encoded)));
                            return;
                        }
                    }
                }
                for arg in args {
                    self.expr(arg);
                }
                if let Expr::Var(id) = &**callee {
                    self.emit(Op::Call {
                        name: id.name.clone(),
                        argc: args.len() as u16,
                    });
                } else {
                    self.expr(callee);
                    self.emit(Op::Pop);
                    self.emit(Op::Push(Value::Unit));
                }
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                let else_jump = self.emit_at(Op::JumpIfFalse(usize::MAX));
                self.block(then_branch);
                let end_jump = self.emit_at(Op::Jump(usize::MAX));
                self.patch(else_jump, self.code.len());
                match else_branch {
                    Some(block) => self.block(block),
                    None => {
                        self.emit(Op::Push(Value::Unit));
                    }
                }
                self.patch(end_jump, self.code.len());
            }
            Expr::Block(block) => self.block(block),
            Expr::Tensor(items, _) => {
                for item in items {
                    self.expr(item);
                }
                self.emit(Op::TensorNew {
                    dims: vec![items.len()],
                });
            }
            Expr::FieldAccess { value, name, .. } => {
                self.expr(value);
                self.emit(Op::GetField(name.name.clone()));
            }
            Expr::Index { value, index, .. } => {
                self.expr(value);
                self.expr(index);
                self.emit(Op::Index);
            }
            Expr::RecordLiteral { name, fields, .. } => {
                for (_, value) in fields {
                    self.expr(value);
                }
                self.emit(Op::MakeRecord {
                    name: name.name.clone(),
                    fields: fields.iter().map(|(field, _)| field.name.clone()).collect(),
                });
            }
            Expr::Slice {
                value, start, end, ..
            } => {
                self.expr(value);
                self.expr(start);
                self.expr(end);
                self.emit(Op::Slice);
            }
            Expr::Agent { name, body, .. } => {
                self.emit(Op::Trace(format!("agent:start:{}", name)));
                self.block(body);
                self.emit(Op::Pop);
                self.emit(Op::Trace(format!("agent:end:{}", name)));
                self.emit(Op::Push(Value::Unit));
            }
            Expr::Chain { name, body, .. } => {
                self.emit(Op::Trace(format!("chain:start:{}", name)));
                self.block(body);
                self.emit(Op::Trace(format!("chain:end:{}", name)));
            }
        }
    }
}

fn substitute_expr(expr: &Expr, params: &[String], args: &[Expr]) -> Expr {
    match expr {
        Expr::Var(id) => match params.iter().position(|param| param == &id.name) {
            Some(index) => args[index].clone(),
            None => expr.clone(),
        },
        Expr::Unary { op, expr, span } => Expr::Unary {
            op: *op,
            expr: Box::new(substitute_expr(expr, params, args)),
            span: *span,
        },
        Expr::Binary { op, lhs, rhs, span } => Expr::Binary {
            op: *op,
            lhs: Box::new(substitute_expr(lhs, params, args)),
            rhs: Box::new(substitute_expr(rhs, params, args)),
            span: *span,
        },
        Expr::Call {
            callee,
            args: call_args,
            span,
        } => Expr::Call {
            callee: Box::new(match &**callee {
                Expr::Var(id) if params.iter().any(|param| param == &id.name) => (**callee).clone(),
                _ => substitute_expr(callee, params, args),
            }),
            args: call_args
                .iter()
                .map(|arg| substitute_expr(arg, params, args))
                .collect(),
            span: *span,
        },
        Expr::If {
            cond,
            then_branch,
            else_branch,
            span,
        } => Expr::If {
            cond: Box::new(substitute_expr(cond, params, args)),
            then_branch: substitute_block(then_branch, params, args),
            else_branch: else_branch
                .as_ref()
                .map(|block| substitute_block(block, params, args)),
            span: *span,
        },
        Expr::Block(block) => Expr::Block(substitute_block(block, params, args)),
        Expr::Tensor(items, span) => Expr::Tensor(
            items
                .iter()
                .map(|item| substitute_expr(item, params, args))
                .collect(),
            *span,
        ),
        Expr::Agent { name, body, span } => Expr::Agent {
            name: name.clone(),
            body: substitute_block(body, params, args),
            span: *span,
        },
        Expr::Chain { name, body, span } => Expr::Chain {
            name: name.clone(),
            body: substitute_block(body, params, args),
            span: *span,
        },
        Expr::FieldAccess { value, name, span } => Expr::FieldAccess {
            value: Box::new(substitute_expr(value, params, args)),
            name: name.clone(),
            span: *span,
        },
        Expr::Index { value, index, span } => Expr::Index {
            value: Box::new(substitute_expr(value, params, args)),
            index: Box::new(substitute_expr(index, params, args)),
            span: *span,
        },
        Expr::Slice {
            value,
            start,
            end,
            span,
        } => Expr::Slice {
            value: Box::new(substitute_expr(value, params, args)),
            start: Box::new(substitute_expr(start, params, args)),
            end: Box::new(substitute_expr(end, params, args)),
            span: *span,
        },
        Expr::RecordLiteral { name, fields, span } => Expr::RecordLiteral {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(field, value)| (field.clone(), substitute_expr(value, params, args)))
                .collect(),
            span: *span,
        },
        Expr::Int(_, _)
        | Expr::Float(_, _)
        | Expr::Bool(_, _)
        | Expr::Str(_, _)
        | Expr::Bytes(_, _)
        | Expr::Unit(_) => expr.clone(),
    }
}

fn substitute_block(block: &Block, params: &[String], args: &[Expr]) -> Block {
    let stmts = block
        .stmts
        .iter()
        .map(|stmt| match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => Stmt::Let {
                name: name.clone(),
                mutable: *mutable,
                ty: ty.clone(),
                value: substitute_expr(value, params, args),
                span: *span,
            },
            Stmt::Assign { name, value, span } => Stmt::Assign {
                name: name.clone(),
                value: substitute_expr(value, params, args),
                span: *span,
            },
            Stmt::Expr { value, span } => Stmt::Expr {
                value: substitute_expr(value, params, args),
                span: *span,
            },
            Stmt::Return { value, span } => Stmt::Return {
                value: substitute_expr(value, params, args),
                span: *span,
            },
            Stmt::While { cond, body, span } => Stmt::While {
                cond: substitute_expr(cond, params, args),
                body: substitute_block(body, params, args),
                span: *span,
            },
            Stmt::Assert {
                cond,
                message,
                span,
            } => Stmt::Assert {
                cond: substitute_expr(cond, params, args),
                message: message.clone(),
                span: *span,
            },
            Stmt::Check {
                cond,
                message,
                span,
            } => Stmt::Check {
                cond: substitute_expr(cond, params, args),
                message: message.clone(),
                span: *span,
            },
        })
        .collect();
    Block {
        stmts,
        tail: block
            .tail
            .as_ref()
            .map(|expr| Box::new(substitute_expr(expr, params, args))),
        span: block.span,
    }
}

fn compile_extern(ext: &ExternBlock, func: &fi_syntax::ExternFunction) -> IrFunction {
    let mut code = Vec::new();
    for i in 0..func.params.len() {
        code.push(Op::Load(i as u16));
    }
    if is_py_abi(&ext.abi) {
        code.push(Op::CallPy {
            module: ext.library.clone(),
            symbol: func.name.name.clone(),
            args: func.params.iter().map(|p| py_type(&p.ty)).collect(),
            ret: py_type(&func.ret),
        });
    } else {
        code.push(Op::CallExtern {
            lib: ext.library.clone(),
            symbol: func.name.name.clone(),
            args: func.params.iter().map(|p| extern_type(&p.ty)).collect(),
            ret: extern_type(&func.ret),
        });
    }
    code.push(Op::Ret);
    IrFunction {
        name: func.name.name.clone(),
        slots: func.params.len() as u16,
        code,
    }
}

fn is_py_abi(abi: &str) -> bool {
    abi.eq_ignore_ascii_case("python") || abi.eq_ignore_ascii_case("py")
}

fn extern_type(ty: &TypeRef) -> fi_ir::ExternType {
    match &ty.kind {
        TypeKind::Int => fi_ir::ExternType::Int,
        TypeKind::Float => fi_ir::ExternType::Float,
        TypeKind::Bool => fi_ir::ExternType::Bool,
        TypeKind::Unit => fi_ir::ExternType::Unit,
        _ => fi_ir::ExternType::Int,
    }
}

fn py_type(ty: &TypeRef) -> fi_ir::PyType {
    match &ty.kind {
        TypeKind::Int => fi_ir::PyType::Int,
        TypeKind::Float => fi_ir::PyType::Float,
        TypeKind::Bool => fi_ir::PyType::Bool,
        TypeKind::Str => fi_ir::PyType::Str,
        TypeKind::Bytes => fi_ir::PyType::Bytes,
        TypeKind::Unit => fi_ir::PyType::Unit,
        _ => fi_ir::PyType::Int,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fi_syntax::Span;

    #[test]
    fn compiles_arithmetic() {
        let (tokens, errors) = fi_lexer::tokenize("fn main() -> int { 1 + 2 }");
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let ir = compile(&program);
        let function = &ir.functions["main"];
        assert!(function.code.contains(&Op::Add));
        assert_eq!(function.code.last(), Some(&Op::Ret));
    }

    #[test]
    fn compiles_tensor_fill_without_argument_leaks() {
        let (tokens, errors) = fi_lexer::tokenize("fn main() -> tensor[2] { tensor_fill(2, 1.0) }");
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let ir = compile(&program);
        let ops = &ir.functions["main"].code;
        assert!(ops.iter().any(|op| matches!(op, Op::TensorFill { .. })));
        assert!(!ops.contains(&Op::Push(Value::Int(2))));
    }

    #[test]
    fn compiles_prompt_calls_and_chain() {
        let source = "prompt Greet(name: str) -> str { \"Hello, \" + name } fn main() -> unit effects agent { agent \"a\" { let message: str = Greet(\"Fi\"); let answer: str = chain \"flow\" { ask(\"q\", choices(\"yes\")) }; emit(message); emit(answer); } }";
        let (tokens, errors) = fi_lexer::tokenize(source);
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let ir = compile(&program);
        let ops = &ir.functions["main"].code;
        assert!(ops
            .iter()
            .any(|op| matches!(op, Op::Trace(value) if value == "chain:start:flow")));
        assert!(ops
            .iter()
            .any(|op| matches!(op, Op::Push(Value::Str(value)) if value == "Hello, ")));
        assert!(!ops.iter().any(|op| matches!(
            op,
            Op::Call { name, .. } if name == "Greet"
        )));
    }

    #[test]
    fn compiles_structured_outputs() {
        let source = "record Person { name: str, age: int, } fn run() -> str effects agent { agent \"a\" { let p: Person = ask_as(\"q\", schema(\"Person\")); p.name } }";
        let (tokens, errors) = fi_lexer::tokenize(source);
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let ir = compile(&program);
        let ops = &ir.functions["run"].code;
        assert!(ops.contains(&Op::GetField("name".to_string())));
        assert!(ops.iter().any(|op| matches!(
            op,
            Op::Push(Value::Str(value)) if value == "Person\u{1f}name=str\u{1e}age=int"
        )));
    }

    #[test]
    fn compiles_tool_declarations_and_toolsets() {
        let source = "tool Search(query: str) -> str { \"result \" + query } fn main() -> unit effects agent { agent \"a\" { let answer: str = ask_tool(\"q\", tools(Search)); } }";
        let (tokens, errors) = fi_lexer::tokenize(source);
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let ir = compile(&program);
        assert!(ir.functions.contains_key("$tool$Search"));
        let ops = &ir.functions["main"].code;
        assert!(ops.iter().any(|op| matches!(
            op,
            Op::Push(Value::Str(value)) if value == "tools\u{1f}Search\u{1f}str\u{1f}query:str"
        )));
    }

    #[test]
    fn compiles_if_without_else_without_balancing_pop() {
        let source = "fn main() -> int { if false { 1 }; 42 }";
        let (tokens, errors) = fi_lexer::tokenize(source);
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        let ir = compile(&program);
        let ops = &ir.functions["main"].code;
        let jump = ops
            .iter()
            .position(|op| matches!(op, Op::JumpIfFalse(_)))
            .unwrap();
        assert!(!matches!(ops.get(jump + 1), Some(Op::Pop)));
    }

    #[test]
    fn prompt_substitution_preserves_call_callee_names() {
        let span = Span::new(0, 1);
        let expr = Expr::Call {
            callee: Box::new(Expr::Var(Ident::new("helper".to_string(), span))),
            args: vec![Expr::Var(Ident::new("name".to_string(), span))],
            span,
        };
        let substitutions = vec![
            Expr::Str("argument".to_string(), span),
            Expr::Str("shadow".to_string(), span),
        ];
        let substituted = substitute_expr(
            &expr,
            &["name".to_string(), "helper".to_string()],
            &substitutions,
        );
        let Expr::Call { callee, args, .. } = substituted else {
            panic!("expected a call");
        };
        assert!(matches!(&*callee, Expr::Var(id) if id.name == "helper"));
        assert!(matches!(&args[0], Expr::Str(value, _) if value == "argument"));
    }

    #[test]
    fn compiles_record_literals() {
        let source = "record Point { x: int, y: int, } fn main() -> Point { Point { x: 1, y: 2 } }";
        let (tokens, errors) = fi_lexer::tokenize(source);
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let ir = compile(&program);
        let ops = &ir.functions["main"].code;
        assert!(ops
            .iter()
            .any(|op| matches!(op, Op::MakeRecord { name, .. } if name == "Point")));
    }

    #[test]
    fn record_substitution_recurses_into_fields() {
        let span = Span::new(0, 1);
        let expr = Expr::RecordLiteral {
            name: Ident::new("Point".to_string(), span),
            fields: vec![
                (
                    Ident::new("x".to_string(), span),
                    Expr::Var(Ident::new("a".to_string(), span)),
                ),
                (
                    Ident::new("y".to_string(), span),
                    Expr::Var(Ident::new("b".to_string(), span)),
                ),
            ],
            span,
        };
        let substituted = substitute_expr(&expr, &["a".to_string()], &[Expr::Int(42, span)]);
        let Expr::RecordLiteral { fields, .. } = substituted else {
            panic!("expected record literal");
        };
        assert!(matches!(&fields[0].1, Expr::Int(42, _)));
        assert!(matches!(&fields[1].1, Expr::Var(id) if id.name == "b"));
    }
}
