use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use fi_ir::{Function as IrFunction, Op, Program, Value as IrValue};
use inkwell::basic_block::BasicBlock;
use inkwell::builder::Builder;
use inkwell::context::Context;
use inkwell::targets::{
    CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine,
};
use inkwell::types::{BasicMetadataTypeEnum, IntType};
use inkwell::values::{BasicMetadataValueEnum, FunctionValue, IntValue, PointerValue};
use inkwell::IntPredicate;

#[derive(Debug)]
pub enum AotError {
    UnsupportedOp(String),
    StackUnderflow(usize),
    JumpTargetOob(usize),
    NoReturn,
    Target(String),
    Module(String),
    Link(String),
    Io(String),
}

impl fmt::Display for AotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOp(msg) => write!(f, "unsupported opcode: {}", msg),
            Self::StackUnderflow(ip) => write!(f, "stack underflow at ip {}", ip),
            Self::JumpTargetOob(target) => write!(f, "jump target out of bounds: {}", target),
            Self::NoReturn => write!(f, "no return instruction"),
            Self::Target(msg) => write!(f, "llvm target: {}", msg),
            Self::Module(msg) => write!(f, "llvm module: {}", msg),
            Self::Link(msg) => write!(f, "linker failed: {}", msg),
            Self::Io(msg) => write!(f, "I/O error: {}", msg),
        }
    }
}

impl std::error::Error for AotError {}

const RUNTIME_C: &str = r#"#include <stdio.h>

void fi_print(long long value) {
    printf("%lld\n", value);
}

extern long long fi_main(void);

int main(void) {
    printf("%lld\n", fi_main());
    return 0;
}
"#;

pub fn compile_executable(program: &Program, output: &Path) -> Result<(), AotError> {
    let dir = temp_dir();
    fs::create_dir_all(&dir).map_err(|e| AotError::Io(e.to_string()))?;
    let object = dir.join("program.o");
    let stub = dir.join("runtime.c");

    if let Err(error) = compile_object(program, &object) {
        let _ = fs::remove_dir_all(&dir);
        return Err(error);
    }
    fs::write(&stub, RUNTIME_C).map_err(|e| AotError::Io(e.to_string()))?;

    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let status = Command::new(&cc)
        .arg("-O2")
        .arg(&stub)
        .arg(&object)
        .arg("-o")
        .arg(output)
        .status()
        .map_err(|e| AotError::Link(format!("cannot run `{}`: {}", cc, e)));

    let _ = fs::remove_dir_all(&dir);

    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(AotError::Link(format!("`{}` exited with {}", cc, status))),
        Err(error) => Err(error),
    }
}

pub fn compile_object(program: &Program, output: &Path) -> Result<(), AotError> {
    Target::initialize_native(&InitializationConfig::default()).map_err(AotError::Target)?;

    let context = Context::create();
    let module = context.create_module("fi_aot");
    let builder = context.create_builder();
    let i64_type = context.i64_type();
    let void_type = context.void_type();

    let print_type = void_type.fn_type(&[i64_type.into()], false);
    let print_fn = module.add_function("fi_print", print_type, None);

    let arities = infer_arities(program)?;
    let mut names: Vec<&String> = program.functions.keys().collect();
    names.sort();

    let mut symbols: BTreeMap<String, FunctionValue> = BTreeMap::new();
    for (index, name) in names.iter().enumerate() {
        let argc = *arities.get(name.as_str()).unwrap_or(&0);
        let params: Vec<BasicMetadataTypeEnum> = (0..argc).map(|_| i64_type.into()).collect();
        let fn_type = i64_type.fn_type(&params, false);
        let symbol = if name.as_str() == "main" {
            "fi_main".to_string()
        } else {
            format!("fi_f{}", index)
        };
        let value = module.add_function(&symbol, fn_type, None);
        symbols.insert(name.to_string(), value);
    }

    let triple = TargetMachine::get_default_triple();
    let target = Target::from_triple(&triple).map_err(|e| AotError::Target(e.to_string()))?;
    let machine = target
        .create_target_machine(
            &triple,
            "generic",
            "",
            inkwell::OptimizationLevel::Default,
            RelocMode::PIC,
            CodeModel::Default,
        )
        .ok_or_else(|| AotError::Target("failed to create target machine".to_string()))?;

    module.set_triple(&triple);
    let data_layout = machine.get_target_data().get_data_layout();
    module.set_data_layout(&data_layout);

    for (name, function) in &program.functions {
        let llvm_fn = symbols[name];
        let argc = *arities.get(name).unwrap_or(&0);
        let translator = Translator {
            context: &context,
            builder: &builder,
            i64_type,
            print_fn,
            symbols: &symbols,
        };
        translator.translate(llvm_fn, function, argc)?;
    }

    module
        .verify()
        .map_err(|e| AotError::Module(e.to_string()))?;
    machine
        .write_to_file(&module, FileType::Object, output)
        .map_err(|e| AotError::Io(e.to_string()))?;
    Ok(())
}

