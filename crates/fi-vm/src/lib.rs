use fi_diagnostics::Diagnostic;
use fi_ir::{tool_function_name, Op, Program, Value};
use std::io::{BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

#[derive(Clone, Debug, Default)]
pub struct VmOptions {
    pub trace: bool,
    pub trace_jsonl: bool,
    pub stream: bool,
    pub seed: u64,
    pub allow_ffi: bool,
    pub ffi_allowed_libs: Vec<String>,
    pub allow_py: bool,
    pub py_allowed_modules: Vec<String>,
}

#[derive(Debug)]
struct Frame {
    name: String,
    base: usize,
    ip: usize,
}

pub fn run(program: &Program, options: &VmOptions) -> Result<Value, Diagnostic> {
    if !program.functions.contains_key("main") {
        return Err(runtime_error("R0007", "no `main` function found"));
    }
    run_frame(program, "main", options)
}

pub fn run_function(
    program: &Program,
    function: &str,
    options: &VmOptions,
) -> Result<Value, Diagnostic> {
    if !program.functions.contains_key(function) {
        return Err(runtime_error(
            "R0011",
            format!("function `{}` not found in bytecode", function),
        ));
    }
    run_frame(program, function, options)
}

fn run_frame(program: &Program, function: &str, options: &VmOptions) -> Result<Value, Diagnostic> {
    let mut vm = Vm {
        program,
        options,
        stack: Vec::new(),
        frames: Vec::new(),
        steps: 0,
        py_worker: None,
    };
    vm.frames.push(Frame {
        name: function.to_string(),
        base: 0,
        ip: 0,
    });
    vm.execute()
}

fn run_tool_frame(
    program: &Program,
    function: &str,
    options: &VmOptions,
    args: Vec<Value>,
) -> Result<Value, Diagnostic> {
    let compiled = program.functions.get(function).ok_or_else(|| {
        runtime_error(
            "R0013",
            format!(
                "compiled tool `{}` is not in bytecode",
                function.trim_start_matches("$tool$")
            ),
        )
    })?;
    let mut stack = args;
    stack.resize(compiled.slots as usize, Value::Unit);
    let mut vm = Vm {
        program,
        options,
        stack,
        frames: Vec::new(),
        steps: 0,
        py_worker: None,
    };
    vm.frames.push(Frame {
        name: function.to_string(),
        base: 0,
        ip: 0,
    });
    vm.execute()
}

struct Vm<'a> {
    program: &'a Program,
    options: &'a VmOptions,
    stack: Vec<Value>,
    frames: Vec<Frame>,
    steps: usize,
    py_worker: Option<PyWorker>,
}

