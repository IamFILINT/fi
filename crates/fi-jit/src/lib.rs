use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use cranelift::prelude::isa::TargetFrontendConfig;
use cranelift::prelude::*;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{Linkage, Module};
use fi_ir::{Function, Op, Program, Value as IrValue};

#[derive(Debug)]
pub enum JitError {
    UnsupportedOp(String),
    StackUnderflow(usize),
    NoReturn,
    JumpTargetOob(usize),
    Module(Box<cranelift_module::ModuleError>),
}

impl fmt::Display for JitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOp(msg) => write!(f, "unsupported opcode: {}", msg),
            Self::StackUnderflow(ip) => write!(f, "stack underflow at ip {}", ip),
            Self::NoReturn => write!(f, "no return instruction"),
            Self::JumpTargetOob(t) => write!(f, "jump target out of bounds: {}", t),
            Self::Module(e) => write!(f, "cranelift error: {}", e),
        }
    }
}

impl std::error::Error for JitError {}

impl From<cranelift_module::ModuleError> for JitError {
    fn from(e: cranelift_module::ModuleError) -> Self {
        Self::Module(Box::new(e))
    }
}

pub fn is_jittable(program: &Program) -> bool {
    program.functions.values().all(is_function_jittable)
}

fn is_function_jittable(func: &Function) -> bool {
    func.code.iter().all(is_op_supported)
}

fn is_op_supported(op: &Op) -> bool {
    matches!(
        op,
        Op::Push(IrValue::Int(_))
            | Op::Push(IrValue::Bool(_))
            | Op::Load(_)
            | Op::Store(_)
            | Op::Pop
            | Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Mod
            | Op::Neg
            | Op::Eq
            | Op::Ne
            | Op::Lt
            | Op::Le
            | Op::Gt
            | Op::Ge
            | Op::Not
            | Op::And
            | Op::Or
            | Op::Jump(_)
            | Op::JumpIfFalse(_)
            | Op::Call { .. }
            | Op::Ret
    )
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

fn analyze_stack(code: &[Op]) -> Result<StackAnalysis, JitError> {
    let mut targets: BTreeSet<usize> = BTreeSet::new();
    targets.insert(0);
    for (ip, op) in code.iter().enumerate() {
        match op {
            Op::Jump(t) => {
                if *t >= code.len() {
                    return Err(JitError::JumpTargetOob(*t));
                }
                targets.insert(*t);
            }
            Op::JumpIfFalse(t) => {
                if *t >= code.len() {
                    return Err(JitError::JumpTargetOob(*t));
                }
                targets.insert(*t);
                targets.insert(ip + 1);
            }
            _ => {}
        }
    }
    let mut start_depth: BTreeMap<usize, usize> = BTreeMap::new();
    start_depth.insert(0, 0);
    let mut depth: usize = 0;
    let mut max_depth = 0usize;
    for (ip, op) in code.iter().enumerate() {
        if let Some(&d) = start_depth.get(&ip) {
            depth = d;
        }
        if depth > max_depth {
            max_depth = depth;
        }
        let pops = stack_pops(op);
        if depth < pops {
            return Err(JitError::StackUnderflow(ip));
        }
        depth = depth.saturating_sub(pops);
        let pushes = stack_pushes(op);
        depth += pushes;
        match op {
            Op::Jump(t) => {
                start_depth.entry(*t).or_insert(depth);
            }
            Op::JumpIfFalse(t) => {
                start_depth.entry(*t).or_insert(depth);
            }
            Op::Ret => {}
            _ => {}
        }
    }
    Ok((targets, start_depth, max_depth))
}

struct Translator<'a> {
    builder: FunctionBuilder<'a>,
    slots: u16,
    argc: u16,
    func_refs: BTreeMap<String, cranelift::prelude::ir::FuncRef>,
    var_map: BTreeMap<u16, Variable>,
    stack_vars: Vec<Variable>,
    stack_depth: usize,
    block_map: BTreeMap<usize, Block>,
    current_ip: usize,
    terminated: bool,
}

impl<'a> Translator<'a> {
    fn new(
        builder: FunctionBuilder<'a>,
        slots: u16,
        argc: u16,
        func_refs: BTreeMap<String, cranelift::prelude::ir::FuncRef>,
    ) -> Self {
        Self {
            builder,
            slots,
            argc,
            func_refs,
            var_map: BTreeMap::new(),
            stack_vars: Vec::new(),
            stack_depth: 0,
            block_map: BTreeMap::new(),
            current_ip: 0,
            terminated: false,
        }
    }