struct Translator<'ctx, 'map> {
    context: &'ctx Context,
    builder: &'map Builder<'ctx>,
    i64_type: IntType<'ctx>,
    print_fn: FunctionValue<'ctx>,
    symbols: &'map BTreeMap<String, FunctionValue<'ctx>>,
}

impl<'ctx, 'map> Translator<'ctx, 'map> {
    fn translate(
        &self,
        llvm_fn: FunctionValue<'ctx>,
        function: &IrFunction,
        argc: u16,
    ) -> Result<(), AotError> {
        let (targets, start_depths, max_depth) = analyze_stack(&function.code)?;
        if function.code.is_empty() {
            return Err(AotError::NoReturn);
        }

        let entry = self.context.append_basic_block(llvm_fn, "entry");

        let mut blocks: BTreeMap<usize, BasicBlock> = BTreeMap::new();
        for target in &targets {
            if *target >= function.code.len() {
                continue;
            }
            let block = self
                .context
                .append_basic_block(llvm_fn, &format!("bb{}", target));
            blocks.insert(*target, block);
        }

        self.builder.position_at_end(entry);

        let mut slot_ptrs: Vec<PointerValue> = Vec::with_capacity(function.slots as usize);
        for slot in 0..function.slots as usize {
            let ptr = self
                .builder
                .build_alloca(self.i64_type, &format!("slot{}", slot));
            let init = if slot < argc as usize {
                llvm_fn
                    .get_nth_param(slot as u32)
                    .ok_or_else(|| AotError::UnsupportedOp(format!("missing parameter {}", slot)))?
                    .into_int_value()
            } else {
                self.i64_type.const_int(0, false)
            };
            self.builder.build_store(ptr, init);
            slot_ptrs.push(ptr);
        }

        let mut stack_ptrs: Vec<PointerValue> = Vec::with_capacity(max_depth);
        for slot in 0..max_depth {
            let ptr = self
                .builder
                .build_alloca(self.i64_type, &format!("stk{}", slot));
            self.builder
                .build_store(ptr, self.i64_type.const_int(0, false));
            stack_ptrs.push(ptr);
        }

        self.builder.build_unconditional_branch(blocks[&0]);

        let mut depth = 0usize;
        let mut terminated = false;

        for (ip, op) in function.code.iter().enumerate() {
            if targets.contains(&ip) {
                if ip > 0 && !terminated {
                    self.builder.build_unconditional_branch(blocks[&ip]);
                }
                self.builder.position_at_end(blocks[&ip]);
                if let Some(&start) = start_depths.get(&ip) {
                    depth = start;
                }
                terminated = false;
            } else if terminated {
                let orphan = self
                    .context
                    .append_basic_block(llvm_fn, &format!("dead{}", ip));
                self.builder.position_at_end(orphan);
                terminated = false;
            }

            match op {
                Op::Push(IrValue::Int(value)) => {
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        ip,
                        self.i64_type.const_int(*value as u64, true),
                    )?;
                }
                Op::Push(IrValue::Bool(value)) => {
                    let raw = if *value { 1 } else { 0 };
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        ip,
                        self.i64_type.const_int(raw, false),
                    )?;
                }
                Op::Push(IrValue::Float(_)) => {
                    return Err(AotError::UnsupportedOp(
                        "float values in the LLVM AOT backend".to_string(),
                    ));
                }
                Op::Push(value) => {
                    return Err(AotError::UnsupportedOp(format!("{:?}", value)));
                }
                Op::Load(slot) => {
                    let ptr = *slot_ptrs.get(*slot as usize).ok_or_else(|| {
                        AotError::UnsupportedOp(format!("slot {} out of range", slot))
                    })?;
                    let value = self.builder.build_load(ptr, "load").into_int_value();
                    push(self.builder, &stack_ptrs, &mut depth, ip, value)?;
                }
                Op::Store(slot) => {
                    let value = pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                    let ptr = *slot_ptrs.get(*slot as usize).ok_or_else(|| {
                        AotError::UnsupportedOp(format!("slot {} out of range", slot))
                    })?;
                    self.builder.build_store(ptr, value);
                }
                Op::Pop => {
                    pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                }
                Op::Add => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_int_add(l, r, "add")
                })?,
                Op::Sub => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_int_sub(l, r, "sub")
                })?,
                Op::Mul => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_int_mul(l, r, "mul")
                })?,
                Op::Div => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_int_signed_div(l, r, "div")
                })?,
                Op::Mod => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_int_signed_rem(l, r, "mod")
                })?,
                Op::Neg => {
                    let value = pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                    let neg = self.builder.build_int_neg(value, "neg");
                    push(self.builder, &stack_ptrs, &mut depth, ip, neg)?;
                }
                Op::Not => {
                    let value = pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                    let zero = self.i64_type.const_int(0, false);
                    let cmp = self
                        .builder
                        .build_int_compare(IntPredicate::EQ, value, zero, "not");
                    let flag = self.builder.build_int_z_extend(cmp, self.i64_type, "notz");
                    push(self.builder, &stack_ptrs, &mut depth, ip, flag)?;
                }
                Op::Eq => cmp_binop(
                    self.builder,
                    self.i64_type,
                    &stack_ptrs,
                    &mut depth,
                    ip,
                    IntPredicate::EQ,
                )?,
                Op::Ne => cmp_binop(
                    self.builder,
                    self.i64_type,
                    &stack_ptrs,
                    &mut depth,
                    ip,
                    IntPredicate::NE,
                )?,
                Op::Lt => cmp_binop(
                    self.builder,
                    self.i64_type,
                    &stack_ptrs,
                    &mut depth,
                    ip,
                    IntPredicate::SLT,
                )?,
                Op::Le => cmp_binop(
                    self.builder,
                    self.i64_type,
                    &stack_ptrs,
                    &mut depth,
                    ip,
                    IntPredicate::SLE,
                )?,
                Op::Gt => cmp_binop(
                    self.builder,
                    self.i64_type,
                    &stack_ptrs,
                    &mut depth,
                    ip,
                    IntPredicate::SGT,
                )?,
                Op::Ge => cmp_binop(
                    self.builder,
                    self.i64_type,
                    &stack_ptrs,
                    &mut depth,
                    ip,
                    IntPredicate::SGE,
                )?,
                Op::And => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_and(l, r, "and")
                })?,
                Op::Or => binop(self.builder, &stack_ptrs, &mut depth, ip, |b, l, r| {
                    b.build_or(l, r, "or")
                })?,
                Op::Jump(target) => {
                    self.builder.build_unconditional_branch(blocks[target]);
                    terminated = true;
                }
                Op::JumpIfFalse(target) => {
                    if ip + 1 >= function.code.len() {
                        return Err(AotError::UnsupportedOp(
                            "conditional fallthrough out of bounds".to_string(),
                        ));
                    }
                    let fallthrough = blocks[&(ip + 1)];
                    let condition = pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                    let zero = self.i64_type.const_int(0, false);
                    let is_zero =
                        self.builder
                            .build_int_compare(IntPredicate::EQ, condition, zero, "jf");
                    self.builder
                        .build_conditional_branch(is_zero, blocks[target], fallthrough);
                    terminated = true;
                }
                Op::Call { name, argc } => {
                    if name.as_str() == "print" {
                        if *argc != 1 {
                            return Err(AotError::UnsupportedOp(format!(
                                "print expects 1 argument, got {}",
                                argc
                            )));
                        }
                        let argument = pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                        self.builder
                            .build_call(self.print_fn, &[argument.into()], "");
                        push(
                            self.builder,
                            &stack_ptrs,
                            &mut depth,
                            ip,
                            self.i64_type.const_int(0, false),
                        )?;
                    } else {
                        let callee = self.symbols.get(name).ok_or_else(|| {
                            AotError::UnsupportedOp(format!("unknown function {}", name))
                        })?;
                        let mut args: Vec<BasicMetadataValueEnum> =
                            Vec::with_capacity(*argc as usize);
                        for _ in 0..*argc {
                            args.push(pop(self.builder, &stack_ptrs, &mut depth, ip)?.into());
                        }
                        args.reverse();
                        let call = self.builder.build_call(*callee, &args, "call");
                        let result = match call.try_as_basic_value().left() {
                            Some(value) => value.into_int_value(),
                            None => self.i64_type.const_int(0, false),
                        };
                        push(self.builder, &stack_ptrs, &mut depth, ip, result)?;
                    }
                }
                Op::Ret => {
                    let value = pop(self.builder, &stack_ptrs, &mut depth, ip)?;
                    self.builder.build_return(Some(&value));
                    terminated = true;
                }
                other => {
                    return Err(AotError::UnsupportedOp(format!("{:?}", other)));
                }
            }
        }

        if !terminated {
            return Err(AotError::NoReturn);
        }
        Ok(())
    }
}