impl Vm<'_> {
    fn call_py(
        &mut self,
        module: &str,
        symbol: &str,
        arg_tys: &[fi_ir::PyType],
        ret: &fi_ir::PyType,
        args: &[Value],
    ) -> Result<Value, Diagnostic> {
        if self.py_worker.is_none() {
            self.py_worker = Some(PyWorker::spawn()?);
        }
        let worker = self
            .py_worker
            .as_mut()
            .ok_or_else(|| runtime_error("R0101", "Python worker unavailable"))?;
        worker.call(module, symbol, arg_tys, ret, args)
    }

    fn execute(&mut self) -> Result<Value, Diagnostic> {
        const LIMIT: usize = 10_000_000;
        loop {
            if self.steps >= LIMIT {
                return Err(runtime_error(
                    "R0008",
                    "instruction limit exceeded (possible infinite loop)",
                ));
            }
            self.steps += 1;
            let (name, base, ip) = {
                let frame = self.frames.last().unwrap();
                (frame.name.clone(), frame.base, frame.ip)
            };
            let function =
                self.program.functions.get(&name).ok_or_else(|| {
                    runtime_error("R0003", format!("unknown function `{}`", name))
                })?;
            let op = function.code.get(ip).cloned().ok_or_else(|| {
                runtime_error(
                    "R0004",
                    format!("function `{}` ran past the end of its bytecode", name),
                )
            })?;
            let next_ip = ip + 1;

            match op {
                Op::Push(value) => self.stack.push(value),
                Op::Load(slot) => {
                    let index = base
                        .checked_add(slot as usize)
                        .ok_or_else(|| runtime_error("R0001", "slot index overflow"))?;
                    let value = self.stack.get(index).cloned().ok_or_else(|| {
                        runtime_error("R0001", format!("load from missing slot {}", slot))
                    })?;
                    self.stack.push(value);
                }
                Op::Store(slot) => {
                    let value = self.pop()?;
                    let index = base
                        .checked_add(slot as usize)
                        .ok_or_else(|| runtime_error("R0001", "slot index overflow"))?;
                    if index >= self.stack.len() {
                        self.stack.resize(index + 1, Value::Unit);
                    }
                    self.stack[index] = value;
                }
                Op::Pop => {
                    self.pop()?;
                }
                Op::Add => self.numeric_op("+")?,
                Op::Sub => self.numeric_op("-")?,
                Op::Mul => self.numeric_op("*")?,
                Op::Div => self.numeric_op("/")?,
                Op::Mod => self.numeric_op("%")?,
                Op::Neg => {
                    let value = self.pop()?;
                    match value {
                        Value::Int(v) => self.stack.push(Value::Int(v.wrapping_neg())),
                        Value::Float(v) => self.stack.push(Value::Float(-v)),
                        other => return Err(self.operand_error("negation", &other)),
                    }
                }
                Op::Not => {
                    let value = self.pop_bool("`!`")?;
                    self.stack.push(Value::Bool(!value));
                }
                Op::Eq | Op::Ne => {
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    let equal = match (&lhs, &rhs) {
                        (Value::Int(a), Value::Int(b)) => a == b,
                        (Value::Float(a), Value::Float(b)) => a == b,
                        (Value::Bool(a), Value::Bool(b)) => a == b,
                        (Value::Str(a), Value::Str(b)) => a == b,
                        (Value::Bytes(a), Value::Bytes(b)) => a == b,
                        (
                            Value::Record {
                                name: a,
                                fields: fields_a,
                            },
                            Value::Record {
                                name: b,
                                fields: fields_b,
                            },
                        ) => a == b && fields_a == fields_b,
                        (
                            Value::Tensor {
                                shape: a,
                                data: data_a,
                            },
                            Value::Tensor {
                                shape: b,
                                data: data_b,
                            },
                        ) => a == b && data_a == data_b,
                        (Value::Unit, Value::Unit) => true,
                        _ => {
                            return Err(runtime_error(
                                "R0002",
                                format!(
                                    "cannot compare `{}` with `{}`",
                                    lhs.type_name(),
                                    rhs.type_name()
                                ),
                            ))
                        }
                    };
                    let result = if matches!(op, Op::Eq) { equal } else { !equal };
                    self.stack.push(Value::Bool(result));
                }
                Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    let ordering = match (&lhs, &rhs) {
                        (Value::Int(a), Value::Int(b)) => a.cmp(b),
                        (Value::Float(a), Value::Float(b)) => {
                            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
                        }
                        (Value::Bytes(a), Value::Bytes(b)) => a.as_slice().cmp(b.as_slice()),
                        _ => {
                            return Err(runtime_error(
                                "R0002",
                                format!(
                                    "cannot order `{}` with `{}`",
                                    lhs.type_name(),
                                    rhs.type_name()
                                ),
                            ))
                        }
                    };
                    use std::cmp::Ordering::*;
                    let result = match op {
                        Op::Lt => ordering == Less,
                        Op::Le => ordering != Greater,
                        Op::Gt => ordering == Greater,
                        Op::Ge => ordering != Less,
                        _ => unreachable!(),
                    };
                    self.stack.push(Value::Bool(result));
                }
                Op::And | Op::Or => {
                    let rhs = self.pop_bool("logical operation")?;
                    let lhs = self.pop_bool("logical operation")?;
                    let result = if matches!(op, Op::And) {
                        lhs && rhs
                    } else {
                        lhs || rhs
                    };
                    self.stack.push(Value::Bool(result));
                }
                Op::Jump(target) => {
                    self.frames.last_mut().unwrap().ip = target;
                    continue;
                }
                Op::JumpIfFalse(target) => {
                    let condition = self.pop_bool("`if` condition")?;
                    if !condition {
                        self.frames.last_mut().unwrap().ip = target;
                        continue;
                    }
                }
                Op::Call { name, argc } => {
                    let call_base =
                        self.stack.len().checked_sub(argc as usize).ok_or_else(|| {
                            runtime_error("R0001", "not enough arguments on the stack for a call")
                        })?;
                    if let Some(function) = self.program.functions.get(&name).cloned() {
                        self.stack.resize(
                            call_base.saturating_add(function.slots as usize),
                            Value::Unit,
                        );
                        self.frames.last_mut().unwrap().ip = next_ip;
                        self.frames.push(Frame {
                            name,
                            base: call_base,
                            ip: 0,
                        });
                        continue;
                    }
                    let args = self.pop_args(argc)?;
                    let result = self.builtin(&name, &args, ip)?;
                    self.stack.push(result);
                }
                Op::Ret => {
                    let value = self.pop()?;
                    self.stack.truncate(base);
                    self.stack.push(value);
                    self.frames.pop();
                    if self.frames.is_empty() {
                        return Ok(self.stack.pop().unwrap_or(Value::Unit));
                    }
                    continue;
                }
                Op::Trace(message) => self.emit_trace("trace", &message),
                Op::Assert { message } => {
                    if !self.pop_bool("assert condition")? {
                        return Err(runtime_error("R0009", message));
                    }
                }
                Op::Check { message } => {
                    if !self.pop_bool("check condition")? {
                        self.emit_trace("check_failed", &message);
                    }
                }
                Op::MakeRecord { name, fields } => {
                    let values = self.pop_args(fields.len() as u16)?;
                    let fields = fields.iter().cloned().zip(values).collect();
                    self.stack.push(Value::Record {
                        name: name.clone(),
                        fields,
                    });
                }
                Op::GetField(name) => {
                    let value = self.pop()?;
                    let fields = match value {
                        Value::Record { fields, .. } => fields,
                        other => return Err(self.operand_error("field access", &other)),
                    };
                    let field = fields
                        .into_iter()
                        .find(|(field_name, _)| field_name == &name)
                        .map(|(_, value)| value)
                        .ok_or_else(|| {
                            runtime_error("R0012", format!("record has no field `{}`", name))
                        })?;
                    self.stack.push(field);
                }
                Op::CallExtern {
                    lib,
                    symbol,
                    args: arg_tys,
                    ret,
                } => {
                    if !self.options.allow_ffi {
                        return Err(runtime_error(
                            "R0103",
                            format!("FFI call to `{symbol}` is disabled; run with FFI enabled"),
                        ));
                    }
                    if !ffi_lib_allowed(&lib, &self.options.ffi_allowed_libs) {
                        return Err(runtime_error(
                            "R0103",
                            format!(
                                "FFI library `{lib}` is not allowed; pass --allow-ffi-lib <path>"
                            ),
                        ));
                    }
                    let mut args = self.pop_args(arg_tys.len() as u16)?;
                    let result = call_extern(&lib, &symbol, &arg_tys, &ret, &mut args)?;
                    if self.options.trace || self.options.trace_jsonl {
                        self.emit_trace(
                            "ffi_call",
                            &format_interop_call(&format!("{lib}:{symbol}"), &args, &result),
                        );
                    }
                    self.stack.push(result);
                }
                Op::CallPy {
                    module,
                    symbol,
                    args: arg_tys,
                    ret,
                } => {
                    if !self.options.allow_py {
                        return Err(runtime_error(
                            "R0103",
                            format!(
                                "Python call `{module}.{symbol}` is disabled; run with Python enabled"
                            ),
                        ));
                    }
                    if !py_module_allowed(&module, &self.options.py_allowed_modules) {
                        return Err(runtime_error(
                            "R0103",
                            format!(
                                "Python module `{module}` is not allowed; pass --allow-py-module <name>"
                            ),
                        ));
                    }
                    let args = self.pop_args(arg_tys.len() as u16)?;
                    let result = self.call_py(&module, &symbol, &arg_tys, &ret, &args)?;
                    if self.options.trace || self.options.trace_jsonl {
                        self.emit_trace(
                            "py_call",
                            &format_interop_call(&format!("{module}.{symbol}"), &args, &result),
                        );
                    }
                    self.stack.push(result);
                }
                Op::TensorFill { dims } => {
                    let value = self.pop()?;
                    let fill = match &value {
                        Value::Float(fill) => *fill,
                        other => return Err(self.operand_error("tensor fill", other)),
                    };
                    let count = product(&dims)?;
                    self.stack.push(Value::Tensor {
                        shape: dims,
                        data: vec![fill; count],
                    });
                }
                Op::TensorNew { dims } => {
                    let count = product(&dims)?;
                    let mut data = Vec::with_capacity(count);
                    for _ in 0..count {
                        match self.pop()? {
                            Value::Float(value) => data.push(value),
                            other => return Err(self.operand_error("tensor element", &other)),
                        }
                    }
                    data.reverse();
                    self.stack.push(Value::Tensor { shape: dims, data });
                }
                Op::TensorAdd => {
                    let (rhs_shape, rhs_data) = self.pop_tensor("tensor_add")?;
                    let (lhs_shape, lhs_data) = self.pop_tensor("tensor_add")?;
                    if lhs_shape != rhs_shape {
                        return Err(runtime_error("R0006", "tensor shapes do not match"));
                    }
                    let data = lhs_data.iter().zip(&rhs_data).map(|(a, b)| a + b).collect();
                    self.stack.push(Value::Tensor {
                        shape: lhs_shape,
                        data,
                    });
                }
                Op::TensorSum => {
                    let (_, data) = self.pop_tensor("tensor_sum")?;
                    let sum = data.iter().sum();
                    self.stack.push(Value::Float(sum));
                }
                Op::TensorShape => {
                    let (shape, _) = self.pop_tensor("tensor_shape")?;
                    self.stack.push(Value::Str(format!("{:?}", shape)));
                }
                Op::Index => {
                    let idx = self.pop()?;
                    let value = self.pop()?;
                    let Value::Int(index) = idx else {
                        return Err(runtime_error("R0002", "index must be int"));
                    };
                    let Value::Bytes(bytes) = value else {
                        return Err(runtime_error("R0002", "indexing requires bytes"));
                    };
                    let len = bytes.len() as i64;
                    if index < 0 || index >= len {
                        return Err(runtime_error("R0016", "index out of bounds"));
                    }
                    self.stack.push(Value::Int(bytes[index as usize] as i64));
                }
                Op::Slice => {
                    let end_val = self.pop()?;
                    let start_val = self.pop()?;
                    let value = self.pop()?;
                    let Value::Int(end) = end_val else {
                        return Err(runtime_error("R0002", "slice end must be int"));
                    };
                    let Value::Int(start) = start_val else {
                        return Err(runtime_error("R0002", "slice start must be int"));
                    };
                    let Value::Bytes(bytes) = value else {
                        return Err(runtime_error("R0002", "slicing requires bytes"));
                    };
                    let len = bytes.len() as i64;
                    let start_idx = if start < 0 {
                        0
                    } else if start > len {
                        len
                    } else {
                        start
                    } as usize;
                    let end_idx = if end < 0 {
                        0
                    } else if end > len {
                        len
                    } else {
                        end
                    } as usize;
                    if start_idx > end_idx {
                        self.stack.push(Value::Bytes(Vec::new()));
                    } else {
                        self.stack
                            .push(Value::Bytes(bytes[start_idx..end_idx].to_vec()));
                    }
                }
            }
            self.frames.last_mut().unwrap().ip = next_ip;
        }
    }

    fn pop(&mut self) -> Result<Value, Diagnostic> {
        self.stack
            .pop()
            .ok_or_else(|| runtime_error("R0001", "stack underflow in Fi VM"))
    }

    fn pop_args(&mut self, argc: u16) -> Result<Vec<Value>, Diagnostic> {
        let mut args = Vec::with_capacity(argc as usize);
        for _ in 0..argc {
            args.push(self.pop()?);
        }
        args.reverse();
        Ok(args)
    }

    fn pop_bool(&mut self, what: &str) -> Result<bool, Diagnostic> {
        match self.pop()? {
            Value::Bool(value) => Ok(value),
            other => Err(self.operand_error(what, &other)),
        }
    }

    fn pop_tensor(&mut self, what: &str) -> Result<(Vec<usize>, Vec<f64>), Diagnostic> {
        match self.pop()? {
            Value::Tensor { shape, data } => Ok((shape, data)),
            other => Err(self.operand_error(what, &other)),
        }
    }

    fn operand_error(&self, what: &str, value: &Value) -> Diagnostic {
        runtime_error(
            "R0002",
            format!("invalid operand for {}: `{}`", what, value.type_name()),
        )
    }

    fn numeric_op(&mut self, symbol: &str) -> Result<(), Diagnostic> {
        let rhs = self.pop()?;
        let lhs = self.pop()?;
        match (lhs, rhs) {
            (Value::Str(mut a), Value::Str(b)) if symbol == "+" => {
                a.push_str(&b);
                self.stack.push(Value::Str(a));
            }
            (Value::Bytes(mut a), Value::Bytes(b)) if symbol == "+" => {
                a.extend_from_slice(&b);
                self.stack.push(Value::Bytes(a));
            }
            (Value::Int(a), Value::Int(b)) => {
                if (symbol == "/" || symbol == "%") && b == 0 {
                    return Err(runtime_error("R0005", "division by zero"));
                }
                let result = match symbol {
                    "+" => a.wrapping_add(b),
                    "-" => a.wrapping_sub(b),
                    "*" => a.wrapping_mul(b),
                    "/" => a
                        .checked_div(b)
                        .ok_or_else(|| runtime_error("R0014", "integer division overflow"))?,
                    "%" => a
                        .checked_rem(b)
                        .ok_or_else(|| runtime_error("R0014", "integer remainder overflow"))?,
                    _ => unreachable!(),
                };
                self.stack.push(Value::Int(result));
            }
            (Value::Float(a), Value::Float(b)) => {
                if (symbol == "/" || symbol == "%") && b == 0.0 {
                    return Err(runtime_error("R0005", "division by zero"));
                }
                let result = match symbol {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    "%" => a % b,
                    _ => unreachable!(),
                };
                self.stack.push(Value::Float(result));
            }
            (lhs, rhs) => {
                return Err(runtime_error(
                    "R0002",
                    format!(
                        "cannot use `{}` with `{}` and `{}`",
                        symbol,
                        lhs.type_name(),
                        rhs.type_name()
                    ),
                ))
            }
        }
        Ok(())
    }

    fn emit_trace(&self, kind: &str, message: &str) {
        if self.options.trace_jsonl {
            println!("{}", format_trace_event(self.steps, kind, message));
        } else if self.options.trace {
            println!("[trace] {}", message);
        }
    }

    fn emit_stream(&self, label: &str, response: &str) {
        if !self.options.stream {
            return;
        }
        if self.options.trace_jsonl {
            println!("{}", format_trace_event(self.steps, "stream_start", label));
            for chunk in stream_chunks(response) {
                println!("{}", format_trace_event(self.steps, "stream_chunk", &chunk));
            }
            println!("{}", format_trace_event(self.steps, "stream_end", label));
            return;
        }
        for chunk in stream_chunks(response) {
            println!("[stream] {}", chunk);
        }
    }

    fn builtin(&mut self, name: &str, args: &[Value], ip: usize) -> Result<Value, Diagnostic> {
        match name {
            "print" => {
                expect_arity(name, args, 1)?;
                println!("{}", display_value(&args[0]));
                Ok(Value::Unit)
            }
            "emit" => {
                expect_arity(name, args, 1)?;
                let Value::Str(message) = &args[0] else {
                    return Err(runtime_error("R0002", "`emit` expects a string"));
                };
                println!("[agent] {}", message);
                self.emit_trace("agent_emit", message);
                Ok(Value::Unit)
            }
            "ask" => {
                if args.is_empty() {
                    return Err(runtime_error("R0004", "`ask` expects a prompt"));
                }
                let Value::Str(prompt) = &args[0] else {
                    return Err(runtime_error("R0002", "`ask` expects a string prompt"));
                };
                let mut choices: Vec<String> = Vec::new();
                let mut max_tokens: Option<usize> = None;
                let mut stop_at: Option<String> = None;
                let mut regex_pattern: Option<String> = None;
                let mut decoder: Option<(String, usize)> = None;
                for arg in &args[1..] {
                    let Value::Str(encoded) = arg else {
                        return Err(runtime_error("R0002", "ask constraint is not valid"));
                    };
                    let mut parts = encoded.splitn(3, '\u{1f}');
                    match parts.next() {
                        Some("choices") => {
                            let values = parts.next().unwrap_or_default();
                            choices = values
                                .split('\u{1e}')
                                .filter(|value| !value.is_empty())
                                .map(str::to_string)
                                .collect();
                        }
                        Some("max_tokens") => {
                            let limit = parts
                                .next()
                                .and_then(|value| value.parse::<usize>().ok())
                                .ok_or_else(|| {
                                    runtime_error("R0010", "invalid `max_tokens` constraint")
                                })?;
                            if limit == 0 {
                                return Err(runtime_error(
                                    "R0010",
                                    "`max_tokens` must be greater than zero",
                                ));
                            }
                            max_tokens = Some(limit);
                        }
                        Some("stop_at") => {
                            stop_at = Some(parts.next().unwrap_or_default().to_string());
                        }
                        Some("regex") => {
                            let pattern = parts.next().unwrap_or_default();
                            parse_regex(pattern).map_err(|error| {
                                runtime_error("R0010", format!("invalid `regex`: {}", error))
                            })?;
                            regex_pattern = Some(pattern.to_string());
                        }
                        Some("decoder") => {
                            let mode = parts.next().unwrap_or_default();
                            let width = parts.next().and_then(|value| value.parse::<usize>().ok());
                            let Some(width) = width else {
                                return Err(runtime_error("R0010", "invalid `decoder` constraint"));
                            };
                            if !matches!(mode, "greedy" | "beam" | "sample") {
                                return Err(runtime_error(
                                    "R0010",
                                    "decoder mode must be greedy, beam, or sample",
                                ));
                            }
                            if width == 0 {
                                return Err(runtime_error(
                                    "R0010",
                                    "decoder width must be greater than zero",
                                ));
                            }
                            decoder = Some((mode.to_string(), width));
                        }
                        _ => {
                            return Err(runtime_error("R0010", "unknown ask constraint"));
                        }
                    }
                }
                let mut candidates = choices.clone();
                if let Some((mode, width)) = &decoder {
                    if mode == "greedy" {
                        candidates.truncate(1);
                    } else {
                        let limit = (*width).min(candidates.len());
                        candidates.truncate(limit);
                    }
                }
                let mut response = deterministic_ask(self.options.seed, prompt, &candidates);
                if let Some(phrase) = &stop_at {
                    if !phrase.is_empty() {
                        if let Some(index) = response.find(phrase) {
                            response.truncate(index);
                        }
                    }
                }
                if let Some(limit) = max_tokens {
                    let count = response.split_whitespace().count();
                    if count > limit {
                        return Err(runtime_error(
                            "R0010",
                            format!(
                                "`max_tokens` constraint failed: {} token(s) exceed {}",
                                count, limit
                            ),
                        ));
                    }
                }
                if !choices.is_empty() && !choices.contains(&response) {
                    return Err(runtime_error(
                        "R0010",
                        "`choices` constraint failed: response is not an allowed choice",
                    ));
                }
                if let Some(pattern) = &regex_pattern {
                    let matches = regex_matches(pattern, &response).map_err(|error| {
                        runtime_error("R0010", format!("invalid `regex`: {}", error))
                    })?;
                    if !matches {
                        return Err(runtime_error(
                            "R0010",
                            format!(
                                "`regex` constraint failed: `{}` does not match /{}/",
                                response, pattern
                            ),
                        ));
                    }
                }
                let mut trace_message = format!("{} -> {}", prompt, response);
                if let Some(pattern) = &regex_pattern {
                    trace_message.push_str(&format!(" regex={}", pattern));
                }
                if let Some((mode, width)) = &decoder {
                    trace_message.push_str(&format!(" decoder={}:{}", mode, width));
                }
                self.emit_stream(prompt, &response);
                self.emit_trace("ask", &trace_message);
                Ok(Value::Str(response))
            }
            "ask_as" => {
                expect_arity(name, args, 2)?;
                let Value::Str(prompt) = &args[0] else {
                    return Err(runtime_error("R0002", "`ask_as` expects a string prompt"));
                };
                let Value::Str(encoded) = &args[1] else {
                    return Err(runtime_error("R0002", "`ask_as` expects a schema"));
                };
                let (record_name, fields) = parse_schema(encoded)?;
                let mut values = Vec::with_capacity(fields.len());
                for (field_name, field_type) in fields {
                    let value = match field_type.as_str() {
                        "int" => Value::Int(if self.options.seed == 0 {
                            0
                        } else {
                            (stable_hash(self.options.seed, &format!("{}:{}", prompt, field_name))
                                % 100) as i64
                        }),
                        "float" => Value::Float(if self.options.seed == 0 {
                            0.0
                        } else {
                            (stable_hash(self.options.seed, &format!("{}:{}", prompt, field_name))
                                % 1000) as f64
                                / 1000.0
                        }),
                        "bool" => {
                            if self.options.seed == 0 {
                                Value::Bool(false)
                            } else {
                                Value::Bool(
                                    stable_hash(
                                        self.options.seed,
                                        &format!("{}:{}", prompt, field_name),
                                    ) % 2
                                        == 0,
                                )
                            }
                        }
                        "str" => Value::Str(if self.options.seed == 0 {
                            field_name.clone()
                        } else {
                            format!(
                                "{}:{}",
                                field_name,
                                stable_hash(
                                    self.options.seed,
                                    &format!("{}:{}", prompt, field_name)
                                ) % 1000
                            )
                        }),
                        _ => {
                            return Err(runtime_error(
                                "R0012",
                                format!("unsupported field type `{}`", field_type),
                            ))
                        }
                    };
                    values.push((field_name, value));
                }
                let record = Value::Record {
                    name: record_name,
                    fields: values,
                };
                self.emit_trace("ask", &format!("{} -> {}", prompt, display_value(&record)));
                Ok(record)
            }
            "ask_tool" => {
                expect_arity(name, args, 2)?;
                let Value::Str(prompt) = &args[0] else {
                    return Err(runtime_error("R0002", "`ask_tool` expects a string prompt"));
                };
                let Value::Str(encoded) = &args[1] else {
                    return Err(runtime_error("R0002", "`ask_tool` expects a tool set"));
                };
                let tools = parse_toolset(encoded)?;
                let index = if self.options.seed == 0 {
                    0
                } else {
                    stable_hash(self.options.seed, prompt) as usize % tools.len()
                };
                let tool = &tools[index];
                let generated = generate_tool_args(self.options.seed, prompt, &tool.params)?;
                let arg_text = generated
                    .iter()
                    .zip(&tool.params)
                    .map(|(value, (param, _))| format!("{}: {}", param, display_value(value)))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.emit_trace("tool_call", &format!("{}({})", tool.name, arg_text));
                let tool_options = VmOptions {
                    trace: false,
                    trace_jsonl: false,
                    stream: false,
                    seed: self.options.seed,
                    allow_ffi: self.options.allow_ffi,
                    ffi_allowed_libs: self.options.ffi_allowed_libs.clone(),
                    allow_py: self.options.allow_py,
                    py_allowed_modules: self.options.py_allowed_modules.clone(),
                };
                let result = run_tool_frame(
                    self.program,
                    &tool_function_name(&tool.name),
                    &tool_options,
                    generated,
                )?;
                self.emit_trace(
                    "tool_result",
                    &format!("{} -> {}", tool.name, display_value(&result)),
                );
                Ok(result)
            }
            "choices" => {
                if args.is_empty() {
                    return Err(runtime_error(
                        "R0004",
                        "`choices` expects at least one value",
                    ));
                }
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    let Value::Str(value) = arg else {
                        return Err(runtime_error("R0002", "`choices` expects strings"));
                    };
                    values.push(value.clone());
                }
                Ok(Value::Str(format!(
                    "choices\u{1f}{}",
                    values.join("\u{1e}")
                )))
            }
            "max_tokens" => {
                expect_arity(name, args, 1)?;
                let Value::Int(limit) = args[0] else {
                    return Err(runtime_error("R0002", "`max_tokens` expects an integer"));
                };
                if limit <= 0 {
                    return Err(runtime_error(
                        "R0010",
                        "`max_tokens` must be greater than zero",
                    ));
                }
                Ok(Value::Str(format!("max_tokens\u{1f}{}", limit)))
            }
            "stop_at" => {
                expect_arity(name, args, 1)?;
                let Value::Str(phrase) = &args[0] else {
                    return Err(runtime_error("R0002", "`stop_at` expects a string"));
                };
                Ok(Value::Str(format!("stop_at\u{1f}{}", phrase)))
            }
            "regex" => {
                expect_arity(name, args, 1)?;
                let Value::Str(pattern) = &args[0] else {
                    return Err(runtime_error("R0002", "`regex` expects a string"));
                };
                parse_regex(pattern).map_err(|error| {
                    runtime_error("R0010", format!("invalid `regex`: {}", error))
                })?;
                Ok(Value::Str(format!("regex\u{1f}{}", pattern)))
            }
            "decoder" => {
                expect_arity(name, args, 2)?;
                let Value::Str(mode) = &args[0] else {
                    return Err(runtime_error("R0002", "`decoder` expects a string mode"));
                };
                let Value::Int(width) = args[1] else {
                    return Err(runtime_error("R0002", "`decoder` expects an integer width"));
                };
                if !matches!(mode.as_str(), "greedy" | "beam" | "sample") {
                    return Err(runtime_error(
                        "R0010",
                        "decoder mode must be greedy, beam, or sample",
                    ));
                }
                if width <= 0 {
                    return Err(runtime_error(
                        "R0010",
                        "decoder width must be greater than zero",
                    ));
                }
                Ok(Value::Str(format!("decoder\u{1f}{}\u{1f}{}", mode, width)))
            }
            "tensor_add" => {
                expect_arity(name, args, 2)?;
                let (Value::Tensor { shape: a, data: da }, Value::Tensor { shape: b, data: db }) =
                    (&args[0], &args[1])
                else {
                    return Err(runtime_error("R0002", "`tensor_add` expects two tensors"));
                };
                if a != b {
                    return Err(runtime_error("R0006", "tensor shapes do not match"));
                }
                Ok(Value::Tensor {
                    shape: a.clone(),
                    data: da.iter().zip(db).map(|(x, y)| x + y).collect(),
                })
            }
            "tensor_sum" => {
                expect_arity(name, args, 1)?;
                let Value::Tensor { data, .. } = &args[0] else {
                    return Err(runtime_error("R0002", "`tensor_sum` expects a tensor"));
                };
                Ok(Value::Float(data.iter().sum()))
            }
            "tensor_shape" => {
                expect_arity(name, args, 1)?;
                let Value::Tensor { shape, .. } = &args[0] else {
                    return Err(runtime_error("R0002", "`tensor_shape` expects a tensor"));
                };
                Ok(Value::Str(format!("{:?}", shape)))
            }
            "str_to_bytes" => {
                expect_arity(name, args, 1)?;
                let Value::Str(s) = &args[0] else {
                    return Err(runtime_error("R0002", "`str_to_bytes` expects a string"));
                };
                Ok(Value::Bytes(s.as_bytes().to_vec()))
            }
            "bytes_to_str" => {
                expect_arity(name, args, 1)?;
                let Value::Bytes(b) = &args[0] else {
                    return Err(runtime_error("R0002", "`bytes_to_str` expects bytes"));
                };
                match std::str::from_utf8(b) {
                    Ok(s) => Ok(Value::Str(s.to_string())),
                    Err(_) => Err(runtime_error(
                        "R0015",
                        "bytes_to_str: bytes are not valid UTF-8",
                    )),
                }
            }
            "bytes_len" => {
                expect_arity(name, args, 1)?;
                let Value::Bytes(b) = &args[0] else {
                    return Err(runtime_error("R0002", "`bytes_len` expects bytes"));
                };
                Ok(Value::Int(b.len() as i64))
            }
            _ => Err(runtime_error(
                "R0003",
                format!("unknown function `{}` at instruction {}", name, ip),
            )),
        }
    }
}