    fn init_vars(&mut self, max_stack: usize, entry: Block) {
        let block_params = self.builder.block_params(entry).to_vec();
        for i in 0..self.slots {
            let var = self.builder.declare_var(types::I64);
            let init = if (i as u16) < self.argc {
                block_params[i as usize]
            } else {
                self.builder.ins().iconst(types::I64, 0)
            };
            self.builder.def_var(var, init);
            self.var_map.insert(i, var);
        }
        for _ in 0..max_stack {
            let var = self.builder.declare_var(types::I64);
            let zero = self.builder.ins().iconst(types::I64, 0);
            self.builder.def_var(var, zero);
            self.stack_vars.push(var);
        }
    }

    fn get_block(&mut self, ip: usize) -> Block {
        *self
            .block_map
            .entry(ip)
            .or_insert_with(|| self.builder.create_block())
    }

    fn switch_to_ip(&mut self, ip: usize) {
        let block = self.get_block(ip);
        if !self.terminated {
            self.builder.ins().jump(block, &[]);
        }
        self.builder.switch_to_block(block);
        self.terminated = false;
    }

    fn push_stack(&mut self, val: Value) -> Result<(), JitError> {
        if self.stack_depth >= self.stack_vars.len() {
            return Err(JitError::StackUnderflow(self.current_ip));
        }
        let var = self.stack_vars[self.stack_depth];
        self.builder.def_var(var, val);
        self.stack_depth += 1;
        Ok(())
    }

    fn pop_stack(&mut self) -> Result<Value, JitError> {
        if self.stack_depth == 0 {
            return Err(JitError::StackUnderflow(self.current_ip));
        }
        self.stack_depth -= 1;
        let var = self.stack_vars[self.stack_depth];
        Ok(self.builder.use_var(var))
    }

    fn translate(&mut self, code: &[Op]) -> Result<(), JitError> {
        let (targets, start_depths, max_depth) = analyze_stack(code)?;
        let entry = self.get_block(0);
        self.builder.switch_to_block(entry);
        self.builder.append_block_params_for_function_params(entry);
        self.init_vars(max_depth, entry);
        self.stack_depth = 0;

        for (ip, op) in code.iter().enumerate() {
            self.current_ip = ip;
            if ip > 0 {
                if targets.contains(&ip) {
                    self.switch_to_ip(ip);
                    if let Some(&d) = start_depths.get(&ip) {
                        self.stack_depth = d;
                    }
                } else if self.terminated {
                    let orphan = self.builder.create_block();
                    self.builder.switch_to_block(orphan);
                    self.terminated = false;
                }
            }

            match op {
                Op::Push(IrValue::Int(v)) => {
                    let val = self.builder.ins().iconst(types::I64, *v);
                    self.push_stack(val)?;
                }
                Op::Push(IrValue::Bool(b)) => {
                    let val = self.builder.ins().iconst(types::I64, i64::from(*b));
                    self.push_stack(val)?;
                }
                Op::Push(v) => {
                    return Err(JitError::UnsupportedOp(format!("value {:?}", v)));
                }
                Op::Load(slot) => {
                    if *slot >= self.slots {
                        return Err(JitError::UnsupportedOp(format!(
                            "slot {} out of bounds",
                            slot
                        )));
                    }
                    let var = self.var_map[slot];
                    let val = self.builder.use_var(var);
                    self.push_stack(val)?;
                }
                Op::Store(slot) => {
                    if *slot >= self.slots {
                        return Err(JitError::UnsupportedOp(format!(
                            "slot {} out of bounds",
                            slot
                        )));
                    }
                    let val = self.pop_stack()?;
                    let var = self.var_map[slot];
                    self.builder.def_var(var, val);
                }
                Op::Pop => {
                    self.pop_stack()?;
                }
                Op::Add => self.int_binop(|b, a, b2| b.ins().iadd(a, b2))?,
                Op::Sub => self.int_binop(|b, a, b2| b.ins().isub(a, b2))?,
                Op::Mul => self.int_binop(|b, a, b2| b.ins().imul(a, b2))?,
                Op::Div => self.int_divmod(true)?,
                Op::Mod => self.int_divmod(false)?,
                Op::Neg => {
                    let v = self.pop_stack()?;
                    let val = self.builder.ins().ineg(v);
                    self.push_stack(val)?;
                }
                Op::Eq => self.cmp_binop(IntCC::Equal)?,
                Op::Ne => self.cmp_binop(IntCC::NotEqual)?,
                Op::Lt => self.cmp_binop(IntCC::SignedLessThan)?,
                Op::Le => self.cmp_binop(IntCC::SignedLessThanOrEqual)?,
                Op::Gt => self.cmp_binop(IntCC::SignedGreaterThan)?,
                Op::Ge => self.cmp_binop(IntCC::SignedGreaterThanOrEqual)?,
                Op::Not => {
                    let v = self.pop_stack()?;
                    let cmp = self.builder.ins().icmp_imm_s(IntCC::Equal, v, 0);
                    let val = self.builder.ins().uextend(types::I64, cmp);
                    self.push_stack(val)?;
                }
                Op::And => self.int_binop(|b, a, b2| b.ins().band(a, b2))?,
                Op::Or => self.int_binop(|b, a, b2| b.ins().bor(a, b2))?,
                Op::Call { name, argc } => self.compile_call(name, *argc)?,
                Op::Jump(target) => {
                    let block = self.get_block(*target);
                    self.builder.ins().jump(block, &[]);
                    self.terminated = true;
                }
                Op::JumpIfFalse(target) => {
                    let cond = self.pop_stack()?;
                    let is_zero = self.builder.ins().icmp_imm_s(IntCC::Equal, cond, 0);
                    let target_block = self.get_block(*target);
                    let fallthrough = self.get_block(self.current_ip + 1);
                    self.builder
                        .ins()
                        .brif(is_zero, target_block, &[], fallthrough, &[]);
                    self.terminated = true;
                }
                Op::Ret => {
                    let val = self.pop_stack()?;
                    self.builder.ins().return_(&[val]);
                    self.terminated = true;
                }
                _ => {
                    return Err(JitError::UnsupportedOp(format!("{:?}", op)));
                }
            }
        }

        if !self.terminated {
            return Err(JitError::NoReturn);
        }
        Ok(())
    }