fn push<'ctx>(
    builder: &Builder<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    ip: usize,
    value: IntValue<'ctx>,
) -> Result<(), AotError> {
    let ptr = *stack_ptrs.get(*depth).ok_or(AotError::StackUnderflow(ip))?;
    builder.build_store(ptr, value);
    *depth += 1;
    Ok(())
}

fn pop<'ctx>(
    builder: &Builder<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    ip: usize,
) -> Result<IntValue<'ctx>, AotError> {
    if *depth == 0 {
        return Err(AotError::StackUnderflow(ip));
    }
    *depth -= 1;
    let ptr = stack_ptrs[*depth];
    Ok(builder.build_load(ptr, "stk").into_int_value())
}

fn binop<'ctx, F>(
    builder: &Builder<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    ip: usize,
    apply: F,
) -> Result<(), AotError>
where
    F: FnOnce(&Builder<'ctx>, IntValue<'ctx>, IntValue<'ctx>) -> IntValue<'ctx>,
{
    let rhs = pop(builder, stack_ptrs, depth, ip)?;
    let lhs = pop(builder, stack_ptrs, depth, ip)?;
    let value = apply(builder, lhs, rhs);
    push(builder, stack_ptrs, depth, ip, value)
}

fn cmp_binop<'ctx>(
    builder: &Builder<'ctx>,
    i64_type: IntType<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    ip: usize,
    predicate: IntPredicate,
) -> Result<(), AotError> {
    let rhs = pop(builder, stack_ptrs, depth, ip)?;
    let lhs = pop(builder, stack_ptrs, depth, ip)?;
    let cmp = builder.build_int_compare(predicate, lhs, rhs, "cmp");
    let value = builder.build_int_z_extend(cmp, i64_type, "cmpz");
    push(builder, stack_ptrs, depth, ip, value)
}