fn expect_arity(name: &str, args: &[Value], expected: usize) -> Result<(), Diagnostic> {
    if args.len() == expected {
        Ok(())
    } else {
        Err(runtime_error(
            "R0004",
            format!(
                "builtin `{}` expected {} argument(s), found {}",
                name,
                expected,
                args.len()
            ),
        ))
    }
}

#[derive(Clone, Debug)]
struct ToolSpec {
    name: String,
    params: Vec<(String, String)>,
}

fn parse_toolset(encoded: &str) -> Result<Vec<ToolSpec>, Diagnostic> {
    let mut parts = encoded.splitn(2, '\u{1f}');
    if parts.next() != Some("tools") {
        return Err(runtime_error("R0013", "invalid tool set"));
    }
    let body = parts.next().unwrap_or_default();
    let mut tools = Vec::new();
    for entry in body.split('\u{1e}').filter(|entry| !entry.is_empty()) {
        let mut pieces = entry.splitn(3, '\u{1f}');
        let name = pieces.next().unwrap_or_default();
        let _ret = pieces.next().unwrap_or_default();
        let params_text = pieces.next().unwrap_or_default();
        if name.is_empty() || name == "?" {
            return Err(runtime_error("R0013", "tool set names an unknown tool"));
        }
        let mut params = Vec::new();
        for pair in params_text.split(',').filter(|pair| !pair.is_empty()) {
            let mut kv = pair.splitn(2, ':');
            let param = kv.next().unwrap_or_default();
            let ty = kv.next().unwrap_or_default();
            if param.is_empty() || ty.is_empty() || ty == "?" {
                return Err(runtime_error("R0013", "tool set has an invalid parameter"));
            }
            params.push((param.to_string(), ty.to_string()));
        }
        tools.push(ToolSpec {
            name: name.to_string(),
            params,
        });
    }
    if tools.is_empty() {
        return Err(runtime_error("R0013", "tool set has no tools"));
    }
    Ok(tools)
}