    fn int_binop<F>(&mut self, f: F) -> Result<(), JitError>
    where
        F: FnOnce(&mut FunctionBuilder, Value, Value) -> Value,
    {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let val = f(&mut self.builder, lhs, rhs);
        self.push_stack(val)
    }

    fn cmp_binop(&mut self, cc: IntCC) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let cmp = self.builder.ins().icmp(cc, lhs, rhs);
        let val = self.builder.ins().uextend(types::I64, cmp);
        self.push_stack(val)
    }

    fn int_divmod(&mut self, is_div: bool) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;

        let is_zero = self.builder.ins().icmp_imm_s(IntCC::Equal, rhs, 0);
        self.builder
            .ins()
            .trapnz(is_zero, TrapCode::INTEGER_DIVISION_BY_ZERO);

        let is_min = self.builder.ins().icmp_imm_s(IntCC::Equal, lhs, i64::MIN);
        let is_neg1 = self.builder.ins().icmp_imm_s(IntCC::Equal, rhs, -1);
        let overflow = self.builder.ins().band(is_min, is_neg1);
        self.builder
            .ins()
            .trapnz(overflow, TrapCode::INTEGER_OVERFLOW);

        let val = if is_div {
            self.builder.ins().sdiv(lhs, rhs)
        } else {
            self.builder.ins().srem(lhs, rhs)
        };
        self.push_stack(val)
    }

    fn compile_call(&mut self, name: &str, argc: u16) -> Result<(), JitError> {
        let func_ref = self
            .func_refs
            .get(name)
            .ok_or_else(|| JitError::UnsupportedOp(format!("unknown function {}", name)))?;

        let mut args = Vec::with_capacity(argc as usize);
        for _ in 0..argc {
            args.push(self.pop_stack()?);
        }
        args.reverse();
        let call = self.builder.ins().call(*func_ref, &args);
        let results = self.builder.inst_results(call);
        self.push_stack(results[0])
    }

    fn finish(mut self, frontend_config: TargetFrontendConfig) {
        self.builder.seal_all_blocks();
        self.builder.finalize(frontend_config);
    }
}

pub struct Jit {
    module: JITModule,
    main_id: cranelift_module::FuncId,
}