fn infer_arities(program: &Program) -> Result<BTreeMap<String, u16>, AotError> {
    let mut arities: BTreeMap<String, u16> = BTreeMap::new();
    for function in program.functions.values() {
        for op in &function.code {
            if let Op::Call { name, argc } = op {
                match arities.get(name) {
                    Some(existing) if *existing != *argc => {
                        return Err(AotError::UnsupportedOp(format!(
                            "inconsistent arity for {}",
                            name
                        )));
                    }
                    _ => {
                        arities.insert(name.clone(), *argc);
                    }
                }
            }
        }
    }
    Ok(arities)
}

fn stack_pops(op: &Op) -> usize {
    match op {
        Op::Push(_) | Op::Load(_) => 0,
        Op::Store(_) | Op::Pop => 1,
        Op::Add
        | Op::Sub
        | Op::Mul
        | Op::Div
        | Op::Mod
        | Op::Eq
        | Op::Ne
        | Op::Lt
        | Op::Le
        | Op::Gt
        | Op::Ge
        | Op::And
        | Op::Or => 2,
        Op::Neg | Op::Not => 1,
        Op::Jump(_) => 0,
        Op::JumpIfFalse(_) => 1,
        Op::Call { argc, .. } => *argc as usize,
        Op::Ret => 1,
        _ => 0,
    }
}

