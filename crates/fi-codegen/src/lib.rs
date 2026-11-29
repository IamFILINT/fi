use std::collections::HashMap;

use fi_ir::{test_function_name, Function as IrFunction, Op, Program as IrProgram, Value};
use fi_syntax::{
    BinOp, Block, Expr, Function, Ident, Program, RecordDecl, Stmt, TestDecl, TypeKind, TypeRef,
    UnOp,
};

pub fn compile(program: &Program) -> IrProgram {
    let mut schemas = HashMap::new();
    for record in &program.records {
        schemas.insert(record.name.name.clone(), encode_schema(record));
    }
    let mut result = IrProgram::default();
    for function in &program.functions {
        let compiled = Compiler::new(&schemas).function(function);
        result.functions.insert(compiled.name.clone(), compiled);
    }
    for test in &program.tests {
        let compiled = Compiler::new(&schemas).test(test);
        result.functions.insert(compiled.name.clone(), compiled);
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
        TypeKind::Unit => "unit",
        TypeKind::Tensor(_) => "tensor",
        TypeKind::Named(name) if name == "?" => "?",
        TypeKind::Named(_) => "record",
    }
}

struct Compiler<'a> {
    code: Vec<Op>,
    schemas: &'a HashMap<String, String>,
    scopes: Vec<(HashMap<String, u16>, u16)>,
    next_slot: u16,
    max_slots: u16,
}

impl<'a> Compiler<'a> {
    fn new(schemas: &'a HashMap<String, String>) -> Self {
        Self {
            code: Vec::new(),
            schemas,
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
                        self.emit(Op::Pop);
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
            Expr::Agent { name, body, .. } => {
                self.emit(Op::Trace(format!("agent:start:{}", name)));
                self.block(body);
                self.emit(Op::Pop);
                self.emit(Op::Trace(format!("agent:end:{}", name)));
                self.emit(Op::Push(Value::Unit));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