fn infer_arities(program: &Program) -> Result<BTreeMap<String, u16>, JitError> {
    let mut arities: BTreeMap<String, u16> = BTreeMap::new();
    for func in program.functions.values() {
        for op in &func.code {
            if let Op::Call { name, argc } = op {
                match arities.get(name) {
                    Some(existing) if *existing != *argc => {
                        return Err(JitError::UnsupportedOp(format!(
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

impl Jit {
    pub fn compile(program: &Program) -> Result<Self, JitError> {
        let jit_builder = JITBuilder::new(cranelift_module::default_libcall_names())?;
        let mut module = JITModule::new(jit_builder);

        let main_func = program
            .functions
            .get("main")
            .ok_or_else(|| JitError::UnsupportedOp("no main function".to_string()))?;
        if !is_function_jittable(main_func) {
            return Err(JitError::UnsupportedOp("main not jittable".to_string()));
        }
        for func in program.functions.values() {
            if !is_function_jittable(func) {
                return Err(JitError::UnsupportedOp(format!(
                    "{} not jittable",
                    func.name
                )));
            }
        }

        let arities = infer_arities(program)?;

        let mut func_ids: BTreeMap<String, cranelift_module::FuncId> = BTreeMap::new();
        for name in program.functions.keys() {
            let argc = *arities.get(name).unwrap_or(&0);
            let mut sig = module.make_signature();
            for _ in 0..argc {
                sig.params.push(AbiParam::new(types::I64));
            }
            sig.returns.push(AbiParam::new(types::I64));
            let id = module.declare_function(name, Linkage::Local, &sig)?;
            func_ids.insert(name.clone(), id);
        }

        let frontend_config = module.target_config();
        for (name, func) in &program.functions {
            let argc = *arities.get(name).unwrap_or(&0);
            let mut sig = module.make_signature();
            for _ in 0..argc {
                sig.params.push(AbiParam::new(types::I64));
            }
            sig.returns.push(AbiParam::new(types::I64));
            let func_id = func_ids[name];

            let mut ctx = module.make_context();
            ctx.func.signature = sig;

            let mut func_refs: BTreeMap<String, cranelift::prelude::ir::FuncRef> =
                BTreeMap::new();
            for op in &func.code {
                if let Op::Call {
                    name: callee_name,
                    argc: callee_argc,
                } = op
                {
                    let mut callee_sig = module.make_signature();
                    for _ in 0..*callee_argc {
                        callee_sig.params.push(AbiParam::new(types::I64));
                    }
                    callee_sig.returns.push(AbiParam::new(types::I64));
                    let callee_ref = module.declare_function_in_func(
                        &mut ctx.func,
                        callee_name,
                        Linkage::Local,
                        &callee_sig,
                    )?;
                    func_refs.insert(callee_name.clone(), callee_ref);
                }
            }

            let mut func_ctx = FunctionBuilderContext::new();

            let mut translator = Translator::new(
                FunctionBuilder::new(&mut ctx.func, &mut func_ctx),
                func.slots,
                argc,
                func_refs,
            );
            translator.translate(&func.code)?;
            translator.finish(frontend_config);

            module.define_function(func_id, &mut ctx)?;
            module.clear_context(&mut ctx);
        }

        module.finalize_definitions()?;

        let main_id = func_ids["main"];
        Ok(Self { module, main_id })
    }

    pub fn run_main(&mut self) -> i64 {
        let code = self.module.get_finalized_function(self.main_id);
        let func: extern "C" fn() -> i64 = unsafe { std::mem::transmute(code) };
        func()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fi_codegen::compile;
    use fi_ir::Value;
    use fi_lexer::tokenize;
    use fi_parser::parse;
    use fi_typeck::check;
    use fi_vm::{run, VmOptions};

    fn compile_source(source: &str) -> Program {
        let (tokens, lex_errs) = tokenize(source);
        assert!(
            !lex_errs.has_errors(),
            "lex: {}",
            lex_errs.render_all(source, "test.fi")
        );
        let (program, parse_errs) = parse(tokens);
        assert!(
            !parse_errs.has_errors(),
            "parse: {}",
            parse_errs.render_all(source, "test.fi")
        );
        let type_errs = check(&program);
        assert!(
            !type_errs.has_errors(),
            "type: {}",
            type_errs.render_all(source, "test.fi")
        );
        compile(&program)
    }

    fn run_vm(source: &str) -> i64 {
        let program = compile_source(source);
        let result = run(&program, &VmOptions::default()).unwrap();
        match result {
            Value::Int(v) => v,
            _ => panic!("expected int, got {:?}", result),
        }
    }

    #[test]
    fn jit_basic_arithmetic() {
        let source = "fn main() -> int { 1 + 2 * 3 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        let jit_result = jit.run_main();
        let vm_result = run_vm(source);
        assert_eq!(jit_result, vm_result);
    }

    #[test]
    fn jit_let_and_add() {
        let source = "fn main() -> int { let x: int = 40; x + 2 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_if_else() {
        let source = "fn main() -> int { if 1 < 2 { 10 } else { 20 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_neg_mul() {
        let source = "fn main() -> int { (5 - 8) * -2 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bool_and_or() {
        let source = "fn main() -> int { if (1 < 2) && (3 > 1) { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_div() {
        let source = "fn main() -> int { 6 / 2 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 3);
    }

    #[test]
    fn jit_mod() {
        let source = "fn main() -> int { 7 % 3 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
    }

    #[test]
    fn jit_call() {
        let source = "fn square(x: int) -> int { x * x } fn main() -> int { square(7) }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 49);
    }

    #[test]
    fn jit_call_two_args() {
        let source = "fn add(x: int, y: int) -> int { x + y } fn main() -> int { add(3, 4) }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 7);
    }

    #[test]
    fn jit_nested_call() {
        let source = "fn double(x: int) -> int { x * 2 }\nfn triple(x: int) -> int { x * 3 }\nfn main() -> int { double(triple(5)) }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 30);
    }

    #[test]
    fn jit_call_with_local() {
        let source =
            "fn square(x: int) -> int { let y: int = x; y * y } fn main() -> int { square(5) + 1 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 26);
    }
}