fn stack_pushes(op: &Op) -> usize {
    match op {
        Op::Push(_) | Op::Load(_) => 1,
        Op::Store(_) | Op::Pop => 0,
        Op::Add
        | Op::Sub
        | Op::Mul
        | Op::Div
        | Op::Mod
        | Op::Eq
        | Op::Ne
        | Op::Lt
        | Op::Le
        | Op::Gt
        | Op::Ge
        | Op::And
        | Op::Or => 1,
        Op::Neg | Op::Not => 1,
        Op::Jump(_) | Op::JumpIfFalse(_) | Op::Ret => 0,
        Op::Call { .. } => 1,
        _ => 0,
    }
}

type StackAnalysis = (BTreeSet<usize>, BTreeMap<usize, usize>, usize);

fn analyze_stack(code: &[Op]) -> Result<StackAnalysis, AotError> {
    let mut targets: BTreeSet<usize> = BTreeSet::new();
    targets.insert(0);
    for (ip, op) in code.iter().enumerate() {
        match op {
            Op::Jump(target) => {
                if *target >= code.len() {
                    return Err(AotError::JumpTargetOob(*target));
                }
                targets.insert(*target);
            }
            Op::JumpIfFalse(target) => {
                if *target >= code.len() {
                    return Err(AotError::JumpTargetOob(*target));
                }
                targets.insert(*target);
                targets.insert(ip + 1);
            }
            _ => {}
        }
    }

    let mut start_depths: BTreeMap<usize, usize> = BTreeMap::new();
    start_depths.insert(0, 0);
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    for (ip, op) in code.iter().enumerate() {
        if let Some(&start) = start_depths.get(&ip) {
            depth = start;
        }
        if depth > max_depth {
            max_depth = depth;
        }
        let pops = stack_pops(op);
        if depth < pops {
            return Err(AotError::StackUnderflow(ip));
        }
        depth -= pops;
        depth += stack_pushes(op);
        match op {
            Op::Jump(target) => {
                start_depths.entry(*target).or_insert(depth);
            }
            Op::JumpIfFalse(target) => {
                start_depths.entry(*target).or_insert(depth);
            }
            _ => {}
        }
    }
    Ok((targets, start_depths, max_depth))
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir() -> PathBuf {
    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!("fi-aot-{}-{}", std::process::id(), id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fi_codegen::compile;
    use fi_lexer::tokenize;
    use fi_parser::parse;
    use fi_typeck::check;

    fn compile_source(source: &str) -> Program {
        let (tokens, lex_errors) = tokenize(source);
        assert!(lex_errors.is_empty());
        let (ast, parse_errors) = parse(tokens);
        assert!(parse_errors.is_empty());
        let type_errors = check(&ast);
        assert!(type_errors.is_empty());
        compile(&ast)
    }

    fn run_native(label: &str, source: &str) -> String {
        let program = compile_source(source);
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let executable = dir.join(format!("{}.bin", label));
        compile_executable(&program, &executable).expect("AOT build failed");
        let output = Command::new(&executable)
            .output()
            .expect("failed to run native executable");
        let _ = fs::remove_dir_all(&dir);
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    }

    #[test]
    fn aot_executable_runs_recursive_fib() {
        let source = r#"
fn fib(n: int) -> int {
    if n <= 1 { n }
    else { fib(n - 1) + fib(n - 2) }
}

fn main() -> int {
    fib(10)
}
"#;
        assert_eq!(run_native("fib", source), "55\n");
    }

    #[test]
    fn aot_executable_prints_builtin() {
        let source = r#"
fn square(x: int) -> int {
    x * x
}

fn main() -> int effects io {
    let answer: int = square(7);
    print(answer);
    answer - 7
}
"#;
        assert_eq!(run_native("hello", source), "49\n42\n");
    }

    #[test]
    fn aot_rejects_float_values() {
        let source = r#"
fn main() -> float {
    1.5
}
"#;
        let program = compile_source(source);
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let object = dir.join("float.o");
        assert!(compile_object(&program, &object).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