fn generate_tool_args(
    seed: u64,
    prompt: &str,
    params: &[(String, String)],
) -> Result<Vec<Value>, Diagnostic> {
    let mut values = Vec::with_capacity(params.len());
    for (param, ty) in params {
        let key = format!("{}:{}", prompt, param);
        let value = match ty.as_str() {
            "int" => Value::Int(if seed == 0 {
                0
            } else {
                (stable_hash(seed, &key) % 100) as i64
            }),
            "float" => Value::Float(if seed == 0 {
                0.0
            } else {
                (stable_hash(seed, &key) % 1000) as f64 / 1000.0
            }),
            "bool" => Value::Bool(if seed == 0 {
                false
            } else {
                stable_hash(seed, &key) % 2 == 0
            }),
            "str" => Value::Str(if seed == 0 {
                param.clone()
            } else {
                format!("{}:{}", param, stable_hash(seed, &key) % 1000)
            }),
            other => {
                return Err(runtime_error(
                    "R0013",
                    format!("unsupported tool parameter type `{}`", other),
                ))
            }
        };
        values.push(value);
    }
    Ok(values)
}

fn parse_schema(encoded: &str) -> Result<(String, Vec<(String, String)>), Diagnostic> {
    let mut parts = encoded.splitn(2, '\u{1f}');
    let name = parts.next().unwrap_or_default();
    let spec = parts.next().unwrap_or_default();
    if name.is_empty() {
        return Err(runtime_error("R0012", "invalid schema"));
    }
    let mut fields = Vec::new();
    for entry in spec.split('\u{1e}').filter(|entry| !entry.is_empty()) {
        let mut pair = entry.splitn(2, '=');
        let field = pair.next().unwrap_or_default();
        let ty = pair.next().unwrap_or_default();
        if field.is_empty() || ty.is_empty() {
            return Err(runtime_error("R0012", "invalid schema field"));
        }
        fields.push((field.to_string(), ty.to_string()));
    }
    if fields.is_empty() {
        return Err(runtime_error("R0012", "schema has no fields"));
    }
    Ok((name.to_string(), fields))
}

fn product(dims: &[usize]) -> Result<usize, Diagnostic> {
    dims.iter()
        .try_fold(1usize, |acc, dim| acc.checked_mul(*dim))
        .ok_or_else(|| runtime_error("R0002", "tensor is too large"))
}

fn format_interop_call(target: &str, args: &[Value], result: &Value) -> String {
    let rendered = args
        .iter()
        .map(display_value)
        .collect::<Vec<_>>()
        .join(", ");
    format!("{target}({rendered}) -> {}", display_value(result))
}

fn display_value(value: &Value) -> String {
    match value {
        Value::Int(v) => v.to_string(),
        Value::Float(v) => {
            if v.fract() == 0.0 {
                format!("{:.1}", v)
            } else {
                v.to_string()
            }
        }
        Value::Bool(v) => v.to_string(),
        Value::Str(v) => v.clone(),
        Value::Bytes(v) => format!(
            "bytes[{}]{{{}}}",
            v.len(),
            v.iter()
                .map(|byte| format!("{:02x}", byte))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Value::Unit => "()".to_string(),
        Value::Tensor { shape, data } => format!("tensor{:?}{:?}", shape, data),
        Value::Record { name, fields } => {
            let values = fields
                .iter()
                .map(|(field, value)| format!("{}: {}", field, display_value(value)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} {{ {} }}", name, values)
        }
    }
}

pub fn stream_chunks(response: &str) -> Vec<String> {
    response.split_whitespace().map(str::to_string).collect()
}

pub fn format_trace_event(step: usize, kind: &str, message: &str) -> String {
    format!(
        "{{\"step\":{},\"kind\":\"{}\",\"message\":\"{}\"}}",
        step,
        json_escape(kind),
        json_escape(message)
    )
}

pub fn deterministic_ask(seed: u64, prompt: &str, choices: &[String]) -> String {
    if let Some(first) = choices.first() {
        if seed == 0 {
            first.clone()
        } else {
            let index = stable_hash(seed, prompt) as usize % choices.len();
            choices[index].clone()
        }
    } else if seed == 0 {
        format!("[deterministic response to: {}]", prompt)
    } else {
        format!("[deterministic response seed {} to: {}]", seed, prompt)
    }
}

fn json_escape(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            other if other.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", other as u32));
            }
            other => escaped.push(other),
        }
    }
    escaped
}

fn stable_hash(seed: u64, value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64 ^ seed;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3u64);
    }
    hash
}

#[derive(Clone)]
enum RegexAtom {
    Literal(char),
    Any,
    Class(Vec<char>, bool),
}

impl RegexAtom {
    fn matches(&self, ch: char) -> bool {
        match self {
            RegexAtom::Literal(expected) => *expected == ch,
            RegexAtom::Any => true,
            RegexAtom::Class(chars, negated) => chars.contains(&ch) != *negated,
        }
    }
}

struct RegexPiece {
    atom: RegexAtom,
    min: usize,
    max: Option<usize>,
}

struct RegexPattern {
    pieces: Vec<RegexPiece>,
    start: bool,
    end: bool,
}

fn parse_regex(pattern: &str) -> Result<RegexPattern, String> {
    let chars: Vec<char> = pattern.chars().collect();
    if chars.is_empty() {
        return Err("empty pattern".to_string());
    }
    let mut index = 0;
    let start = chars.first() == Some(&'^');
    if start {
        index += 1;
    }
    let mut pieces = Vec::new();
    while index < chars.len() {
        if chars[index] == '$' && index + 1 == chars.len() {
            break;
        }
        let atom = match chars[index] {
            '[' => {
                index += 1;
                let negated = chars.get(index) == Some(&'^');
                if negated {
                    index += 1;
                }
                let mut set = Vec::new();
                while index < chars.len() && chars[index] != ']' {
                    if index + 2 < chars.len() && chars[index + 1] == '-' && chars[index + 2] != ']'
                    {
                        let from = chars[index] as u32;
                        let to = chars[index + 2] as u32;
                        if from > to {
                            return Err("invalid character range".to_string());
                        }
                        for value in from..=to {
                            match char::from_u32(value) {
                                Some(ch) => set.push(ch),
                                None => return Err("invalid character range".to_string()),
                            }
                        }
                        index += 3;
                    } else {
                        set.push(chars[index]);
                        index += 1;
                    }
                }
                if index >= chars.len() {
                    return Err("unterminated character class".to_string());
                }
                index += 1;
                RegexAtom::Class(set, negated)
            }
            '\\' => {
                index += 1;
                let Some(ch) = chars.get(index) else {
                    return Err("trailing escape".to_string());
                };
                index += 1;
                RegexAtom::Literal(*ch)
            }
            '.' => {
                index += 1;
                RegexAtom::Any
            }
            '+' | '*' | '?' => return Err("unexpected quantifier".to_string()),
            other => {
                index += 1;
                RegexAtom::Literal(other)
            }
        };
        let (min, max) = match chars.get(index) {
            Some('+') => {
                index += 1;
                (1, None)
            }
            Some('*') => {
                index += 1;
                (0, None)
            }
            Some('?') => {
                index += 1;
                (0, Some(1))
            }
            _ => (1, Some(1)),
        };
        if pieces.len() >= 64 {
            return Err("pattern is too complex".to_string());
        }
        pieces.push(RegexPiece { atom, min, max });
    }
    let end = if index < chars.len() && chars[index] == '$' && index + 1 == chars.len() {
        true
    } else if index < chars.len() {
        return Err("unsupported pattern syntax".to_string());
    } else {
        false
    };
    if pieces.is_empty() {
        return Err("empty pattern".to_string());
    }
    Ok(RegexPattern { pieces, start, end })
}

fn regex_matches(pattern: &str, text: &str) -> Result<bool, String> {
    let parsed = parse_regex(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    if chars.len() > 4096 {
        return Ok(false);
    }
    let starts: Vec<usize> = if parsed.start {
        vec![0]
    } else {
        (0..=chars.len()).collect()
    };
    for start in starts {
        for end in match_regex_ends(&parsed.pieces, 0, &chars, start) {
            if !parsed.end || end == chars.len() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn match_regex_ends(
    pieces: &[RegexPiece],
    index: usize,
    text: &[char],
    position: usize,
) -> Vec<usize> {
    if index == pieces.len() {
        return vec![position];
    }
    let piece = &pieces[index];
    let available = text.len() - position;
    let maximum = piece.max.unwrap_or(available).min(available);
    if maximum < piece.min {
        return Vec::new();
    }
    let mut results = Vec::new();
    for count in (piece.min..=maximum).rev() {
        let mut positions = vec![position];
        for _ in 0..count {
            let mut next = Vec::new();
            for current in positions {
                if let Some(ch) = text.get(current) {
                    if piece.atom.matches(*ch) {
                        next.push(current + 1);
                    }
                }
            }
            positions = next;
            if positions.is_empty() {
                break;
            }
        }
        if positions.is_empty() {
            continue;
        }
        for end in positions {
            results.extend(match_regex_ends(pieces, index + 1, text, end));
        }
    }
    results
}

fn ffi_lib_allowed(lib: &str, allowed: &[String]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let lib_path = std::path::Path::new(lib);
    let lib_name = lib_path.file_name().and_then(|s| s.to_str()).unwrap_or(lib);
    let lib_canon = std::fs::canonicalize(lib_path).ok();
    allowed.iter().any(|a| {
        let a_path = std::path::Path::new(a);
        let a_name = a_path.file_name().and_then(|s| s.to_str()).unwrap_or(a);
        if a == lib || a_name == lib_name {
            return true;
        }
        let a_canon = std::fs::canonicalize(a_path).ok();
        match (&lib_canon, &a_canon) {
            (Some(lc), Some(ac)) => lc == ac,
            _ => a_path.is_absolute() && a_path == lib_path,
        }
    })
}

fn py_module_allowed(module: &str, allowed: &[String]) -> bool {
    allowed.is_empty()
        || allowed.iter().any(|a| {
            module == a
                || module
                    .strip_prefix(a)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
}

fn runtime_error(code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, message)
}

fn call_extern(
    lib: &str,
    symbol: &str,
    arg_tys: &[fi_ir::ExternType],
    ret: &fi_ir::ExternType,
    args: &mut [Value],
) -> Result<Value, Diagnostic> {
    #[cfg(unix)]
    {
        call_extern_unix(lib, symbol, arg_tys, ret, args)
    }
    #[cfg(not(unix))]
    {
        let _ = (lib, symbol, arg_tys, ret, args);
        Err(runtime_error(
            "R0101",
            "extern C ABI not supported on this platform",
        ))
    }
}

const PY_FRAME_LIMIT: usize = 64 * 1024 * 1024;

struct PyWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl PyWorker {
    fn spawn() -> Result<Self, Diagnostic> {
        let mut last_error = None;
        for candidate in ["python3", "python"] {
            match Command::new(candidate)
                .arg("-u")
                .arg("-c")
                .arg(PY_WORKER_SCRIPT)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
            {
                Ok(mut child) => {
                    let Some(stdin) = child.stdin.take() else {
                        return Err(runtime_error("R0101", "cannot capture Python stdin"));
                    };
                    let Some(stdout) = child.stdout.take() else {
                        return Err(runtime_error("R0101", "cannot capture Python stdout"));
                    };
                    return Ok(Self {
                        child,
                        stdin,
                        stdout: BufReader::new(stdout),
                    });
                }
                Err(error) => last_error = Some(error.to_string()),
            }
        }
        Err(runtime_error(
            "R0101",
            format!(
                "cannot start Python: {}",
                last_error.unwrap_or_else(|| "python3/python not found".to_string())
            ),
        ))
    }

    fn call(
        &mut self,
        module: &str,
        symbol: &str,
        arg_tys: &[fi_ir::PyType],
        ret: &fi_ir::PyType,
        args: &[Value],
    ) -> Result<Value, Diagnostic> {
        if arg_tys.len() != args.len() {
            return Err(runtime_error("R0102", "Python arg count mismatch"));
        }
        let mut request = Vec::new();
        push_bytes(&mut request, module.as_bytes());
        push_bytes(&mut request, symbol.as_bytes());
        request.push(py_code(ret));
        request.extend((args.len() as u16).to_be_bytes());
        for (value, ty) in args.iter().zip(arg_tys) {
            request.push(py_code(ty));
            let encoded = py_arg(value, ty)?;
            push_bytes(&mut request, &encoded);
        }
        self.stdin
            .write_all(&request)
            .and_then(|_| self.stdin.flush())
            .map_err(|error| {
                runtime_error("R0101", format!("cannot write to Python bridge: {error}"))
            })?;
        let mut size = [0u8; 4];
        self.stdout.read_exact(&mut size).map_err(|error| {
            runtime_error("R0101", format!("cannot read from Python bridge: {error}"))
        })?;
        let size = u32::from_be_bytes(size) as usize;
        if size == 0 || size > PY_FRAME_LIMIT {
            return Err(runtime_error(
                "R0101",
                format!("invalid Python bridge frame size {size}"),
            ));
        }
        let mut payload = vec![0u8; size];
        self.stdout.read_exact(&mut payload).map_err(|error| {
            runtime_error("R0101", format!("cannot read from Python bridge: {error}"))
        })?;
        match payload[0] {
            0 => decode_py_result(module, symbol, ret, &payload[1..]),
            1 => Err(runtime_error(
                "R0102",
                format!(
                    "Python error in `{module}.{symbol}`: {}",
                    String::from_utf8_lossy(&payload[1..])
                ),
            )),
            status => Err(runtime_error(
                "R0102",
                format!("Python bridge returned unexpected status {status}"),
            )),
        }
    }
}

impl Drop for PyWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn push_bytes(buffer: &mut Vec<u8>, bytes: &[u8]) {
    buffer.extend((bytes.len() as u32).to_be_bytes());
    buffer.extend(bytes);
}

fn decode_py_result(
    module: &str,
    symbol: &str,
    ret: &fi_ir::PyType,
    payload: &[u8],
) -> Result<Value, Diagnostic> {
    match ret {
        fi_ir::PyType::Int => String::from_utf8_lossy(payload)
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| {
                runtime_error(
                    "R0102",
                    format!("Python bridge returned invalid int for `{module}.{symbol}`"),
                )
            }),
        fi_ir::PyType::Float => String::from_utf8_lossy(payload)
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| {
                runtime_error(
                    "R0102",
                    format!("Python bridge returned invalid float for `{module}.{symbol}`"),
                )
            }),
        fi_ir::PyType::Bool => Ok(Value::Bool(payload == b"1")),
        fi_ir::PyType::Unit => Ok(Value::Unit),
        fi_ir::PyType::Str => String::from_utf8(payload.to_vec())
            .map(Value::Str)
            .map_err(|_| {
                runtime_error(
                    "R0102",
                    format!("Python bridge returned invalid UTF-8 for `{module}.{symbol}`"),
                )
            }),
        fi_ir::PyType::Bytes => Ok(Value::Bytes(payload.to_vec())),
    }
}

fn py_code(ty: &fi_ir::PyType) -> u8 {
    match ty {
        fi_ir::PyType::Int => 1,
        fi_ir::PyType::Float => 2,
        fi_ir::PyType::Bool => 3,
        fi_ir::PyType::Unit => 4,
        fi_ir::PyType::Str => 5,
        fi_ir::PyType::Bytes => 6,
    }
}

const PY_WORKER_SCRIPT: &str = r#"import sys, struct, importlib
inp = sys.stdin.buffer
out = sys.stdout.buffer
sys.stdout = sys.stderr

def read_exact(n):
    data = inp.read(n)
    if data is None or len(data) != n:
        raise EOFError()
    return data

def read_u16():
    return struct.unpack(">H", read_exact(2))[0]

def read_u32():
    return struct.unpack(">I", read_exact(4))[0]

def write_frame(payload):
    out.write(struct.pack(">I", len(payload)))
    out.write(payload)
    out.flush()

while True:
    try:
        module_len = read_u32()
    except EOFError:
        break
    try:
        module = read_exact(module_len).decode("utf-8")
        symbol = read_exact(read_u32()).decode("utf-8")
        ret = read_exact(1)[0]
        count = read_u16()
        args = []
        for _ in range(count):
            kind = read_exact(1)[0]
            data = read_exact(read_u32())
            if kind == 1:
                args.append(int(data.decode("utf-8")))
            elif kind == 2:
                args.append(float(data.decode("utf-8")))
            elif kind == 3:
                args.append(data == b"1")
            elif kind == 5:
                args.append(data.decode("utf-8"))
            elif kind == 6:
                args.append(bytes(data))
            else:
                raise ValueError("unsupported argument type")
        function = getattr(importlib.import_module(module), symbol)
        result = function(*args)
        if ret == 1:
            payload = str(int(result)).encode("utf-8")
        elif ret == 2:
            payload = repr(float(result)).encode("utf-8")
        elif ret == 3:
            payload = b"1" if result else b"0"
        elif ret == 4:
            payload = b""
        elif ret == 5:
            payload = str(result).encode("utf-8")
        elif ret == 6:
            if not isinstance(result, (bytes, bytearray, memoryview)):
                raise TypeError("Python function must return bytes")
            payload = bytes(result)
        else:
            raise ValueError("unsupported return type")
        write_frame(b"\x00" + payload)
    except BaseException as error:
        message = type(error).__name__ + ": " + str(error)
        write_frame(b"\x01" + message.encode("utf-8", "replace"))
"#;

fn py_arg(value: &Value, ty: &fi_ir::PyType) -> Result<Vec<u8>, Diagnostic> {
    match ty {
        fi_ir::PyType::Int => match value {
            Value::Int(value) => Ok(value.to_string().into_bytes()),
            Value::Bool(value) => Ok(vec![if *value { b'1' } else { b'0' }]),
            other => Err(runtime_error(
                "R0102",
                format!("Python expected int/bool, got {}", other.type_name()),
            )),
        },
        fi_ir::PyType::Float => match value {
            Value::Float(value) => Ok(value.to_string().into_bytes()),
            Value::Int(value) => Ok((*value as f64).to_string().into_bytes()),
            other => Err(runtime_error(
                "R0102",
                format!("Python expected float, got {}", other.type_name()),
            )),
        },
        fi_ir::PyType::Bool => match value {
            Value::Bool(value) => Ok(vec![if *value { b'1' } else { b'0' }]),
            Value::Int(value) => Ok(vec![if *value != 0 { b'1' } else { b'0' }]),
            other => Err(runtime_error(
                "R0102",
                format!("Python expected bool, got {}", other.type_name()),
            )),
        },
        fi_ir::PyType::Unit => Err(runtime_error(
            "R0102",
            "Python unit arguments are unsupported",
        )),
        fi_ir::PyType::Str => match value {
            Value::Str(value) => Ok(value.as_bytes().to_vec()),
            other => Err(runtime_error(
                "R0102",
                format!("Python expected str, got {}", other.type_name()),
            )),
        },
        fi_ir::PyType::Bytes => match value {
            Value::Bytes(value) => Ok(value.clone()),
            other => Err(runtime_error(
                "R0102",
                format!("Python expected bytes, got {}", other.type_name()),
            )),
        },
    }
}

#[cfg(unix)]
fn call_extern_unix(
    lib: &str,
    symbol: &str,
    arg_tys: &[fi_ir::ExternType],
    ret: &fi_ir::ExternType,
    args: &mut [Value],
) -> Result<Value, Diagnostic> {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_void};
    extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }
    const RTLD_NOW: c_int = 2;
    unsafe fn last_dlerror(fallback: &str) -> String {
        let p = dlerror();
        if p.is_null() {
            fallback.to_string()
        } else {
            std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
    let lib_c = CString::new(lib).map_err(|_| runtime_error("R0101", "invalid library path"))?;
    let sym_c = CString::new(symbol).map_err(|_| runtime_error("R0101", "invalid symbol name"))?;
    let handle = unsafe { dlopen(lib_c.as_ptr(), RTLD_NOW) };
    if handle.is_null() {
        return Err(runtime_error("R0101", unsafe {
            last_dlerror("dlopen failed")
        }));
    }
    let sym = unsafe { dlsym(handle, sym_c.as_ptr()) };
    if sym.is_null() {
        return Err(runtime_error("R0101", unsafe {
            last_dlerror("dlsym failed")
        }));
    }
    if arg_tys.len() != args.len() {
        return Err(runtime_error("R0102", "extern arg count mismatch"));
    }
    // Phase B MVP: support scalar signatures with 0-4 args: int/float/bool -> int/float/bool/unit
    macro_rules! as_i64 {
        ($v:expr) => {
            match &$v {
                Value::Int(x) => *x,
                Value::Bool(x) => {
                    if *x {
                        1
                    } else {
                        0
                    }
                }
                other => {
                    return Err(runtime_error(
                        "R0102",
                        format!("extern expected int/bool, got {}", other.type_name()),
                    ))
                }
            }
        };
    }
    macro_rules! as_f64 {
        ($v:expr) => {
            match &$v {
                Value::Float(x) => *x,
                Value::Int(x) => *x as f64,
                other => {
                    return Err(runtime_error(
                        "R0102",
                        format!("extern expected float, got {}", other.type_name()),
                    ))
                }
            }
        };
    }
    macro_rules! as_bool_i32 {
        ($v:expr) => {
            match &$v {
                Value::Bool(x) => {
                    if *x {
                        1i32
                    } else {
                        0i32
                    }
                }
                Value::Int(x) => {
                    if *x != 0 {
                        1i32
                    } else {
                        0i32
                    }
                }
                other => {
                    return Err(runtime_error(
                        "R0102",
                        format!("extern expected bool, got {}", other.type_name()),
                    ))
                }
            }
        };
    }
    fn sig_name(t: &fi_ir::ExternType) -> &'static str {
        match t {
            fi_ir::ExternType::Int => "int",
            fi_ir::ExternType::Float => "float",
            fi_ir::ExternType::Bool => "bool",
            fi_ir::ExternType::Unit => "unit",
        }
    }
    fn unsupported(arg_tys: &[fi_ir::ExternType], ret: &fi_ir::ExternType) -> Diagnostic {
        let args = arg_tys.iter().map(sig_name).collect::<Vec<_>>().join(", ");
        runtime_error(
            "R0102",
            format!(
                "unsupported extern signature: ({args}) -> {}",
                sig_name(ret)
            ),
        )
    }

    unsafe fn call0(
        sym: *mut std::ffi::c_void,
        ret: &fi_ir::ExternType,
    ) -> Result<Value, Diagnostic> {
        Ok(match ret {
            fi_ir::ExternType::Int => Value::Int(std::mem::transmute::<
                *mut std::ffi::c_void,
                extern "C" fn() -> i64,
            >(sym)()),
            fi_ir::ExternType::Float => Value::Float(std::mem::transmute::<
                *mut std::ffi::c_void,
                extern "C" fn() -> f64,
            >(sym)()),
            fi_ir::ExternType::Bool => Value::Bool(
                std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn() -> i32>(sym)() != 0,
            ),
            fi_ir::ExternType::Unit => {
                std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn()>(sym)();
                Value::Unit
            }
        })
    }

    macro_rules! ret_call {
        ($sym:expr, $ret:expr, [ $($aty:ty),* ], [ $($av:expr),* ]) => {{
            match $ret {
                fi_ir::ExternType::Int => Value::Int(
                    std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn($($aty),*) -> i64>($sym)($($av),*),
                ),
                fi_ir::ExternType::Float => Value::Float(
                    std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn($($aty),*) -> f64>($sym)($($av),*),
                ),
                fi_ir::ExternType::Bool => Value::Bool(
                    std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn($($aty),*) -> i32>($sym)($($av),*) != 0,
                ),
                fi_ir::ExternType::Unit => {
                    std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn($($aty),*)>($sym)($($av),*);
                    Value::Unit
                }
            }
        }};
    }

    unsafe fn call1(
        sym: *mut std::ffi::c_void,
        a: &fi_ir::ExternType,
        ret: &fi_ir::ExternType,
        args: &[Value],
    ) -> Result<Value, Diagnostic> {
        Ok(match a {
            fi_ir::ExternType::Int => ret_call!(sym, ret, [i64], [as_i64!(args[0])]),
            fi_ir::ExternType::Float => ret_call!(sym, ret, [f64], [as_f64!(args[0])]),
            fi_ir::ExternType::Bool => ret_call!(sym, ret, [i32], [as_bool_i32!(args[0])]),
            fi_ir::ExternType::Unit => {
                return Err(runtime_error(
                    "R0102",
                    "extern unit arguments are unsupported",
                ))
            }
        })
    }
    unsafe fn call2(
        sym: *mut std::ffi::c_void,
        a: &fi_ir::ExternType,
        b: &fi_ir::ExternType,
        ret: &fi_ir::ExternType,
        args: &[Value],
    ) -> Result<Value, Diagnostic> {
        macro_rules! bmatch {
            ($at:ty, $av:expr) => {
                match b {
                    fi_ir::ExternType::Int => {
                        ret_call!(sym, ret, [$at, i64], [$av, as_i64!(args[1])])
                    }
                    fi_ir::ExternType::Float => {
                        ret_call!(sym, ret, [$at, f64], [$av, as_f64!(args[1])])
                    }
                    fi_ir::ExternType::Bool => {
                        ret_call!(sym, ret, [$at, i32], [$av, as_bool_i32!(args[1])])
                    }
                    fi_ir::ExternType::Unit => {
                        return Err(runtime_error(
                            "R0102",
                            "extern unit arguments are unsupported",
                        ))
                    }
                }
            };
        }
        Ok(match a {
            fi_ir::ExternType::Int => bmatch!(i64, as_i64!(args[0])),
            fi_ir::ExternType::Float => bmatch!(f64, as_f64!(args[0])),
            fi_ir::ExternType::Bool => bmatch!(i32, as_bool_i32!(args[0])),
            fi_ir::ExternType::Unit => {
                return Err(runtime_error(
                    "R0102",
                    "extern unit arguments are unsupported",
                ))
            }
        })
    }
    unsafe fn call3(
        sym: *mut std::ffi::c_void,
        tys: &[fi_ir::ExternType],
        ret: &fi_ir::ExternType,
        args: &[Value],
    ) -> Result<Value, Diagnostic> {
        use fi_ir::ExternType as T;
        macro_rules! cm {
            ($at:ty, $av:expr, $bt:ty, $bv:expr) => {
                match &tys[2] {
                    T::Int => ret_call!(sym, ret, [$at, $bt, i64], [$av, $bv, as_i64!(args[2])]),
                    T::Float => {
                        ret_call!(sym, ret, [$at, $bt, f64], [$av, $bv, as_f64!(args[2])])
                    }
                    T::Bool => {
                        ret_call!(sym, ret, [$at, $bt, i32], [$av, $bv, as_bool_i32!(args[2])])
                    }
                    T::Unit => {
                        return Err(runtime_error(
                            "R0102",
                            "extern unit arguments are unsupported",
                        ))
                    }
                }
            };
        }
        macro_rules! bm {
            ($at:ty, $av:expr) => {
                match &tys[1] {
                    T::Int => cm!($at, $av, i64, as_i64!(args[1])),
                    T::Float => cm!($at, $av, f64, as_f64!(args[1])),
                    T::Bool => cm!($at, $av, i32, as_bool_i32!(args[1])),
                    T::Unit => {
                        return Err(runtime_error(
                            "R0102",
                            "extern unit arguments are unsupported",
                        ))
                    }
                }
            };
        }
        Ok(match &tys[0] {
            T::Int => bm!(i64, as_i64!(args[0])),
            T::Float => bm!(f64, as_f64!(args[0])),
            T::Bool => bm!(i32, as_bool_i32!(args[0])),
            T::Unit => {
                return Err(runtime_error(
                    "R0102",
                    "extern unit arguments are unsupported",
                ))
            }
        })
    }
    unsafe fn call4(
        sym: *mut std::ffi::c_void,
        tys: &[fi_ir::ExternType],
        ret: &fi_ir::ExternType,
        args: &[Value],
    ) -> Result<Value, Diagnostic> {
        use fi_ir::ExternType as T;
        macro_rules! dm {
            ($at:ty, $av:expr, $bt:ty, $bv:expr, $ct:ty, $cv:expr) => {
                match &tys[3] {
                    T::Int => ret_call!(
                        sym,
                        ret,
                        [$at, $bt, $ct, i64],
                        [$av, $bv, $cv, as_i64!(args[3])]
                    ),
                    T::Float => ret_call!(
                        sym,
                        ret,
                        [$at, $bt, $ct, f64],
                        [$av, $bv, $cv, as_f64!(args[3])]
                    ),
                    T::Bool => ret_call!(
                        sym,
                        ret,
                        [$at, $bt, $ct, i32],
                        [$av, $bv, $cv, as_bool_i32!(args[3])]
                    ),
                    T::Unit => {
                        return Err(runtime_error(
                            "R0102",
                            "extern unit arguments are unsupported",
                        ))
                    }
                }
            };
        }
        macro_rules! cm {
            ($at:ty, $av:expr, $bt:ty, $bv:expr) => {
                match &tys[2] {
                    T::Int => dm!($at, $av, $bt, $bv, i64, as_i64!(args[2])),
                    T::Float => dm!($at, $av, $bt, $bv, f64, as_f64!(args[2])),
                    T::Bool => dm!($at, $av, $bt, $bv, i32, as_bool_i32!(args[2])),
                    T::Unit => {
                        return Err(runtime_error(
                            "R0102",
                            "extern unit arguments are unsupported",
                        ))
                    }
                }
            };
        }
        macro_rules! bm {
            ($at:ty, $av:expr) => {
                match &tys[1] {
                    T::Int => cm!($at, $av, i64, as_i64!(args[1])),
                    T::Float => cm!($at, $av, f64, as_f64!(args[1])),
                    T::Bool => cm!($at, $av, i32, as_bool_i32!(args[1])),
                    T::Unit => {
                        return Err(runtime_error(
                            "R0102",
                            "extern unit arguments are unsupported",
                        ))
                    }
                }
            };
        }
        Ok(match &tys[0] {
            T::Int => bm!(i64, as_i64!(args[0])),
            T::Float => bm!(f64, as_f64!(args[0])),
            T::Bool => bm!(i32, as_bool_i32!(args[0])),
            T::Unit => {
                return Err(runtime_error(
                    "R0102",
                    "extern unit arguments are unsupported",
                ))
            }
        })
    }

    unsafe {
        let ret_val = match arg_tys.len() {
            0 => call0(sym, ret)?,
            1 => call1(sym, &arg_tys[0], ret, args)?,
            2 => call2(sym, &arg_tys[0], &arg_tys[1], ret, args)?,
            3 => call3(sym, arg_tys, ret, args)?,
            4 => call4(sym, arg_tys, ret, args)?,
            _ => return Err(unsupported(arg_tys, ret)),
        };
        Ok(ret_val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_source(source: &str) -> Result<Value, Diagnostic> {
        run_source_with_options(source, &VmOptions::default())
    }

    fn run_source_with_options(source: &str, options: &VmOptions) -> Result<Value, Diagnostic> {
        let (tokens, errors) = fi_lexer::tokenize(source);
        assert!(!errors.has_errors());
        let (program, errors) = fi_parser::parse(tokens);
        assert!(!errors.has_errors());
        let errors = fi_typeck::check(&program);
        assert!(!errors.has_errors(), "{}", errors.render_all("", "t.fi"));
        let ir = fi_codegen::compile(&program);
        run(&ir, options)
    }

    #[test]
    fn runs_arithmetic() {
        assert_eq!(
            run_source("fn main() -> int { 1 + 2 * 3 }").unwrap(),
            Value::Int(7)
        );
    }

    #[test]
    fn extern_ffi_requires_capability() {
        let source = r#"
extern "C" from "./libffi_math.so" {
    fn add_i64(a: int, b: int) -> int;
}
fn main() -> int effects ffi { add_i64(1, 2) }
"#;
        let err = run_source(source).unwrap_err();
        assert_eq!(err.code, "R0103");
    }

    #[test]
    fn extern_ffi_lib_allowlist_blocks() {
        let source = r#"
extern "C" from "./libffi_math.so" {
    fn add_i64(a: int, b: int) -> int;
}
fn main() -> int effects ffi { add_i64(1, 2) }
"#;
        let options = VmOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec!["other.so".to_string()],
            ..VmOptions::default()
        };
        let err = run_source_with_options(source, &options).unwrap_err();
        assert_eq!(err.code, "R0103");
    }

    #[test]
    fn py_requires_capability() {
        let source = r#"
extern "Python" from "math" {
    fn factorial(n: int) -> int;
}
fn main() -> int effects py { factorial(5) }
"#;
        let err = run_source(source).unwrap_err();
        assert_eq!(err.code, "R0103");
    }

    #[test]
    fn py_module_allowlist_blocks() {
        let source = r#"
extern "Python" from "math" {
    fn factorial(n: int) -> int;
}
fn main() -> int effects py { factorial(5) }
"#;
        let options = VmOptions {
            allow_py: true,
            py_allowed_modules: vec!["other".to_string()],
            ..VmOptions::default()
        };
        let err = run_source_with_options(source, &options).unwrap_err();
        assert_eq!(err.code, "R0103");
    }

    #[test]
    fn py_module_allowlist_matches_submodules() {
        let allowed = vec!["os".to_string()];
        assert!(py_module_allowed("os", &allowed));
        assert!(py_module_allowed("os.path", &allowed));
        assert!(!py_module_allowed("osx", &allowed));
        assert!(!py_module_allowed("json", &allowed));
        assert!(py_module_allowed("math", &[]));
    }

    #[test]
    fn compares_bytes_literals() {
        let source = r#"fn main() -> bool { b"fi" == b"fi" }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bool(true));
    }

    #[test]
    fn python_bridge_marshals_bytes() {
        if !python_available() {
            return;
        }
        let source = r#"
extern "Python" from "base64" {
    fn b64encode(data: bytes) -> bytes;
}
fn main() -> bytes effects py { b64encode(b"fi") }
"#;
        let options = VmOptions {
            allow_py: true,
            ..VmOptions::default()
        };
        assert_eq!(
            run_source_with_options(source, &options).unwrap(),
            Value::Bytes(b"Zmk=".to_vec())
        );
    }

    #[test]
    fn concatenates_bytes() {
        let source = r#"fn main() -> bytes { b"fi" + b"\x00\n" }"#;
        assert_eq!(
            run_source(source).unwrap(),
            Value::Bytes(b"fi\x00\n".to_vec())
        );
    }

    #[test]
    fn prints_bytes_as_hex() {
        let display = display_value(&Value::Bytes(vec![0x61, 0x00, 0xff]));
        assert_eq!(display, "bytes[3]{61 00 ff}");
    }

    #[test]
    fn builds_and_reads_record_literals() {
        let source = r#"
record Point { x: int, y: str, }
fn main() -> str {
    let p: Point = Point { x: 7, y: "fi" };
    p.y
}
"#;
        assert_eq!(run_source(source).unwrap(), Value::Str("fi".to_string()));
    }

    #[test]
    fn record_literal_field_order_is_independent() {
        let source = r#"
record Point { x: int, y: int, }
fn main() -> int {
    let p: Point = Point { y: 40, x: 2 };
    p.x + p.y
}
"#;
        assert_eq!(run_source(source).unwrap(), Value::Int(42));
    }

    #[test]
    fn record_literal_disambiguation_with_if_blocks() {
        let source = r#"
record Point { x: int, y: int, }
fn main() -> int {
    if true { 1 } else { 2 }
}
"#;
        assert_eq!(run_source(source).unwrap(), Value::Int(1));
    }

    fn python_available() -> bool {
        std::process::Command::new("python3")
            .arg("--version")
            .output()
            .or_else(|_| {
                std::process::Command::new("python")
                    .arg("--version")
                    .output()
            })
            .is_ok()
    }

    #[test]
    fn python_bridge_calls_scalar_function() {
        if !python_available() {
            return;
        }
        let source = r#"
extern "Python" from "math" {
    fn factorial(n: int) -> int;
}
fn main() -> int effects py { factorial(5) }
"#;
        let options = VmOptions {
            allow_py: true,
            ..VmOptions::default()
        };
        assert_eq!(
            run_source_with_options(source, &options).unwrap(),
            Value::Int(120)
        );
    }

    #[test]
    fn python_bridge_marshals_strings() {
        if !python_available() {
            return;
        }
        let source = r#"
extern "Python" from "os.path" {
    fn basename(path: str) -> str;
}
fn main() -> str effects py { basename("/tmp/report.txt") }
"#;
        let options = VmOptions {
            allow_py: true,
            ..VmOptions::default()
        };
        assert_eq!(
            run_source_with_options(source, &options).unwrap(),
            Value::Str("report.txt".to_string())
        );
    }

    #[test]
    fn python_bridge_preserves_string_newlines() {
        if !python_available() {
            return;
        }
        let source = r#"
extern "Python" from "os.path" {
    fn basename(path: str) -> str;
    fn join(a: str, b: str) -> str;
}
fn main() -> str effects py { join(basename("/tmp/a\nb"), "x") }
"#;
        let options = VmOptions {
            allow_py: true,
            ..VmOptions::default()
        };
        assert_eq!(
            run_source_with_options(source, &options).unwrap(),
            Value::Str("a\nb/x".to_string())
        );
    }

    #[test]
    fn python_bridge_reports_exceptions() {
        if !python_available() {
            return;
        }
        let source = r#"
extern "Python" from "math" {
    fn sqrt(value: float) -> float;
}
fn main() -> float effects py { sqrt(-1.0) }
"#;
        let options = VmOptions {
            allow_py: true,
            ..VmOptions::default()
        };
        let err = run_source_with_options(source, &options).unwrap_err();
        assert_eq!(err.code, "R0102");
    }

    #[test]
    fn ffi_lib_allowlist_matches_name_and_canonical_path() {
        let allowed = vec!["libffi_math.so".to_string()];
        assert!(ffi_lib_allowed("./libffi_math.so", &allowed));
        assert!(!ffi_lib_allowed("./libother.so", &allowed));
        let dir = std::env::temp_dir().join("fi-ffi-allowlist-test");
        let _ = std::fs::create_dir_all(&dir);
        let lib = dir.join("libffi_math.so");
        std::fs::write(&lib, b"").unwrap();
        let allowed_abs = vec![lib.to_string_lossy().to_string()];
        assert!(ffi_lib_allowed(
            lib.to_string_lossy().as_ref(),
            &allowed_abs
        ));
        assert!(ffi_lib_allowed("./libffi_math.so", &allowed_abs));
        let _ = std::fs::remove_file(&lib);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn runs_if() {
        let source = "fn main() -> int { if 1 < 2 { 10 } else { 20 } }";
        assert_eq!(run_source(source).unwrap(), Value::Int(10));
    }

    #[test]
    fn runs_user_functions() {
        let source = "fn twice(x: int) -> int { x + x } fn main() -> int { twice(21) }";
        assert_eq!(run_source(source).unwrap(), Value::Int(42));
    }

    #[test]
    fn runs_tensors() {
        let source = "fn main() -> float { let a: tensor[2] = tensor_fill(2, 1.0); tensor_sum(tensor_add(a, a)) }";
        assert_eq!(run_source(source).unwrap(), Value::Float(4.0));
    }

    #[test]
    fn runs_assert_and_check() {
        let source = "fn main() -> int { assert 1 > 0, \"positive\"; check 1 < 0, \"soft\"; 7 }";
        assert_eq!(run_source(source).unwrap(), Value::Int(7));
    }

    #[test]
    fn reports_assertion_failure() {
        let error = run_source("fn main() -> int { assert false, \"broken\"; 1 }").unwrap_err();
        assert_eq!(error.code, "R0009");
        assert!(error.message.contains("broken"));
    }

    #[test]
    fn runs_constrained_ask() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let answer: str = ask(\"label\", choices(\"yes\", \"no\"), max_tokens(2), stop_at(\".\")); emit(answer); } }";
        assert_eq!(run_source(source).unwrap(), Value::Unit);
    }

    #[test]
    fn reports_constraint_failure() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let answer: str = ask(\"label\", max_tokens(1)); emit(answer); } }";
        let error = run_source(source).unwrap_err();
        assert_eq!(error.code, "R0010");
    }

    #[test]
    fn runs_regex_constraint() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let code: str = ask(\"code\", choices(\"A1\", \"B2\"), regex(\"[A-Z][0-9]\")); assert code == \"A1\", \"matching choice\"; } }";
        assert!(run_source(source).is_ok());
    }

    #[test]
    fn reports_regex_constraint_failure() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let code: str = ask(\"code\", choices(\"A1\", \"B2\"), regex(\"[0-9][A-Z]\")); emit(code); } }";
        let error = run_source(source).unwrap_err();
        assert_eq!(error.code, "R0010");
        assert!(error.message.contains("regex"));
    }

    #[test]
    fn regex_subset_supports_anchors_and_quantifiers() {
        assert!(regex_matches("^v[0-9]+$", "v42").unwrap());
        assert!(!regex_matches("^v[0-9]+$", "xv42").unwrap());
        assert!(regex_matches("ab?c", "ac").unwrap());
        assert!(regex_matches("a.*z", "a123z").unwrap());
        assert!(regex_matches("^a\\.b$", "a.b").unwrap());
        assert!(regex_matches("[^0-9]+", "abc").unwrap());
        assert!(parse_regex("[z-a]").is_err());
    }

    #[test]
    fn runs_decoder_constraint() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let answer: str = ask(\"label\", choices(\"yes\", \"no\"), decoder(\"greedy\", 3)); assert answer == \"yes\", \"greedy answer\"; } }";
        assert!(run_source(source).is_ok());
    }

    #[test]
    fn reports_invalid_decoder() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let answer: str = ask(\"label\", choices(\"yes\", \"no\"), decoder(\"magic\", 1)); emit(answer); } }";
        let error = run_source(source).unwrap_err();
        assert_eq!(error.code, "R0010");
    }

    #[test]
    fn runs_typed_structured_outputs() {
        let source = "record Person { name: str, age: int, active: bool, score: float, } fn main() -> unit effects agent { agent \"a\" { let p: Person = ask_as(\"profile\", schema(\"Person\")); assert p.name == \"name\", \"canonical name\"; assert p.age == 0, \"canonical age\"; assert p.active == false, \"canonical active\"; assert p.score == 0.0, \"canonical score\"; } }";
        assert!(run_source(source).is_ok());
    }

    #[test]
    fn runs_prompt_calls_and_chain_blocks() {
        let source = "prompt Greet(name: str) -> str { \"Hello, \" + name } fn main() -> unit effects agent { agent \"a\" { let message: str = Greet(\"Fi\"); assert message == \"Hello, Fi\", \"greeting\"; let answer: str = chain \"flow\" { ask(\"q\", choices(\"yes\")) }; assert answer == \"yes\", \"chained answer\"; } }";
        assert!(run_source(source).is_ok());
    }

    #[test]
    fn stream_chunks_split_responses_deterministically() {
        assert_eq!(
            stream_chunks(" one  two\nthree "),
            vec!["one", "two", "three"]
        );
        assert!(stream_chunks("").is_empty());
    }

    #[test]
    fn streams_ask_output() {
        let source = "fn main() -> unit effects agent { agent \"a\" { let answer: str = ask(\"label\", choices(\"yes\", \"no\")); assert answer == \"yes\", \"streamed answer\"; } }";
        let options = VmOptions {
            stream: true,
            ..VmOptions::default()
        };
        assert!(run_source_with_options(source, &options).is_ok());
    }

    #[test]
    fn runs_typed_tool_calls() {
        let source = "tool Search(query: str) -> str { \"result for \" + query } tool Lookup(term: str) -> str { \"lookup \" + term } fn main() -> int effects agent { agent \"a\" { let answer: str = ask_tool(\"Find Fi\", tools(Search, Lookup)); assert answer == \"result for query\", \"deterministic tool result\"; }; 0 }";
        assert_eq!(run_source(source).unwrap(), Value::Int(0));
    }

    #[test]
    fn parses_toolset_metadata() {
        let tools = parse_toolset("tools\u{1f}Search\u{1f}str\u{1f}query:str").unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "Search");
        assert_eq!(
            tools[0].params,
            vec![("query".to_string(), "str".to_string())]
        );
    }

    #[test]
    fn rejects_invalid_toolset_metadata() {
        assert_eq!(
            parse_toolset("search\u{1f}Search\u{1f}str\u{1f}query:str")
                .unwrap_err()
                .code,
            "R0013"
        );
        assert_eq!(parse_toolset("tools\u{1f}").unwrap_err().code, "R0013");
        assert_eq!(
            parse_toolset("tools\u{1f}Search\u{1f}str\u{1f}query:?")
                .unwrap_err()
                .code,
            "R0013"
        );
    }

    #[test]
    fn generates_stable_tool_args() {
        let params = vec![("query".to_string(), "str".to_string())];
        assert_eq!(
            generate_tool_args(0, "q", &params).unwrap(),
            vec![Value::Str("query".to_string())]
        );
        assert_eq!(
            generate_tool_args(7, "q", &params).unwrap(),
            generate_tool_args(7, "q", &params).unwrap()
        );
        let unsupported = vec![("x".to_string(), "tensor".to_string())];
        assert_eq!(
            generate_tool_args(0, "q", &unsupported).unwrap_err().code,
            "R0013"
        );
    }

    #[test]
    fn reports_missing_main() {
        let program = Program::default();
        assert!(run(&program, &VmOptions::default()).is_err());
    }

    #[test]
    fn deterministic_ask_is_stable_and_default_keeps_first_choice() {
        let choices = vec!["yes".to_string(), "no".to_string()];
        let seeded = deterministic_ask(7, "label", &choices);
        assert_eq!(seeded, deterministic_ask(7, "label", &choices));
        assert!(seeded == "yes" || seeded == "no");
        assert_eq!(deterministic_ask(0, "label", &choices), "yes");
        assert!(deterministic_ask(7, "label", &[]).contains("seed 7"));

        let source = "fn main() -> unit effects agent { agent \"a\" { let answer: str = ask(\"label\", choices(\"yes\", \"no\")); assert answer == \"yes\", \"default answer\"; } }";
        assert!(run_source(source).is_ok());
    }

    #[test]
    fn formats_interop_trace_messages() {
        let message = format_interop_call(
            "math.isclose",
            &[Value::Float(4.0), Value::Float(4.0)],
            &Value::Bool(true),
        );
        assert_eq!(message, "math.isclose(4.0, 4.0) -> true");
    }

    #[test]
    fn formats_jsonl_trace_events() {
        let event = format_trace_event(3, "check_failed", "bad \"quote\"\nline");
        assert_eq!(
            event,
            "{\"step\":3,\"kind\":\"check_failed\",\"message\":\"bad \\\"quote\\\"\\nline\"}"
        );
    }

    #[test]
    fn compares_tensors_by_shape_and_data() {
        let source = "fn main() -> bool { let a: tensor[2] = tensor_fill(2, 1.0); let b: tensor[2] = tensor_fill(2, 1.0); a == b }";
        assert_eq!(run_source(source).unwrap(), Value::Bool(true));
    }

    #[test]
    fn reports_integer_division_overflow() {
        let source = "fn main() -> int { let min: int = -9223372036854775807 - 1; min / -1 }";
        let error = run_source(source).unwrap_err();
        assert_eq!(error.code, "R0014");
    }

    #[test]
    fn converts_str_to_bytes() {
        let source = r#"fn main() -> bytes { str_to_bytes("hi") }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bytes(b"hi".to_vec()));
    }

    #[test]
    fn converts_bytes_to_str() {
        let source = r#"fn main() -> str { bytes_to_str(b"hi") }"#;
        assert_eq!(run_source(source).unwrap(), Value::Str("hi".to_string()));
    }

    #[test]
    fn rejects_invalid_utf8_bytes_to_str() {
        let source = r#"fn main() -> str { bytes_to_str(b"\xff") }"#;
        let error = run_source(source).unwrap_err();
        assert_eq!(error.code, "R0015");
    }

    #[test]
    fn bytes_len() {
        let source = r#"fn main() -> int { bytes_len(b"hi\x00") }"#;
        assert_eq!(run_source(source).unwrap(), Value::Int(3));
    }

    #[test]
    fn compares_bytes_lexicographically() {
        let source = r#"fn main() -> bool { b"a" < b"b" }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bool(true));
        let source = r#"fn main() -> bool { b"b" < b"a" }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bool(false));
        let source = r#"fn main() -> bool { b"a" <= b"a" }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bool(true));
        let source = r#"fn main() -> bool { b"a\x00" > b"a" }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bool(true));
    }

    #[test]
    fn indexes_bytes() {
        let source = r#"fn main() -> int { b"abc"[0] }"#;
        assert_eq!(run_source(source).unwrap(), Value::Int(b'a' as i64));
        let source = r#"fn main() -> int { b"abc"[2] }"#;
        assert_eq!(run_source(source).unwrap(), Value::Int(b'c' as i64));
    }

    #[test]
    fn rejects_index_out_of_bounds() {
        let source = r#"fn main() -> int { b"abc"[3] }"#;
        let error = run_source(source).unwrap_err();
        assert_eq!(error.code, "R0016");
    }

    #[test]
    fn slices_bytes() {
        let source = r#"fn main() -> bytes { b"abcd"[1..3] }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bytes(b"bc".to_vec()));
        let source = r#"fn main() -> bytes { b"abcd"[0..4] }"#;
        assert_eq!(run_source(source).unwrap(), Value::Bytes(b"abcd".to_vec()));
    }
}
