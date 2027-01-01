use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use cranelift::prelude::isa::TargetFrontendConfig;
use cranelift::prelude::*;
use cranelift_codegen::ir::{FuncRef, MemFlagsData};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{Linkage, Module};
use fi_ir::{Function, Op, Program, Value as IrValue};

#[derive(Clone, Debug, Default)]
pub struct JitOptions {
    pub allow_ffi: bool,
    pub ffi_allowed_libs: Vec<String>,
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

#[cfg(unix)]
mod ffi {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_void};

    extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    const RTLD_NOW: c_int = 2;

    pub struct Library {
        handle: *mut c_void,
    }

    impl Library {
        pub fn open(path: &str) -> Result<Self, String> {
            let c = CString::new(path).map_err(|_| "invalid library path".to_string())?;
            let handle = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
            if handle.is_null() {
                return Err(last_error("dlopen failed"));
            }
            Ok(Self { handle })
        }

        pub fn symbol(&self, name: &str) -> Result<*const u8, String> {
            let c = CString::new(name).map_err(|_| "invalid symbol name".to_string())?;
            let sym = unsafe { dlsym(self.handle, c.as_ptr()) };
            if sym.is_null() {
                return Err(last_error("dlsym failed"));
            }
            Ok(sym as *const u8)
        }
    }

    fn last_error(fallback: &str) -> String {
        let p = unsafe { dlerror() };
        if p.is_null() {
            fallback.to_string()
        } else {
            unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned()
        }
    }
}

// String runtime helpers: JIT string representation mirrors the AOT backend's
// `fi_string` struct ({len, data}) so the same helper logic applies.
#[repr(C)]
struct FiStr {
    len: i64,
    data: *mut u8,
}

extern "C" {
    #[link_name = "malloc"]
    fn alloc_runtime(size: usize) -> *mut std::ffi::c_void;
}

fn runtime_alloc(size: usize) -> *mut u8 {
    unsafe { alloc_runtime(size) as *mut u8 }
}

static STR_CONSTS: std::sync::OnceLock<std::sync::Mutex<Vec<&'static [u8]>>> =
    std::sync::OnceLock::new();

static BYTE_CONSTS: std::sync::OnceLock<std::sync::Mutex<Vec<&'static [u8]>>> =
    std::sync::OnceLock::new();

fn str_const_index(bytes: &[u8]) -> i64 {
    let registry = STR_CONSTS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut guard = registry.lock().expect("string constant registry");
    let leaked: &'static [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
    guard.push(leaked);
    (guard.len() - 1) as i64
}

fn byte_const_index(bytes: &[u8]) -> i64 {
    let registry = BYTE_CONSTS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut guard = registry.lock().expect("bytes constant registry");
    let leaked: &'static [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
    guard.push(leaked);
    (guard.len() - 1) as i64
}

unsafe fn alloc_str(data: *const u8, len: i64) -> *mut FiStr {
    let obj = runtime_alloc(std::mem::size_of::<FiStr>()) as *mut FiStr;
    if obj.is_null() {
        panic!("string allocation failed");
    }
    (*obj).len = len;
    (*obj).data = if len > 0 {
        let buf = runtime_alloc(len as usize);
        if buf.is_null() {
            panic!("string data allocation failed");
        }
        if !data.is_null() {
            std::ptr::copy_nonoverlapping(data, buf, len as usize);
        }
        buf
    } else {
        std::ptr::null_mut()
    };
    obj
}

extern "C" fn jit_str_concat(a: *const FiStr, b: *const FiStr) -> *mut FiStr {
    unsafe {
        let a = &*a;
        let b = &*b;
        let total = a.len + b.len;
        let out = alloc_str(std::ptr::null(), total);
        if a.len > 0 {
            std::ptr::copy_nonoverlapping(a.data, (*out).data, a.len as usize);
        }
        if b.len > 0 {
            std::ptr::copy_nonoverlapping(b.data, (*out).data.add(a.len as usize), b.len as usize);
        }
        out
    }
}

extern "C" fn jit_str_eq(a: *const FiStr, b: *const FiStr) -> i64 {
    unsafe {
        let a = &*a;
        let b = &*b;
        if a.len != b.len {
            return 0;
        }
        if a.len == 0 {
            return 1;
        }
        // Compare bytes lexicographically for full equality.
        for i in 0..a.len as usize {
            if *a.data.add(i) != *b.data.add(i) {
                return 0;
            }
        }
        1
    }
}

extern "C" fn jit_str_const(index: i64) -> *mut FiStr {
    let registry = STR_CONSTS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let guard = registry.lock().expect("string constant registry");
    let bytes = guard[index as usize];
    let out = unsafe { alloc_str(bytes.as_ptr(), bytes.len() as i64) };
    drop(guard);
    out
}

extern "C" fn jit_bytes_const(index: i64) -> *mut FiStr {
    let registry = BYTE_CONSTS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let guard = registry.lock().expect("bytes constant registry");
    let bytes = guard[index as usize];
    let out = unsafe { alloc_str(bytes.as_ptr(), bytes.len() as i64) };
    drop(guard);
    out
}

extern "C" fn jit_bytes_cmp(a: *const FiStr, b: *const FiStr) -> i64 {
    unsafe {
        let a = &*a;
        let b = &*b;
        let limit = if a.len < b.len { a.len } else { b.len };
        for i in 0..limit as usize {
            let ca = *a.data.add(i);
            let cb = *b.data.add(i);
            if ca != cb {
                return if ca < cb { -1 } else { 1 };
            }
        }
        if a.len < b.len {
            -1
        } else if a.len > b.len {
            1
        } else {
            0
        }
    }
}

static ASSERT_MSGS: std::sync::OnceLock<std::sync::Mutex<Vec<&'static [u8]>>> =
    std::sync::OnceLock::new();

fn assert_message_index(message: &str) -> i64 {
    let registry = ASSERT_MSGS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut guard = registry.lock().expect("assert message registry");
    let bytes = message.as_bytes();
    if let Some(pos) = guard.iter().position(|m| *m == bytes) {
        return pos as i64;
    }
    let leaked: &'static [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
    guard.push(leaked);
    (guard.len() - 1) as i64
}

fn jit_runtime_fail(code: &str, message: &str) -> ! {
    eprintln!("error[{}]: {}", code, message);
    std::process::exit(1);
}

fn assert_failure_message(condition: i64, message_index: i64) -> Option<String> {
    if condition != 0 {
        return None;
    }
    let registry = ASSERT_MSGS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let guard = registry.lock().expect("assert message registry");
    Some(
        guard
            .get(message_index as usize)
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_else(|| "assertion failed".to_string()),
    )
}

extern "C" fn jit_assert(condition: i64, message_index: i64) {
    if let Some(message) = assert_failure_message(condition, message_index) {
        jit_runtime_fail("R0009", &message);
    }
}

fn bytes_index_value(bytes: &[u8], index: i64) -> Option<u8> {
    if index < 0 || index >= bytes.len() as i64 {
        None
    } else {
        Some(bytes[index as usize])
    }
}

extern "C" fn jit_bytes_index(bytes: *const FiStr, index: i64) -> i64 {
    unsafe {
        let bytes = &*bytes;
        let slice = if bytes.len > 0 {
            std::slice::from_raw_parts(bytes.data, bytes.len as usize)
        } else {
            &[]
        };
        match bytes_index_value(slice, index) {
            Some(value) => i64::from(value),
            None => jit_runtime_fail("R0016", "index out of bounds"),
        }
    }
}

fn slice_bounds(len: i64, start: i64, end: i64) -> (usize, usize) {
    let start_idx = start.clamp(0, len);
    let end_idx = end.clamp(0, len);
    let slice_len = if end_idx > start_idx {
        end_idx - start_idx
    } else {
        0
    };
    (start_idx as usize, slice_len as usize)
}

extern "C" fn jit_bytes_slice(bytes: *const FiStr, start: i64, end: i64) -> *mut FiStr {
    unsafe {
        let bytes = &*bytes;
        let (start_idx, len) = slice_bounds(bytes.len, start, end);
        let data = if len > 0 {
            bytes.data.add(start_idx)
        } else {
            std::ptr::null()
        };
        alloc_str(data, len as i64)
    }
}

fn format_float(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{:.1}", value)
    } else {
        value.to_string()
    }
}

fn format_bytes(bytes: &[u8]) -> String {
    format!(
        "bytes[{}]{{{}}}",
        bytes.len(),
        bytes
            .iter()
            .map(|byte| format!("{:02x}", byte))
            .collect::<Vec<_>>()
            .join(" ")
    )
}

unsafe fn fi_str_bytes<'a>(s: *const FiStr) -> &'a [u8] {
    let s = &*s;
    if s.len > 0 {
        std::slice::from_raw_parts(s.data, s.len as usize)
    } else {
        &[]
    }
}

extern "C" fn jit_print_int(value: i64) {
    println!("{}", value);
}

extern "C" fn jit_print_float(bits: i64) {
    println!("{}", format_float(f64::from_bits(bits as u64)));
}

extern "C" fn jit_print_bool(value: i64) {
    println!("{}", value != 0);
}

extern "C" fn jit_print_str(s: *const FiStr) {
    println!("{}", String::from_utf8_lossy(unsafe { fi_str_bytes(s) }));
}

extern "C" fn jit_print_bytes(s: *const FiStr) {
    println!("{}", format_bytes(unsafe { fi_str_bytes(s) }));
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    Unknown,
    Int,
    Bool,
    Float,
    Str,
    Bytes,
    Record(u32),
}

#[derive(Clone, Debug, Default)]
struct RecordSchemas {
    names: Vec<String>,
    fields: Vec<Vec<String>>,
}

impl RecordSchemas {
    fn index_of(&self, name: &str) -> Option<u32> {
        self.names.iter().position(|n| n == name).map(|i| i as u32)
    }

    fn field_index(&self, record: u32, field: &str) -> Option<usize> {
        self.fields
            .get(record as usize)?
            .iter()
            .position(|f| f == field)
    }
}

fn collect_record_schemas(program: &Program) -> Result<RecordSchemas, JitError> {
    let mut schemas = RecordSchemas::default();
    for func in program.functions.values() {
        for op in &func.code {
            if let Op::MakeRecord { name, fields } = op {
                if let Some(idx) = schemas.index_of(name) {
                    if schemas.fields[idx as usize] != *fields {
                        return Err(JitError::UnsupportedOp(format!(
                            "inconsistent fields for record {}",
                            name
                        )));
                    }
                } else {
                    schemas.names.push(name.clone());
                    schemas.fields.push(fields.clone());
                }
            }
        }
    }
    Ok(schemas)
}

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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ArithOp {
    Add,
    Sub,
    Mul,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CmpKind {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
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
            | Op::Push(IrValue::Float(_))
            | Op::Push(IrValue::Bool(_))
            | Op::Push(IrValue::Str(_))
            | Op::Push(IrValue::Bytes(_))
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
            | Op::CallExtern { .. }
            | Op::MakeRecord { .. }
            | Op::GetField(_)
            | Op::Ret
            | Op::Assert { .. }
            | Op::Check { .. }
            | Op::Index
            | Op::Slice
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
        Op::MakeRecord { fields, .. } => fields.len(),
        Op::GetField(_) => 1,
        Op::Jump(_) => 0,
        Op::JumpIfFalse(_) => 1,
        Op::Call { argc, .. } => *argc as usize,
        Op::CallExtern { args, .. } => args.len(),
        Op::Ret => 1,
        Op::Assert { .. } => 1,
        Op::Check { .. } => 1,
        Op::Index => 2,
        Op::Slice => 3,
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
        Op::MakeRecord { .. } | Op::GetField(_) => 1,
        Op::Jump(_) | Op::JumpIfFalse(_) | Op::Ret => 0,
        Op::Call { .. } | Op::CallExtern { .. } => 1,
        Op::Assert { .. } => 0,
        Op::Check { .. } => 0,
        Op::Index => 1,
        Op::Slice => 1,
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

fn merge_ty(a: Ty, b: Ty) -> Result<Ty, JitError> {
    match (a, b) {
        (Ty::Unknown, other) | (other, Ty::Unknown) => Ok(other),
        (Ty::Int, Ty::Int) => Ok(Ty::Int),
        (Ty::Bool, Ty::Bool) => Ok(Ty::Bool),
        (Ty::Bool, _) | (_, Ty::Bool) => Err(JitError::UnsupportedOp(
            "mixed bool and non-bool types".to_string(),
        )),
        (Ty::Float, Ty::Float) => Ok(Ty::Float),
        (Ty::Str, Ty::Str) => Ok(Ty::Str),
        (Ty::Bytes, Ty::Bytes) => Ok(Ty::Bytes),
        (Ty::Record(x), Ty::Record(y)) if x == y => Ok(Ty::Record(x)),
        (Ty::Record(_), Ty::Record(_)) => Err(JitError::UnsupportedOp(
            "mismatched record types".to_string(),
        )),
        (Ty::Record(_), _) | (_, Ty::Record(_)) => Err(JitError::UnsupportedOp(
            "mixed record and scalar types".to_string(),
        )),
        (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int) => Err(JitError::UnsupportedOp(
            "mixed int and float types".to_string(),
        )),
        (Ty::Str, _) | (_, Ty::Str) => Err(JitError::UnsupportedOp(
            "mixed string and non-string types".to_string(),
        )),
        (Ty::Bytes, _) | (_, Ty::Bytes) => Err(JitError::UnsupportedOp(
            "mixed bytes and non-bytes types".to_string(),
        )),
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct FuncTypes {
    slots: Vec<Ty>,
    ret: Ty,
    float_ops: BTreeSet<usize>,
    str_ops: BTreeSet<usize>,
    bytes_ops: BTreeSet<usize>,
    record_eq_ops: BTreeMap<usize, u32>,
    print_ops: BTreeMap<usize, Ty>,
}

struct SimResult {
    own: FuncTypes,
    callee_params: BTreeMap<String, Vec<Ty>>,
    record_fields: BTreeMap<u32, Vec<Ty>>,
    record_access: BTreeMap<usize, (u32, usize)>,
}

struct TypeInfo {
    funcs: BTreeMap<String, FuncTypes>,
    main_float: bool,
    main_record: bool,
    record_access: BTreeMap<String, BTreeMap<usize, (u32, usize)>>,
    record_fields: Vec<Vec<Ty>>,
}

fn merge_into(
    entry: &mut BTreeMap<usize, Vec<Ty>>,
    target: usize,
    stack: &[Ty],
    changed: &mut bool,
) -> Result<(), JitError> {
    if let Some(es) = entry.get_mut(&target) {
        if es.len() != stack.len() {
            return Err(JitError::UnsupportedOp(
                "branch stack depth mismatch".to_string(),
            ));
        }
        for i in 0..stack.len() {
            let merged = merge_ty(es[i], stack[i])?;
            if merged != es[i] {
                es[i] = merged;
                *changed = true;
            }
        }
    } else {
        entry.insert(target, stack.to_vec());
        *changed = true;
    }
    Ok(())
}

fn simulate_function(
    func_name: &str,
    func: &Function,
    snapshot: &BTreeMap<String, FuncTypes>,
    schemas: &RecordSchemas,
    record_fields: &[Vec<Ty>],
) -> Result<SimResult, JitError> {
    let base = snapshot
        .get(func_name)
        .ok_or_else(|| JitError::UnsupportedOp(format!("unknown function {}", func_name)))?;
    let (targets, _, _) = analyze_stack(&func.code)?;

    let mut slots = base.slots.clone();
    let mut ret = base.ret;
    let mut float_ops = base.float_ops.clone();
    let mut str_ops = base.str_ops.clone();
    let mut bytes_ops = base.bytes_ops.clone();
    let mut record_eq_ops: BTreeMap<usize, u32> = base.record_eq_ops.clone();
    let mut print_ops: BTreeMap<usize, Ty> = base.print_ops.clone();
    let mut callee_params: BTreeMap<String, Vec<Ty>> = BTreeMap::new();
    let mut record_field_updates: BTreeMap<u32, Vec<Ty>> = BTreeMap::new();
    let mut record_access: BTreeMap<usize, (u32, usize)> = BTreeMap::new();
    let mut entry: BTreeMap<usize, Vec<Ty>> = BTreeMap::new();

    let mut converged = false;
    for _pass in 0..256 {
        let mut changed = false;
        let mut stack: Vec<Ty> = Vec::new();
        let mut reachable = true;

        for (ip, op) in func.code.iter().enumerate() {
            if targets.contains(&ip) {
                if let Some(es) = entry.get_mut(&ip) {
                    if reachable {
                        if es.len() != stack.len() {
                            return Err(JitError::UnsupportedOp(format!(
                                "stack depth mismatch at ip {}",
                                ip
                            )));
                        }
                        for i in 0..stack.len() {
                            let merged = merge_ty(stack[i], es[i])?;
                            if merged != es[i] {
                                es[i] = merged;
                                changed = true;
                            }
                            stack[i] = merged;
                        }
                    } else {
                        stack = es.clone();
                        reachable = true;
                    }
                } else if reachable {
                    entry.insert(ip, stack.clone());
                    changed = true;
                }
            }
            if !reachable {
                continue;
            }

            match op {
                Op::Push(IrValue::Int(_)) => stack.push(Ty::Int),
                Op::Push(IrValue::Bool(_)) => stack.push(Ty::Bool),
                Op::Push(IrValue::Float(_)) => stack.push(Ty::Float),
                Op::Push(IrValue::Str(_)) => stack.push(Ty::Str),
                Op::Push(IrValue::Bytes(_)) => stack.push(Ty::Bytes),
                Op::Load(slot) => {
                    let s = *slot as usize;
                    if s >= slots.len() {
                        return Err(JitError::UnsupportedOp(format!(
                            "slot {} out of bounds",
                            slot
                        )));
                    }
                    stack.push(slots[s]);
                }
                Op::Store(slot) => {
                    let t = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let s = *slot as usize;
                    if s >= slots.len() {
                        return Err(JitError::UnsupportedOp(format!(
                            "slot {} out of bounds",
                            slot
                        )));
                    }
                    let merged = merge_ty(slots[s], t)?;
                    if merged != slots[s] {
                        slots[s] = merged;
                        changed = true;
                    }
                }
                Op::Pop => {
                    stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                }
                Op::Add => {
                    let rhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if (merged == Ty::Float && float_ops.insert(ip))
                        || (merged == Ty::Str && str_ops.insert(ip))
                        || (merged == Ty::Bytes && str_ops.insert(ip))
                    {
                        changed = true;
                    }
                    stack.push(merged);
                }
                Op::Sub | Op::Mul | Op::Div => {
                    let rhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(merged);
                }
                Op::Mod => {
                    let rhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(merged);
                }
                Op::Neg => {
                    let t = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    if t == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(t);
                }
                Op::Not => {
                    let t = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(t, Ty::Bool)?;
                    stack.push(Ty::Bool);
                }
                Op::And | Op::Or => {
                    let rhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(lhs, Ty::Bool)?;
                    merge_ty(rhs, Ty::Bool)?;
                    stack.push(Ty::Bool);
                }
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let rhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if let Ty::Record(idx) = merged {
                        if matches!(op, Op::Eq | Op::Ne) {
                            record_eq_ops.insert(ip, idx);
                            stack.push(Ty::Bool);
                            continue;
                        } else {
                            return Err(JitError::UnsupportedOp(
                                "record ordering not supported".to_string(),
                            ));
                        }
                    }
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    if merged == Ty::Str && str_ops.insert(ip) {
                        changed = true;
                    }
                    if merged == Ty::Bytes {
                        if matches!(op, Op::Eq | Op::Ne) {
                            if str_ops.insert(ip) {
                                changed = true;
                            }
                        } else if bytes_ops.insert(ip) {
                            changed = true;
                        }
                    }
                    stack.push(Ty::Bool);
                }
                Op::Jump(target) => {
                    merge_into(&mut entry, *target, &stack, &mut changed)?;
                    reachable = false;
                }
                Op::JumpIfFalse(target) => {
                    let cond = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(cond, Ty::Bool)?;
                    merge_into(&mut entry, *target, &stack, &mut changed)?;
                }
                Op::Call { name, argc } => {
                    let mut args = Vec::with_capacity(*argc as usize);
                    for _ in 0..*argc {
                        args.push(stack.pop().ok_or(JitError::StackUnderflow(ip))?);
                    }
                    args.reverse();
                    if name == "print" {
                        if *argc != 1 {
                            return Err(JitError::UnsupportedOp(
                                "print expects 1 argument".to_string(),
                            ));
                        }
                        let arg_ty = args[0];
                        if !matches!(
                            arg_ty,
                            Ty::Int | Ty::Bool | Ty::Float | Ty::Str | Ty::Bytes | Ty::Unknown
                        ) {
                            return Err(JitError::UnsupportedOp(format!(
                                "print of {:?} not supported in JIT",
                                arg_ty
                            )));
                        }
                        if print_ops.insert(ip, arg_ty) != Some(arg_ty) {
                            changed = true;
                        }
                        stack.push(Ty::Int);
                    } else if name == "bytes_len" && *argc == 1 {
                        merge_ty(args[0], Ty::Bytes)?;
                        stack.push(Ty::Int);
                    } else if name == "str_to_bytes" && *argc == 1 {
                        merge_ty(args[0], Ty::Str)?;
                        stack.push(Ty::Bytes);
                    } else if name == "bytes_to_str" && *argc == 1 {
                        merge_ty(args[0], Ty::Bytes)?;
                        stack.push(Ty::Str);
                    } else if name == func_name {
                        for (i, t) in args.iter().enumerate() {
                            if i < slots.len() {
                                let merged = merge_ty(slots[i], *t)?;
                                if merged != slots[i] {
                                    slots[i] = merged;
                                    changed = true;
                                }
                            }
                        }
                        stack.push(ret);
                    } else {
                        let info = snapshot.get(name).ok_or_else(|| {
                            JitError::UnsupportedOp(format!("unknown function {}", name))
                        })?;
                        let mut cslots = callee_params
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| info.slots.clone());
                        for (i, t) in args.iter().enumerate() {
                            if i < cslots.len() {
                                cslots[i] = merge_ty(cslots[i], *t)?;
                            }
                        }
                        callee_params.insert(name.clone(), cslots);
                        stack.push(info.ret);
                    }
                }
                Op::MakeRecord { name, fields } => {
                    let idx = schemas.index_of(name).ok_or_else(|| {
                        JitError::UnsupportedOp(format!("unknown record type {}", name))
                    })?;
                    let mut field_tys = Vec::with_capacity(fields.len());
                    for _ in fields {
                        let t = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                        field_tys.push(t);
                    }
                    field_tys.reverse();
                    record_field_updates
                        .entry(idx)
                        .and_modify(|existing| {
                            for (i, t) in field_tys.iter().enumerate() {
                                if i < existing.len() {
                                    existing[i] = merge_ty(existing[i], *t).unwrap_or(existing[i]);
                                }
                            }
                        })
                        .or_insert(field_tys);
                    stack.push(Ty::Record(idx));
                }
                Op::GetField(field_name) => {
                    let t = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    match t {
                        Ty::Record(idx) => {
                            let fi = schemas.field_index(idx, field_name).ok_or_else(|| {
                                JitError::UnsupportedOp(format!(
                                    "unknown field {} on record {}",
                                    field_name, idx
                                ))
                            })?;
                            record_access.insert(ip, (idx, fi));
                            let fty = record_fields
                                .get(idx as usize)
                                .and_then(|v| v.get(fi))
                                .copied()
                                .unwrap_or(Ty::Unknown);
                            stack.push(fty);
                        }
                        Ty::Unknown => stack.push(Ty::Unknown),
                        other => {
                            return Err(JitError::UnsupportedOp(format!(
                                "GetField on non-record type {:?}",
                                other
                            )));
                        }
                    }
                }
                Op::CallExtern {
                    args: arg_tys, ret, ..
                } => {
                    let mut args = Vec::with_capacity(arg_tys.len());
                    for _ in arg_tys {
                        args.push(stack.pop().ok_or(JitError::StackUnderflow(ip))?);
                    }
                    for (t, arg_ty) in args.iter().zip(arg_tys) {
                        let expected = match arg_ty {
                            fi_ir::ExternType::Float => Ty::Float,
                            fi_ir::ExternType::Bool => Ty::Bool,
                            _ => Ty::Int,
                        };
                        let merged = merge_ty(*t, expected)?;
                        if merged != *t {
                            changed = true;
                        }
                    }
                    stack.push(match ret {
                        fi_ir::ExternType::Float => Ty::Float,
                        fi_ir::ExternType::Bool => Ty::Bool,
                        _ => Ty::Int,
                    });
                }
                Op::Assert { .. } => {
                    let cond = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(cond, Ty::Bool)?;
                }
                Op::Check { .. } => {
                    let cond = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(cond, Ty::Bool)?;
                }
                Op::Index => {
                    let index = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let bytes = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(index, Ty::Int)?;
                    merge_ty(bytes, Ty::Bytes)?;
                    stack.push(Ty::Int);
                }
                Op::Slice => {
                    let end = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let start = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let bytes = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    merge_ty(start, Ty::Int)?;
                    merge_ty(end, Ty::Int)?;
                    merge_ty(bytes, Ty::Bytes)?;
                    stack.push(Ty::Bytes);
                }
                Op::Ret => {
                    let t = stack.pop().ok_or(JitError::StackUnderflow(ip))?;
                    let merged = merge_ty(ret, t)?;
                    if merged != ret {
                        ret = merged;
                        changed = true;
                    }
                    reachable = false;
                }
                _ => {
                    return Err(JitError::UnsupportedOp(format!("{:?}", op)));
                }
            }
        }

        if !changed {
            converged = true;
            break;
        }
    }

    if !converged {
        return Err(JitError::UnsupportedOp(
            "type inference did not converge".to_string(),
        ));
    }

    Ok(SimResult {
        own: FuncTypes {
            slots,
            ret,
            float_ops,
            str_ops,
            bytes_ops,
            record_eq_ops,
            print_ops,
        },
        callee_params,
        record_fields: record_field_updates,
        record_access,
    })
}

fn infer_types(program: &Program) -> Result<TypeInfo, JitError> {
    let schemas = collect_record_schemas(program)?;
    let mut record_fields: Vec<Vec<Ty>> = schemas
        .fields
        .iter()
        .map(|f| vec![Ty::Unknown; f.len()])
        .collect();
    let mut all_record_access: BTreeMap<String, BTreeMap<usize, (u32, usize)>> = BTreeMap::new();

    let mut infos: BTreeMap<String, FuncTypes> = BTreeMap::new();
    for (name, func) in &program.functions {
        infos.insert(
            name.clone(),
            FuncTypes {
                slots: vec![Ty::Unknown; func.slots as usize],
                ret: Ty::Unknown,
                float_ops: BTreeSet::new(),
                str_ops: BTreeSet::new(),
                bytes_ops: BTreeSet::new(),
                record_eq_ops: BTreeMap::new(),
                print_ops: BTreeMap::new(),
            },
        );
    }

    let mut converged = false;
    for _round in 0..256 {
        let snapshot = infos.clone();
        let mut results: Vec<(String, SimResult)> = Vec::new();
        for (name, func) in &program.functions {
            let result = simulate_function(name, func, &snapshot, &schemas, &record_fields)?;
            results.push((name.clone(), result));
        }
        let mut next = snapshot.clone();
        for (name, result) in &results {
            next.insert(name.clone(), result.own.clone());
        }
        for (_name, result) in &results {
            for (callee, cslots) in &result.callee_params {
                if let Some(callee_info) = next.get_mut(callee) {
                    for (i, t) in cslots.iter().enumerate() {
                        if i < callee_info.slots.len() {
                            callee_info.slots[i] = merge_ty(callee_info.slots[i], *t)?;
                        }
                    }
                }
            }
        }
        let changed = next != snapshot;
        infos = next;
        for (_name, result) in &results {
            for (idx, updates) in &result.record_fields {
                let i = *idx as usize;
                if i < record_fields.len() {
                    for (j, t) in updates.iter().enumerate() {
                        if j < record_fields[i].len() {
                            let merged = merge_ty(record_fields[i][j], *t)?;
                            if merged != record_fields[i][j] {
                                record_fields[i][j] = merged;
                            }
                        }
                    }
                }
            }
            if !result.record_access.is_empty() {
                all_record_access
                    .entry(_name.clone())
                    .or_default()
                    .extend(result.record_access.iter().map(|(k, v)| (*k, *v)));
            }
        }
        if !changed {
            converged = true;
            break;
        }
    }

    if !converged {
        return Err(JitError::UnsupportedOp(
            "type inference did not converge".to_string(),
        ));
    }

    let main_float = matches!(infos.get("main"), Some(info) if info.ret == Ty::Float);
    let main_record = matches!(infos.get("main"), Some(info) if matches!(info.ret, Ty::Record(_)));

    let mut funcs: BTreeMap<String, FuncTypes> = BTreeMap::new();
    for (name, mut info) in infos {
        for slot in info.slots.iter_mut() {
            if *slot == Ty::Unknown {
                *slot = Ty::Int;
            }
        }
        if info.ret == Ty::Unknown {
            info.ret = Ty::Int;
        }
        funcs.insert(name, info);
    }

    Ok(TypeInfo {
        funcs,
        main_float,
        main_record,
        record_access: all_record_access,
        record_fields,
    })
}

#[derive(Default)]
struct StrRefs {
    concat: Option<FuncRef>,
    eq: Option<FuncRef>,
    constant: Option<FuncRef>,
    bytes_const: Option<FuncRef>,
    bytes_cmp: Option<FuncRef>,
    assert: Option<FuncRef>,
    bytes_index: Option<FuncRef>,
    bytes_slice: Option<FuncRef>,
    print_int: Option<FuncRef>,
    print_float: Option<FuncRef>,
    print_bool: Option<FuncRef>,
    print_str: Option<FuncRef>,
    print_bytes: Option<FuncRef>,
}

struct Translator<'a> {
    builder: FunctionBuilder<'a>,
    slots: u16,
    argc: u16,
    func_refs: BTreeMap<String, FuncRef>,
    extern_refs: BTreeMap<String, (FuncRef, Vec<fi_ir::ExternType>, fi_ir::ExternType)>,
    fmod_ref: Option<FuncRef>,
    malloc_ref: Option<FuncRef>,
    str_refs: StrRefs,
    float_ops: BTreeSet<usize>,
    str_ops: BTreeSet<usize>,
    bytes_ops: BTreeSet<usize>,
    record_access: BTreeMap<usize, (u32, usize)>,
    record_eq_ops: BTreeMap<usize, u32>,
    print_ops: BTreeMap<usize, Ty>,
    record_fields: Vec<Vec<Ty>>,
    var_map: BTreeMap<u16, Variable>,
    stack_vars: Vec<Variable>,
    stack_depth: usize,
    block_map: BTreeMap<usize, Block>,
    current_ip: usize,
    terminated: bool,
}

impl<'a> Translator<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        builder: FunctionBuilder<'a>,
        slots: u16,
        argc: u16,
        func_refs: BTreeMap<String, FuncRef>,
        extern_refs: BTreeMap<String, (FuncRef, Vec<fi_ir::ExternType>, fi_ir::ExternType)>,
        fmod_ref: Option<FuncRef>,
        malloc_ref: Option<FuncRef>,
        str_refs: StrRefs,
        float_ops: BTreeSet<usize>,
        str_ops: BTreeSet<usize>,
        bytes_ops: BTreeSet<usize>,
        record_access: BTreeMap<usize, (u32, usize)>,
        record_eq_ops: BTreeMap<usize, u32>,
        print_ops: BTreeMap<usize, Ty>,
        record_fields: Vec<Vec<Ty>>,
    ) -> Self {
        Self {
            builder,
            slots,
            argc,
            func_refs,
            extern_refs,
            fmod_ref,
            malloc_ref,
            str_refs,
            float_ops,
            str_ops,
            bytes_ops,
            record_access,
            record_eq_ops,
            print_ops,
            record_fields,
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
            let init = if i < self.argc {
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

    fn as_f64(&mut self, val: Value) -> Value {
        self.builder
            .ins()
            .bitcast(types::F64, MemFlagsData::new(), val)
    }

    fn as_i64(&mut self, val: Value) -> Value {
        self.builder
            .ins()
            .bitcast(types::I64, MemFlagsData::new(), val)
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
                Op::Push(IrValue::Float(f)) => {
                    let bits = f.to_bits() as i64;
                    let val = self.builder.ins().iconst(types::I64, bits);
                    self.push_stack(val)?;
                }
                Op::Push(IrValue::Bool(b)) => {
                    let val = self.builder.ins().iconst(types::I64, i64::from(*b));
                    self.push_stack(val)?;
                }
                Op::Push(IrValue::Str(s)) => {
                    let idx = self.register_string_constant(s);
                    let val = self.call_str_const(idx)?;
                    self.push_stack(val)?;
                }
                Op::Push(IrValue::Bytes(b)) => {
                    let idx = self.register_bytes_constant(b);
                    let val = self.call_bytes_const(idx)?;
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
                Op::Add => {
                    if self.str_ops.contains(&ip) {
                        self.str_concat()?;
                    } else {
                        self.arith_binop(ArithOp::Add)?;
                    }
                }
                Op::Sub => self.arith_binop(ArithOp::Sub)?,
                Op::Mul => self.arith_binop(ArithOp::Mul)?,
                Op::Div => self.divmod(false)?,
                Op::Mod => self.divmod(true)?,
                Op::Neg => {
                    let v = self.pop_stack()?;
                    let val = if self.float_ops.contains(&ip) {
                        let f = self.as_f64(v);
                        let neg = self.builder.ins().fneg(f);
                        self.as_i64(neg)
                    } else {
                        self.builder.ins().ineg(v)
                    };
                    self.push_stack(val)?;
                }
                Op::Eq => {
                    if self.record_eq_ops.contains_key(&ip) {
                        self.record_eq(false)?;
                    } else if self.bytes_ops.contains(&ip) {
                        self.bytes_eq(false)?;
                    } else if self.str_ops.contains(&ip) {
                        self.str_eq(false)?;
                    } else {
                        self.cmp_binop(CmpKind::Eq)?;
                    }
                }
                Op::Ne => {
                    if self.record_eq_ops.contains_key(&ip) {
                        self.record_eq(true)?;
                    } else if self.bytes_ops.contains(&ip) {
                        self.bytes_eq(true)?;
                    } else if self.str_ops.contains(&ip) {
                        self.str_eq(true)?;
                    } else {
                        self.cmp_binop(CmpKind::Ne)?;
                    }
                }
                Op::Lt => {
                    if self.bytes_ops.contains(&ip) {
                        self.bytes_cmp(IntCC::SignedLessThan)?;
                    } else {
                        self.cmp_binop(CmpKind::Lt)?;
                    }
                }
                Op::Le => {
                    if self.bytes_ops.contains(&ip) {
                        self.bytes_cmp(IntCC::SignedLessThanOrEqual)?;
                    } else {
                        self.cmp_binop(CmpKind::Le)?;
                    }
                }
                Op::Gt => {
                    if self.bytes_ops.contains(&ip) {
                        self.bytes_cmp(IntCC::SignedGreaterThan)?;
                    } else {
                        self.cmp_binop(CmpKind::Gt)?;
                    }
                }
                Op::Ge => {
                    if self.bytes_ops.contains(&ip) {
                        self.bytes_cmp(IntCC::SignedGreaterThanOrEqual)?;
                    } else {
                        self.cmp_binop(CmpKind::Ge)?;
                    }
                }
                Op::Not => {
                    let v = self.pop_stack()?;
                    let cmp = self.builder.ins().icmp_imm_s(IntCC::Equal, v, 0);
                    let val = self.builder.ins().uextend(types::I64, cmp);
                    self.push_stack(val)?;
                }
                Op::And => self.int_binop(|b, a, c| b.ins().band(a, c))?,
                Op::Or => self.int_binop(|b, a, c| b.ins().bor(a, c))?,
                Op::Call { name, argc } => {
                    if name == "print" {
                        self.compile_print(*argc)?;
                    } else {
                        self.compile_call(name, *argc)?;
                    }
                }
                Op::MakeRecord { name: _, fields } => {
                    let malloc_ref = self.malloc_ref.ok_or_else(|| {
                        JitError::UnsupportedOp("malloc not available".to_string())
                    })?;
                    let count = fields.len();
                    let mut values = Vec::with_capacity(count);
                    for _ in 0..count {
                        let v = self.pop_stack()?;
                        values.push(v);
                    }
                    values.reverse();
                    let size = (count as i64) * 8;
                    let size_val = self.builder.ins().iconst(types::I64, size);
                    let call = self.builder.ins().call(malloc_ref, &[size_val]);
                    let ptr = self.builder.inst_results(call)[0];
                    for (i, val) in values.iter().enumerate() {
                        let offset = (i as i64) * 8;
                        self.builder
                            .ins()
                            .store(MemFlagsData::new(), *val, ptr, offset as i32);
                    }
                    self.push_stack(ptr)?;
                }
                Op::GetField(_) => {
                    let rec = self.pop_stack()?;
                    let (_, field_idx) = self.record_access.get(&ip).copied().ok_or_else(|| {
                        JitError::UnsupportedOp(format!("missing record access info at ip {}", ip))
                    })?;
                    let offset = (field_idx as i64) * 8;
                    let val = self.builder.ins().load(
                        types::I64,
                        MemFlagsData::new(),
                        rec,
                        offset as i32,
                    );
                    self.push_stack(val)?;
                }
                Op::CallExtern {
                    symbol,
                    args: arg_tys,
                    ret,
                    ..
                } => self.compile_call_extern(symbol, arg_tys, ret)?,
                Op::Assert { message } => {
                    let cond = self.pop_stack()?;
                    let index = assert_message_index(message);
                    let index_val = self.builder.ins().iconst(types::I64, index);
                    let fref = self.str_refs.assert.ok_or_else(|| {
                        JitError::UnsupportedOp("assert not supported".to_string())
                    })?;
                    self.builder.ins().call(fref, &[cond, index_val]);
                }
                Op::Check { .. } => {
                    self.pop_stack()?;
                }
                Op::Index => {
                    let index = self.pop_stack()?;
                    let bytes = self.pop_stack()?;
                    let fref = self.str_refs.bytes_index.ok_or_else(|| {
                        JitError::UnsupportedOp("bytes index not supported".to_string())
                    })?;
                    let call = self.builder.ins().call(fref, &[bytes, index]);
                    let val = self.builder.inst_results(call)[0];
                    self.push_stack(val)?;
                }
                Op::Slice => {
                    let end = self.pop_stack()?;
                    let start = self.pop_stack()?;
                    let bytes = self.pop_stack()?;
                    let fref = self.str_refs.bytes_slice.ok_or_else(|| {
                        JitError::UnsupportedOp("bytes slice not supported".to_string())
                    })?;
                    let call = self.builder.ins().call(fref, &[bytes, start, end]);
                    let val = self.builder.inst_results(call)[0];
                    self.push_stack(val)?;
                }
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

    fn arith_binop(&mut self, which: ArithOp) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let val = if self.float_ops.contains(&self.current_ip) {
            let a = self.as_f64(lhs);
            let b = self.as_f64(rhs);
            let res = match which {
                ArithOp::Add => self.builder.ins().fadd(a, b),
                ArithOp::Sub => self.builder.ins().fsub(a, b),
                ArithOp::Mul => self.builder.ins().fmul(a, b),
            };
            self.as_i64(res)
        } else {
            match which {
                ArithOp::Add => self.builder.ins().iadd(lhs, rhs),
                ArithOp::Sub => self.builder.ins().isub(lhs, rhs),
                ArithOp::Mul => self.builder.ins().imul(lhs, rhs),
            }
        };
        self.push_stack(val)
    }

    fn cmp_binop(&mut self, kind: CmpKind) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        if self.float_ops.contains(&self.current_ip) {
            let a = self.as_f64(lhs);
            let b = self.as_f64(rhs);
            let (cc, invert) = match kind {
                CmpKind::Eq => (FloatCC::Equal, false),
                CmpKind::Ne => (FloatCC::Equal, true),
                CmpKind::Lt => (FloatCC::LessThan, false),
                CmpKind::Le => (FloatCC::GreaterThan, true),
                CmpKind::Gt => (FloatCC::GreaterThan, false),
                CmpKind::Ge => (FloatCC::LessThan, true),
            };
            let cmp = self.builder.ins().fcmp(cc, a, b);
            let flag = self.builder.ins().uextend(types::I64, cmp);
            let val = if invert {
                let zero = self.builder.ins().icmp_imm_s(IntCC::Equal, flag, 0);
                self.builder.ins().uextend(types::I64, zero)
            } else {
                flag
            };
            self.push_stack(val)
        } else {
            let cc = match kind {
                CmpKind::Eq => IntCC::Equal,
                CmpKind::Ne => IntCC::NotEqual,
                CmpKind::Lt => IntCC::SignedLessThan,
                CmpKind::Le => IntCC::SignedLessThanOrEqual,
                CmpKind::Gt => IntCC::SignedGreaterThan,
                CmpKind::Ge => IntCC::SignedGreaterThanOrEqual,
            };
            let cmp = self.builder.ins().icmp(cc, lhs, rhs);
            let val = self.builder.ins().uextend(types::I64, cmp);
            self.push_stack(val)
        }
    }

    fn divmod(&mut self, is_mod: bool) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let val = if self.float_ops.contains(&self.current_ip) {
            let a = self.as_f64(lhs);
            let b = self.as_f64(rhs);
            let zero = self.builder.ins().f64const(0.0f64);
            let is_zero = self.builder.ins().fcmp(FloatCC::Equal, b, zero);
            self.builder
                .ins()
                .trapnz(is_zero, TrapCode::INTEGER_DIVISION_BY_ZERO);
            let res = if is_mod {
                let fref = self.fmod_ref.ok_or_else(|| {
                    JitError::UnsupportedOp("float remainder not supported".to_string())
                })?;
                let call = self.builder.ins().call(fref, &[a, b]);
                self.builder.inst_results(call)[0]
            } else {
                self.builder.ins().fdiv(a, b)
            };
            self.as_i64(res)
        } else {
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

            if is_mod {
                self.builder.ins().srem(lhs, rhs)
            } else {
                self.builder.ins().sdiv(lhs, rhs)
            }
        };
        self.push_stack(val)
    }

    fn register_string_constant(&self, s: &str) -> i64 {
        str_const_index(s.as_bytes())
    }

    fn register_bytes_constant(&self, b: &[u8]) -> i64 {
        byte_const_index(b)
    }

    fn call_str_const(&mut self, idx: i64) -> Result<Value, JitError> {
        let fref = self
            .str_refs
            .constant
            .ok_or_else(|| JitError::UnsupportedOp("string constant not supported".to_string()))?;
        let idx_val = self.builder.ins().iconst(types::I64, idx);
        let call = self.builder.ins().call(fref, &[idx_val]);
        Ok(self.builder.inst_results(call)[0])
    }

    fn call_bytes_const(&mut self, idx: i64) -> Result<Value, JitError> {
        let fref = self
            .str_refs
            .bytes_const
            .ok_or_else(|| JitError::UnsupportedOp("bytes constant not supported".to_string()))?;
        let idx_val = self.builder.ins().iconst(types::I64, idx);
        let call = self.builder.ins().call(fref, &[idx_val]);
        Ok(self.builder.inst_results(call)[0])
    }

    fn str_concat(&mut self) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let fref = self
            .str_refs
            .concat
            .ok_or_else(|| JitError::UnsupportedOp("string concat not supported".to_string()))?;
        let call = self.builder.ins().call(fref, &[lhs, rhs]);
        let val = self.builder.inst_results(call)[0];
        self.push_stack(val)
    }

    fn str_eq(&mut self, invert: bool) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let fref = self
            .str_refs
            .eq
            .ok_or_else(|| JitError::UnsupportedOp("string equality not supported".to_string()))?;
        let call = self.builder.ins().call(fref, &[lhs, rhs]);
        let mut val = self.builder.inst_results(call)[0];
        if invert {
            let zero = self.builder.ins().icmp_imm_s(IntCC::Equal, val, 0);
            val = self.builder.ins().uextend(types::I64, zero);
        }
        self.push_stack(val)
    }

    fn bytes_eq(&mut self, invert: bool) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let fref = self
            .str_refs
            .eq
            .ok_or_else(|| JitError::UnsupportedOp("bytes equality not supported".to_string()))?;
        let call = self.builder.ins().call(fref, &[lhs, rhs]);
        let mut val = self.builder.inst_results(call)[0];
        if invert {
            let zero = self.builder.ins().icmp_imm_s(IntCC::Equal, val, 0);
            val = self.builder.ins().uextend(types::I64, zero);
        }
        self.push_stack(val)
    }

    fn bytes_cmp(&mut self, kind: IntCC) -> Result<(), JitError> {
        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;
        let fref = self
            .str_refs
            .bytes_cmp
            .ok_or_else(|| JitError::UnsupportedOp("bytes ordering not supported".to_string()))?;
        let call = self.builder.ins().call(fref, &[lhs, rhs]);
        let cmp = self.builder.inst_results(call)[0];
        let zero = self.builder.ins().iconst(types::I64, 0);
        let result = self.builder.ins().icmp(kind, cmp, zero);
        let val = self.builder.ins().uextend(types::I64, result);
        self.push_stack(val)
    }

    fn record_eq(&mut self, negate: bool) -> Result<(), JitError> {
        let record_idx = self
            .record_eq_ops
            .get(&self.current_ip)
            .copied()
            .ok_or_else(|| JitError::UnsupportedOp("missing record comparison info".to_string()))?;

        let rhs = self.pop_stack()?;
        let lhs = self.pop_stack()?;

        let mut active = BTreeSet::new();
        let mut result = self.record_eq_fields(lhs, rhs, record_idx, &mut active)?;

        if negate {
            let zero = self.builder.ins().icmp_imm_s(IntCC::Equal, result, 0);
            result = self.builder.ins().uextend(types::I64, zero);
        }

        self.push_stack(result)
    }

    fn record_eq_fields(
        &mut self,
        lhs: Value,
        rhs: Value,
        record_idx: u32,
        active: &mut BTreeSet<u32>,
    ) -> Result<Value, JitError> {
        if !active.insert(record_idx) {
            return Err(JitError::UnsupportedOp(
                "recursive record comparison not supported".to_string(),
            ));
        }
        let fields = self
            .record_fields
            .get(record_idx as usize)
            .cloned()
            .ok_or_else(|| JitError::UnsupportedOp("unknown record type".to_string()))?;

        let mut result = self.builder.ins().iconst(types::I64, 1);

        for (i, field_ty) in fields.iter().enumerate() {
            let offset = (i as i64) * 8;
            let lhs_val =
                self.builder
                    .ins()
                    .load(types::I64, MemFlagsData::new(), lhs, offset as i32);
            let rhs_val =
                self.builder
                    .ins()
                    .load(types::I64, MemFlagsData::new(), rhs, offset as i32);

            let field_eq_i64 = match field_ty {
                Ty::Float => {
                    let l = self.as_f64(lhs_val);
                    let r = self.as_f64(rhs_val);
                    let cmp = self.builder.ins().fcmp(FloatCC::Equal, l, r);
                    self.builder.ins().uextend(types::I64, cmp)
                }
                Ty::Str | Ty::Bytes => {
                    let eq_ref = self.str_refs.eq.ok_or_else(|| {
                        JitError::UnsupportedOp("string equality not supported".to_string())
                    })?;
                    let call = self.builder.ins().call(eq_ref, &[lhs_val, rhs_val]);
                    self.builder.inst_results(call)[0]
                }
                Ty::Int | Ty::Bool => {
                    let cmp = self.builder.ins().icmp(IntCC::Equal, lhs_val, rhs_val);
                    self.builder.ins().uextend(types::I64, cmp)
                }
                Ty::Record(nested) => self.record_eq_fields(lhs_val, rhs_val, *nested, active)?,
                _ => {
                    return Err(JitError::UnsupportedOp(format!(
                        "record field type {:?} not comparable in JIT",
                        field_ty
                    )));
                }
            };
            result = self.builder.ins().band(result, field_eq_i64);
        }

        active.remove(&record_idx);
        Ok(result)
    }

    fn compile_print(&mut self, argc: u16) -> Result<(), JitError> {
        if argc != 1 {
            return Err(JitError::UnsupportedOp(
                "print expects 1 argument".to_string(),
            ));
        }
        let ty = self
            .print_ops
            .get(&self.current_ip)
            .copied()
            .ok_or_else(|| JitError::UnsupportedOp("missing print type info".to_string()))?;
        let fref = match ty {
            Ty::Int => self.str_refs.print_int,
            Ty::Bool => self.str_refs.print_bool,
            Ty::Float => self.str_refs.print_float,
            Ty::Str => self.str_refs.print_str,
            Ty::Bytes => self.str_refs.print_bytes,
            _ => {
                return Err(JitError::UnsupportedOp(format!(
                    "print of {:?} not supported in JIT",
                    ty
                )))
            }
        }
        .ok_or_else(|| JitError::UnsupportedOp("print helper not available".to_string()))?;
        let arg = self.pop_stack()?;
        self.builder.ins().call(fref, &[arg]);
        let unit = self.builder.ins().iconst(types::I64, 0);
        self.push_stack(unit)
    }

    fn compile_call(&mut self, name: &str, argc: u16) -> Result<(), JitError> {
        if name == "bytes_len" && argc == 1 {
            let b = self.pop_stack()?;
            let len = self
                .builder
                .ins()
                .load(types::I64, MemFlagsData::new(), b, 0);
            return self.push_stack(len);
        }
        if name == "str_to_bytes" && argc == 1 {
            let s = self.pop_stack()?;
            return self.push_stack(s);
        }
        if name == "bytes_to_str" && argc == 1 {
            let b = self.pop_stack()?;
            return self.push_stack(b);
        }

        let func_ref = *self
            .func_refs
            .get(name)
            .ok_or_else(|| JitError::UnsupportedOp(format!("unknown function {}", name)))?;

        let mut args = Vec::with_capacity(argc as usize);
        for _ in 0..argc {
            args.push(self.pop_stack()?);
        }
        args.reverse();
        let call = self.builder.ins().call(func_ref, &args);
        let results = self.builder.inst_results(call);
        self.push_stack(results[0])
    }

    fn compile_call_extern(
        &mut self,
        symbol: &str,
        arg_tys: &[fi_ir::ExternType],
        _ret: &fi_ir::ExternType,
    ) -> Result<(), JitError> {
        let (func_ref, ret_decl) = self
            .extern_refs
            .get(symbol)
            .map(|(fref, _, ret)| (*fref, ret.clone()))
            .ok_or_else(|| JitError::UnsupportedOp(format!("unknown extern {}", symbol)))?;
        let mut args = Vec::with_capacity(arg_tys.len());
        for _ in arg_tys {
            args.push(self.pop_stack()?);
        }
        args.reverse();
        let mut typed_args: Vec<Value> = Vec::with_capacity(args.len());
        for (i, bits) in args.into_iter().enumerate() {
            let expected = arg_tys.get(i).unwrap_or(&fi_ir::ExternType::Int);
            match expected {
                fi_ir::ExternType::Float => {
                    typed_args.push(self.as_f64(bits));
                }
                fi_ir::ExternType::Bool => {
                    let bits32 = self.builder.ins().ireduce(types::I32, bits);
                    typed_args.push(bits32);
                }
                fi_ir::ExternType::Unit => {
                    return Err(JitError::UnsupportedOp(
                        "extern unit arguments are unsupported".to_string(),
                    ));
                }
                _ => {
                    typed_args.push(bits);
                }
            }
        }
        let call = self.builder.ins().call(func_ref, &typed_args);
        let results = self.builder.inst_results(call);
        match ret_decl {
            fi_ir::ExternType::Float => {
                let f = results.first().copied().ok_or(JitError::NoReturn)?;
                let bits = self.as_i64(f);
                self.push_stack(bits)?;
            }
            fi_ir::ExternType::Bool => {
                let val = results.first().copied().ok_or(JitError::NoReturn)?;
                let cmp = self.builder.ins().icmp_imm_u(IntCC::NotEqual, val, 0);
                let extended = self.builder.ins().uextend(types::I64, cmp);
                self.push_stack(extended)?;
            }
            fi_ir::ExternType::Unit => {
                let zero = self.builder.ins().iconst(types::I64, 0);
                self.push_stack(zero)?;
            }
            _ => {
                let val = results.first().copied().ok_or(JitError::NoReturn)?;
                self.push_stack(val)?;
            }
        }
        Ok(())
    }

    fn finish(mut self, frontend_config: TargetFrontendConfig) {
        self.builder.seal_all_blocks();
        self.builder.finalize(frontend_config);
    }
}

pub struct Jit {
    module: JITModule,
    main_id: cranelift_module::FuncId,
    main_float: bool,
    main_record: bool,
    #[cfg(unix)]
    _ffi_libs: Vec<ffi::Library>,
}

impl fmt::Debug for Jit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Jit")
            .field("main_id", &self.main_id)
            .field("main_float", &self.main_float)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MainValue {
    Int(i64),
    Float(f64),
}

impl fmt::Display for MainValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MainValue::Int(v) => write!(f, "{}", v),
            MainValue::Float(v) => {
                if v.fract() == 0.0 {
                    write!(f, "{:.1}", v)
                } else {
                    write!(f, "{}", v)
                }
            }
        }
    }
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
        Self::compile_with_options(program, &JitOptions::default())
    }

    pub fn compile_with_options(program: &Program, options: &JitOptions) -> Result<Self, JitError> {
        // Collect the extern calls so the FFI gate can be enforced and the
        // symbols can be resolved before any code is defined.
        let mut extern_calls: Vec<(String, String, Vec<fi_ir::ExternType>, fi_ir::ExternType)> =
            Vec::new();
        for func in program.functions.values() {
            for op in &func.code {
                if let Op::CallExtern {
                    lib,
                    symbol,
                    args,
                    ret,
                } = op
                {
                    if !options.allow_ffi {
                        return Err(JitError::UnsupportedOp(format!(
                            "R0103: extern C requires --allow-ffi (lib `{}`)",
                            lib
                        )));
                    }
                    if !ffi_lib_allowed(lib, &options.ffi_allowed_libs) {
                        return Err(JitError::UnsupportedOp(format!(
                            "R0103: extern library `{}` is not allowed",
                            lib
                        )));
                    }
                    if !extern_calls
                        .iter()
                        .any(|(l, s, _, _)| l == lib && s == symbol)
                    {
                        extern_calls.push((lib.clone(), symbol.clone(), args.clone(), ret.clone()));
                    }
                }
            }
        }

        let mut extern_symbols: Vec<(String, *const u8)> = Vec::new();
        #[cfg(unix)]
        let mut ffi_libs: Vec<ffi::Library> = Vec::new();
        if !extern_calls.is_empty() {
            #[cfg(unix)]
            {
                let mut libs: Vec<(String, ffi::Library)> = Vec::new();
                for (lib, _, _, _) in &extern_calls {
                    if libs.iter().any(|(l, _)| l == lib) {
                        continue;
                    }
                    let handle = ffi::Library::open(lib).map_err(JitError::UnsupportedOp)?;
                    libs.push((lib.clone(), handle));
                }
                for (lib, symbol, _, _) in &extern_calls {
                    let handle = libs
                        .iter()
                        .find(|(l, _)| l == lib)
                        .expect("dlopen handle for lib");
                    let ptr = handle.1.symbol(symbol).map_err(JitError::UnsupportedOp)?;
                    extern_symbols.push((symbol.clone(), ptr));
                }
                ffi_libs = libs.into_iter().map(|(_, lib)| lib).collect();
            }
            #[cfg(not(unix))]
            {
                return Err(JitError::UnsupportedOp(
                    "extern C ABI not supported on this platform".to_string(),
                ));
            }
        }

        #[cfg(unix)]
        let fmod_ptr: Option<*const u8> = if program
            .functions
            .values()
            .any(|func| func.code.iter().any(|op| matches!(op, Op::Mod)))
        {
            let mut resolved = None;
            for lib_name in ["libm.so.6", "libm.so", "libSystem.B.dylib"] {
                if let Ok(lib) = ffi::Library::open(lib_name) {
                    if let Ok(ptr) = lib.symbol("fmod") {
                        resolved = Some(ptr);
                        ffi_libs.push(lib);
                        break;
                    }
                }
            }
            resolved
        } else {
            None
        };

        let needs_malloc = program.functions.values().any(|func| {
            func.code
                .iter()
                .any(|op| matches!(op, Op::MakeRecord { .. }))
        });
        let needs_str = program.functions.values().any(|func| {
            func.code.iter().any(|op| {
                matches!(op, Op::Push(IrValue::Str(_))) || matches!(op, Op::Push(IrValue::Bytes(_)))
            })
        });
        let needs_bytes = program.functions.values().any(|func| {
            func.code
                .iter()
                .any(|op| matches!(op, Op::Push(IrValue::Bytes(_))))
        });

        #[cfg(unix)]
        let malloc_ptr: Option<*const u8> = if needs_malloc {
            let mut resolved = None;
            for lib_name in ["libc.so.6", "libc.so", "libSystem.B.dylib"] {
                if let Ok(lib) = ffi::Library::open(lib_name) {
                    if let Ok(ptr) = lib.symbol("malloc") {
                        resolved = Some(ptr);
                        ffi_libs.push(lib);
                        break;
                    }
                }
            }
            resolved
        } else {
            None
        };
        #[cfg(not(unix))]
        let malloc_ptr: Option<*const u8> = if needs_malloc {
            return Err(JitError::UnsupportedOp(
                "record allocation requires a Unix-like platform".to_string(),
            ));
        } else {
            None
        };

        let mut jit_builder = JITBuilder::new(cranelift_module::default_libcall_names())?;
        for (symbol, ptr) in &extern_symbols {
            jit_builder.symbol(symbol.clone(), *ptr);
        }
        #[cfg(unix)]
        if let Some(ptr) = fmod_ptr {
            jit_builder.symbol("fmod".to_string(), ptr);
        }
        #[cfg(unix)]
        if let Some(ptr) = malloc_ptr {
            jit_builder.symbol("malloc".to_string(), ptr);
        }
        jit_builder.symbol("jit_str_concat".to_string(), jit_str_concat as *const u8);
        jit_builder.symbol("jit_str_eq".to_string(), jit_str_eq as *const u8);
        jit_builder.symbol("jit_str_const".to_string(), jit_str_const as *const u8);
        jit_builder.symbol("jit_bytes_const".to_string(), jit_bytes_const as *const u8);
        jit_builder.symbol("jit_bytes_cmp".to_string(), jit_bytes_cmp as *const u8);
        jit_builder.symbol("jit_assert".to_string(), jit_assert as *const u8);
        jit_builder.symbol("jit_bytes_index".to_string(), jit_bytes_index as *const u8);
        jit_builder.symbol("jit_bytes_slice".to_string(), jit_bytes_slice as *const u8);
        jit_builder.symbol("jit_print_int".to_string(), jit_print_int as *const u8);
        jit_builder.symbol("jit_print_float".to_string(), jit_print_float as *const u8);
        jit_builder.symbol("jit_print_bool".to_string(), jit_print_bool as *const u8);
        jit_builder.symbol("jit_print_str".to_string(), jit_print_str as *const u8);
        jit_builder.symbol("jit_print_bytes".to_string(), jit_print_bytes as *const u8);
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
        let type_info = infer_types(program)?;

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

        let mut extern_ids: BTreeMap<
            String,
            (
                cranelift_module::FuncId,
                Vec<fi_ir::ExternType>,
                fi_ir::ExternType,
            ),
        > = BTreeMap::new();
        for (_, symbol, args, ret) in &extern_calls {
            let mut sig = module.make_signature();
            for ty in args {
                match ty {
                    fi_ir::ExternType::Float => {
                        sig.params.push(AbiParam::new(types::F64));
                    }
                    fi_ir::ExternType::Bool => {
                        sig.params.push(AbiParam::new(types::I32));
                    }
                    fi_ir::ExternType::Unit => {
                        return Err(JitError::UnsupportedOp(
                            "extern unit arguments are unsupported".to_string(),
                        ));
                    }
                    _ => {
                        sig.params.push(AbiParam::new(types::I64));
                    }
                }
            }
            match ret {
                fi_ir::ExternType::Float => {
                    sig.returns.push(AbiParam::new(types::F64));
                }
                fi_ir::ExternType::Bool => {
                    sig.returns.push(AbiParam::new(types::I32));
                }
                fi_ir::ExternType::Unit => {}
                _ => {
                    sig.returns.push(AbiParam::new(types::I64));
                }
            }
            let id = module.declare_function(symbol, Linkage::Import, &sig)?;
            extern_ids.insert(symbol.clone(), (id, args.clone(), ret.clone()));
        }

        #[cfg(unix)]
        let fmod_id = if fmod_ptr.is_some() {
            let mut fmod_sig = module.make_signature();
            fmod_sig.params.push(AbiParam::new(types::F64));
            fmod_sig.params.push(AbiParam::new(types::F64));
            fmod_sig.returns.push(AbiParam::new(types::F64));
            Some(module.declare_function("fmod", Linkage::Import, &fmod_sig)?)
        } else {
            None
        };
        #[cfg(not(unix))]
        let fmod_id: Option<cranelift_module::FuncId> = None;

        #[cfg(unix)]
        let malloc_id = if malloc_ptr.is_some() {
            let mut malloc_sig = module.make_signature();
            malloc_sig.params.push(AbiParam::new(types::I64));
            malloc_sig.returns.push(AbiParam::new(types::I64));
            Some(module.declare_function("malloc", Linkage::Import, &malloc_sig)?)
        } else {
            None
        };
        #[cfg(not(unix))]
        let malloc_id: Option<cranelift_module::FuncId> = None;

        let str_concat_id = if needs_str {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            Some(module.declare_function("jit_str_concat", Linkage::Import, &sig)?)
        } else {
            None
        };

        let str_eq_id = if needs_str {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            Some(module.declare_function("jit_str_eq", Linkage::Import, &sig)?)
        } else {
            None
        };

        let str_const_id = if needs_str {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            Some(module.declare_function("jit_str_const", Linkage::Import, &sig)?)
        } else {
            None
        };

        let bytes_const_id = if needs_bytes {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            Some(module.declare_function("jit_bytes_const", Linkage::Import, &sig)?)
        } else {
            None
        };

        let bytes_cmp_id = if needs_bytes {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            Some(module.declare_function("jit_bytes_cmp", Linkage::Import, &sig)?)
        } else {
            None
        };

        let assert_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            module.declare_function("jit_assert", Linkage::Import, &sig)?
        };

        let bytes_index_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            module.declare_function("jit_bytes_index", Linkage::Import, &sig)?
        };

        let bytes_slice_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            sig.params.push(AbiParam::new(types::I64));
            sig.returns.push(AbiParam::new(types::I64));
            module.declare_function("jit_bytes_slice", Linkage::Import, &sig)?
        };

        let print_int_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            module.declare_function("jit_print_int", Linkage::Import, &sig)?
        };
        let print_float_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            module.declare_function("jit_print_float", Linkage::Import, &sig)?
        };
        let print_bool_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            module.declare_function("jit_print_bool", Linkage::Import, &sig)?
        };
        let print_str_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            module.declare_function("jit_print_str", Linkage::Import, &sig)?
        };
        let print_bytes_id = {
            let mut sig = module.make_signature();
            sig.params.push(AbiParam::new(types::I64));
            module.declare_function("jit_print_bytes", Linkage::Import, &sig)?
        };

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

            let mut func_refs: BTreeMap<String, FuncRef> = BTreeMap::new();
            for op in &func.code {
                if let Op::Call {
                    name: callee_name, ..
                } = op
                {
                    if let Some(callee_id) = func_ids.get(callee_name) {
                        let callee_ref = module.declare_func_in_func(*callee_id, &mut ctx.func);
                        func_refs.insert(callee_name.clone(), callee_ref);
                    }
                }
            }

            let mut extern_refs: BTreeMap<
                String,
                (FuncRef, Vec<fi_ir::ExternType>, fi_ir::ExternType),
            > = BTreeMap::new();
            for op in &func.code {
                if let Op::CallExtern { symbol, .. } = op {
                    if let Some((id, args, ret)) = extern_ids.get(symbol) {
                        let fref = module.declare_func_in_func(*id, &mut ctx.func);
                        extern_refs.insert(symbol.clone(), (fref, args.clone(), ret.clone()));
                    }
                }
            }

            let float_ops = match type_info.funcs.get(name) {
                Some(info) => info.float_ops.clone(),
                None => BTreeSet::new(),
            };
            let str_ops = match type_info.funcs.get(name) {
                Some(info) => info.str_ops.clone(),
                None => BTreeSet::new(),
            };
            let bytes_ops = match type_info.funcs.get(name) {
                Some(info) => info.bytes_ops.clone(),
                None => BTreeSet::new(),
            };
            let record_eq_ops = match type_info.funcs.get(name) {
                Some(info) => info.record_eq_ops.clone(),
                None => BTreeMap::new(),
            };
            let print_ops = match type_info.funcs.get(name) {
                Some(info) => info.print_ops.clone(),
                None => BTreeMap::new(),
            };

            let fmod_ref = match fmod_id {
                Some(id)
                    if float_ops
                        .iter()
                        .any(|ip| matches!(func.code.get(*ip), Some(Op::Mod))) =>
                {
                    Some(module.declare_func_in_func(id, &mut ctx.func))
                }
                _ => None,
            };

            let mut func_ctx = FunctionBuilderContext::new();

            let malloc_ref = match malloc_id {
                Some(id) => Some(module.declare_func_in_func(id, &mut ctx.func)),
                None => None,
            };

            let str_concat_ref = match str_concat_id {
                Some(id) => Some(module.declare_func_in_func(id, &mut ctx.func)),
                None => None,
            };
            let str_eq_ref = match str_eq_id {
                Some(id) => Some(module.declare_func_in_func(id, &mut ctx.func)),
                None => None,
            };
            let str_const_ref = match str_const_id {
                Some(id) => Some(module.declare_func_in_func(id, &mut ctx.func)),
                None => None,
            };
            let bytes_const_ref = match bytes_const_id {
                Some(id) => Some(module.declare_func_in_func(id, &mut ctx.func)),
                None => None,
            };
            let bytes_cmp_ref = match bytes_cmp_id {
                Some(id) => Some(module.declare_func_in_func(id, &mut ctx.func)),
                None => None,
            };
            let assert_ref = Some(module.declare_func_in_func(assert_id, &mut ctx.func));
            let bytes_index_ref = Some(module.declare_func_in_func(bytes_index_id, &mut ctx.func));
            let bytes_slice_ref = Some(module.declare_func_in_func(bytes_slice_id, &mut ctx.func));
            let print_int_ref = Some(module.declare_func_in_func(print_int_id, &mut ctx.func));
            let print_float_ref = Some(module.declare_func_in_func(print_float_id, &mut ctx.func));
            let print_bool_ref = Some(module.declare_func_in_func(print_bool_id, &mut ctx.func));
            let print_str_ref = Some(module.declare_func_in_func(print_str_id, &mut ctx.func));
            let print_bytes_ref = Some(module.declare_func_in_func(print_bytes_id, &mut ctx.func));

            let record_access = type_info
                .record_access
                .get(name)
                .cloned()
                .unwrap_or_default();

            let str_refs = StrRefs {
                concat: str_concat_ref,
                eq: str_eq_ref,
                constant: str_const_ref,
                bytes_const: bytes_const_ref,
                bytes_cmp: bytes_cmp_ref,
                assert: assert_ref,
                bytes_index: bytes_index_ref,
                bytes_slice: bytes_slice_ref,
                print_int: print_int_ref,
                print_float: print_float_ref,
                print_bool: print_bool_ref,
                print_str: print_str_ref,
                print_bytes: print_bytes_ref,
            };
            let mut translator = Translator::new(
                FunctionBuilder::new(&mut ctx.func, &mut func_ctx),
                func.slots,
                argc,
                func_refs,
                extern_refs,
                fmod_ref,
                malloc_ref,
                str_refs,
                float_ops,
                str_ops,
                bytes_ops,
                record_access,
                record_eq_ops,
                print_ops,
                type_info.record_fields.clone(),
            );
            translator.translate(&func.code)?;
            translator.finish(frontend_config);

            module.define_function(func_id, &mut ctx)?;
            module.clear_context(&mut ctx);
        }

        module.finalize_definitions()?;

        let main_id = func_ids["main"];
        Ok(Self {
            module,
            main_id,
            main_float: type_info.main_float,
            main_record: type_info.main_record,
            #[cfg(unix)]
            _ffi_libs: ffi_libs,
        })
    }

    pub fn main_returns_float(&self) -> bool {
        self.main_float
    }

    pub fn main_returns_record(&self) -> bool {
        self.main_record
    }

    pub fn run_main(&mut self) -> i64 {
        let code = self.module.get_finalized_function(self.main_id);
        let func: extern "C" fn() -> i64 = unsafe { std::mem::transmute(code) };
        func()
    }

    pub fn run_main_value(&mut self) -> MainValue {
        let bits = self.run_main();
        if self.main_float {
            MainValue::Float(f64::from_bits(bits as u64))
        } else {
            MainValue::Int(bits)
        }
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

    fn run_vm_float(source: &str) -> f64 {
        let program = compile_source(source);
        let result = run(&program, &VmOptions::default()).unwrap();
        match result {
            Value::Float(v) => v,
            _ => panic!("expected float, got {:?}", result),
        }
    }

    fn jit_float(source: &str) -> f64 {
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert!(jit.main_returns_float());
        match jit.run_main_value() {
            MainValue::Float(v) => v,
            other => panic!("expected float, got {:?}", other),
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

    #[test]
    fn jit_float_add() {
        let source = "fn main() -> float { 1.5 + 2.5 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 4.0);
    }

    #[test]
    fn jit_float_sub_mul() {
        let source = "fn main() -> float { (5.0 - 8.0) * -2.0 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 6.0);
    }

    #[test]
    fn jit_float_div() {
        let source = "fn main() -> float { 7.0 / 2.0 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 3.5);
    }

    #[test]
    fn jit_float_neg() {
        let source = "fn main() -> float { -3.5 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), -3.5);
    }

    #[test]
    fn jit_float_local() {
        let source = "fn main() -> float { let x: float = 1.25; x * 2.0 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 2.5);
    }

    #[test]
    fn jit_float_call() {
        let source = "fn half(x: float) -> float { x / 2.0 } fn main() -> float { half(5.0) }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 2.5);
    }

    #[test]
    fn jit_float_call_two_args() {
        let source =
            "fn add(x: float, y: float) -> float { x + y } fn main() -> float { add(1.5, 2.0) }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 3.5);
    }

    #[test]
    fn jit_float_call_in_expression() {
        let source =
            "fn half(x: float) -> float { x / 2.0 } fn main() -> float { half(5.0) + 0.5 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 3.0);
    }

    #[test]
    fn jit_float_identity_chain() {
        let source = "fn aaa(x: float) -> float { zzz(x) } fn zzz(x: float) -> float { x } fn main() -> float { aaa(1.5) }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 1.5);
    }

    #[test]
    fn jit_float_if() {
        let source = "fn main() -> float { if 1 < 2 { 2.5 } else { 4.5 } }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 2.5);
    }

    #[test]
    #[cfg(unix)]
    fn jit_float_mod() {
        let source = "fn main() -> float { 7.5 % 2.0 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 1.5);

        let source = "fn main() -> float { -7.5 % 2.0 }";
        assert_eq!(jit_float(source), run_vm_float(source));

        let source =
            "fn remainder(x: float, y: float) -> float { x % y } fn main() -> float { remainder(7.5, 2.0) + 0.25 }";
        assert_eq!(jit_float(source), run_vm_float(source));
        assert_eq!(jit_float(source), 1.75);
    }

    #[test]
    fn jit_float_compare() {
        let source = "fn main() -> int { if 1.5 < 2.5 { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), run_vm(source));
        assert_eq!(jit.run_main(), 1);
    }

    #[test]
    fn jit_float_display() {
        let source = "fn main() -> float { 6.0 / 2.0 }";
        let program = compile_source(source);
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main_value().to_string(), "3.0");
    }

    #[test]
    fn jit_record_int_field() {
        let source = "record Point { x: int, y: int } fn main() -> int { let p: Point = Point { x: 10, y: 20 }; p.x + p.y }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 30);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_float_field() {
        let source = "record Vec2 { x: float, y: float } fn main() -> float { let v: Vec2 = Vec2 { x: 3.0, y: 4.0 }; v.x + v.y }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert!(jit.main_returns_float());
        assert_eq!(jit.run_main_value(), MainValue::Float(7.0));
    }

    #[test]
    fn jit_record_cross_fn() {
        let source = "record Point { x: int, y: int } fn add_xy(p: Point) -> int { p.x + p.y } fn main() -> int { let p: Point = Point { x: 5, y: 7 }; add_xy(p) }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 12);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_equality_supported() {
        let source = "record Point { x: int, y: int } fn main() -> int { let a: Point = Point { x: 1, y: 2 }; let b: Point = Point { x: 1, y: 2 }; if a == b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_main_return() {
        let source = "record Point { x: int } fn main() -> Point { Point { x: 42 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        let result = jit.run_main();
        // Record is returned as pointer; verify it's non-zero (allocated)
        assert!(result != 0, "JIT should return non-zero pointer for record");
        // VM returns Value::Record, not a pointer - skip VM comparison for records
        let _ = compile_source(source);
    }

    #[test]
    fn jit_record_equality_mismatch() {
        let source = "record Point { x: int, y: int } fn main() -> int { let a: Point = Point { x: 1, y: 2 }; let b: Point = Point { x: 3, y: 4 }; if a == b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 0);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_inequality() {
        let source = "record Point { x: int, y: int } fn main() -> int { let a: Point = Point { x: 1, y: 2 }; let b: Point = Point { x: 1, y: 2 }; if a != b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 0);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_equality_single_field_diff() {
        let source = "record Point { x: int, y: int } fn main() -> int { let a: Point = Point { x: 1, y: 2 }; let b: Point = Point { x: 1, y: 99 }; if a == b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 0);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_equality_mixed_fields() {
        let source = "record Mixed { n: int, f: float } fn main() -> int { let a: Mixed = Mixed { n: 5, f: 2.5 }; let b: Mixed = Mixed { n: 5, f: 2.5 }; if a == b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_equality_string_field() {
        let source = r#"record Named { name: str, id: int } fn main() -> int { let a: Named = Named { name: "alice", id: 1 }; let b: Named = Named { name: "alice", id: 1 }; if a == b { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_equality_string_field_mismatch() {
        let source = r#"record Named { name: str, id: int } fn main() -> int { let a: Named = Named { name: "alice", id: 1 }; let b: Named = Named { name: "bob", id: 1 }; if a == b { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 0);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_equality_cross_fn() {
        let source = "record Point { x: int, y: int } fn eq(a: Point, b: Point) -> bool { a == b } fn main() -> int { let a: Point = Point { x: 7, y: 8 }; let b: Point = Point { x: 7, y: 8 }; if eq(a, b) { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_eq() {
        let source = r#"fn main() -> int { if "abc" == "abc" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_eq_mismatch() {
        let source = r#"fn main() -> int { if "abc" == "abd" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 0);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_ne() {
        let source = r#"fn main() -> int { if "abc" != "abd" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_concat() {
        let source = r#"fn main() -> int { if "foo" + "bar" == "foobar" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_concat_empty() {
        let source = r#"fn main() -> int { if "" + "" == "" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_cross_fn() {
        let source = r#"fn build() -> str { "fi" + "!" } fn main() -> int { if build() == "fi!" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    fn extern_program(
        lib: &str,
        symbol: &str,
        args: Vec<fi_ir::ExternType>,
        ret: fi_ir::ExternType,
        mut prelude: Vec<Op>,
    ) -> Program {
        prelude.push(Op::CallExtern {
            lib: lib.to_string(),
            symbol: symbol.to_string(),
            args,
            ret,
        });
        prelude.push(Op::Ret);
        let mut functions = std::collections::HashMap::new();
        functions.insert(
            "main".to_string(),
            Function {
                name: "main".to_string(),
                slots: 0,
                code: prelude,
            },
        );
        Program { functions }
    }

    #[test]
    fn jit_extern_requires_allow_ffi() {
        let program = extern_program(
            "libm.so.6",
            "fabs",
            vec![fi_ir::ExternType::Float],
            fi_ir::ExternType::Float,
            vec![Op::Push(Value::Float(-3.5))],
        );
        assert!(is_jittable(&program));
        let err = Jit::compile(&program).unwrap_err();
        assert!(err.to_string().contains("R0103"), "{}", err);
    }

    #[test]
    fn jit_extern_lib_allowlist_blocks() {
        let program = extern_program(
            "libm.so.6",
            "fabs",
            vec![fi_ir::ExternType::Float],
            fi_ir::ExternType::Float,
            vec![Op::Push(Value::Float(-3.5))],
        );
        let options = JitOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec!["other.so".to_string()],
        };
        let err = Jit::compile_with_options(&program, &options).unwrap_err();
        assert!(err.to_string().contains("R0103"), "{}", err);
    }

    #[cfg(unix)]
    fn find_system_lib(candidates: &[&str]) -> Option<String> {
        candidates
            .iter()
            .find(|name| ffi::Library::open(name).is_ok())
            .map(|name| (*name).to_string())
    }

    #[cfg(unix)]
    #[test]
    fn jit_extern_unit_argument_rejected() {
        let Some(lib) = find_system_lib(&["libm.so.6", "libm.so", "libSystem.B.dylib"]) else {
            return;
        };
        let program = extern_program(
            &lib,
            "fabs",
            vec![fi_ir::ExternType::Unit],
            fi_ir::ExternType::Float,
            vec![Op::Push(Value::Int(0))],
        );
        let options = JitOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec![lib],
        };
        let err = Jit::compile_with_options(&program, &options).unwrap_err();
        assert!(err.to_string().contains("unit arguments"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn jit_extern_int_call() {
        let Some(lib) = find_system_lib(&["libc.so.6", "libc.so", "libSystem.B.dylib"]) else {
            return;
        };
        let program = extern_program(
            &lib,
            "labs",
            vec![fi_ir::ExternType::Int],
            fi_ir::ExternType::Int,
            vec![Op::Push(Value::Int(-42))],
        );
        let options = JitOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec![lib.clone()],
        };
        let mut jit = Jit::compile_with_options(&program, &options).unwrap();
        assert_eq!(jit.run_main(), 42);
    }

    #[cfg(unix)]
    #[test]
    fn jit_extern_float_call() {
        let Some(lib) = find_system_lib(&["libm.so.6", "libm.so", "libSystem.B.dylib"]) else {
            return;
        };
        let program = extern_program(
            &lib,
            "fabs",
            vec![fi_ir::ExternType::Float],
            fi_ir::ExternType::Float,
            vec![Op::Push(Value::Float(-3.5))],
        );
        let options = JitOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec![lib.clone()],
        };
        let mut jit = Jit::compile_with_options(&program, &options).unwrap();
        assert!(jit.main_returns_float());
        assert_eq!(jit.run_main_value(), MainValue::Float(3.5));
    }

    #[cfg(unix)]
    #[test]
    fn jit_extern_two_float_args() {
        let Some(lib) = find_system_lib(&["libm.so.6", "libm.so", "libSystem.B.dylib"]) else {
            return;
        };
        let program = extern_program(
            &lib,
            "pow",
            vec![fi_ir::ExternType::Float, fi_ir::ExternType::Float],
            fi_ir::ExternType::Float,
            vec![Op::Push(Value::Float(2.0)), Op::Push(Value::Float(3.0))],
        );
        let options = JitOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec![lib.clone()],
        };
        let mut jit = Jit::compile_with_options(&program, &options).unwrap();
        assert_eq!(jit.run_main_value(), MainValue::Float(8.0));
    }

    #[cfg(unix)]
    #[test]
    fn jit_extern_bool_call() {
        let Some(lib) = find_system_lib(&["libc.so.6", "libc.so", "libSystem.B.dylib"]) else {
            return;
        };
        let program = extern_program(
            &lib,
            "isdigit",
            vec![fi_ir::ExternType::Int],
            fi_ir::ExternType::Bool,
            vec![Op::Push(Value::Int(48))],
        );
        let options = JitOptions {
            allow_ffi: true,
            ffi_allowed_libs: vec![lib.clone()],
        };
        let mut jit = Jit::compile_with_options(&program, &options).unwrap();
        assert_eq!(jit.run_main(), 1);
    }

    #[test]
    fn jit_bytes_concat_eq() {
        let source = r#"fn main() -> int { if b"fi" + b"\x00\n" == b"fi\x00\n" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_ne() {
        let source = r#"fn main() -> int { if b"fi" != b"fJ" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_lt() {
        let source = r#"fn main() -> int { if b"abc" < b"abd" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_lt_equal_prefix() {
        let source = r#"fn main() -> int { if b"abc" < b"abcd" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_gt() {
        let source = r#"fn main() -> int { if b"z" > b"a" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_ge() {
        let source = r#"fn main() -> int { if b"fi" >= b"fi" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_le() {
        let source = r#"fn main() -> int { if b"fi" <= b"fi" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_len() {
        let source = r#"fn main() -> int { bytes_len(b"fi\x00\n") }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 4);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_str_to_bytes_to_str() {
        let source =
            r#"fn main() -> int { if bytes_to_str(str_to_bytes("hi")) == "hi" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_cross_fn() {
        let source = r#"fn build() -> bytes { b"fi" + b"!" } fn main() -> int { if build() == b"fi!" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_assert_passes() {
        let source = "fn main() -> int { assert 1 < 2, \"must hold\"; 7 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 7);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_check_falls_through() {
        let source = "fn main() -> int { check 1 > 2, \"soft failure\"; 5 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 5);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_index() {
        let source = r#"fn main() -> int { let b: bytes = b"abc"; b[1] }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 98);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_index_computed() {
        let source = r#"fn main() -> int { let b: bytes = b"fi!"; b[bytes_len(b) - 1] }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 33);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_index_after_concat() {
        let source = r#"fn main() -> int { let b: bytes = b"ab" + b"cd"; b[2] }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 99);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_slice_eq() {
        let source = r#"fn main() -> int { let b: bytes = b"abcdef"; let s: bytes = b[1..4]; if s == b"bcd" { bytes_len(s) } else { -1 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 3);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_slice_clamped() {
        let source = r#"fn main() -> int { let b: bytes = b"abc"; if b[-5..100] == b"abc" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_slice_empty() {
        let source =
            r#"fn main() -> int { let b: bytes = b"abc"; if b[2..2] == b"" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_slice_reversed_is_empty() {
        let source =
            r#"fn main() -> int { let b: bytes = b"abc"; if b[4..1] == b"" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_slice_then_index() {
        let source =
            r#"fn main() -> int { let b: bytes = b"abcdef"; let s: bytes = b[1..4]; s[1] }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 99);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_bytes_slice_after_concat() {
        let source = r#"fn main() -> int { let b: bytes = b"ab" + b"cd"; let s: bytes = b[1..3]; if s == b"bc" { 1 } else { 0 } }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_nested_record_field_access() {
        let source = "record Inner { x: int, y: int } record Outer { inner: Inner, z: int } fn main() -> int { let o: Outer = Outer { inner: Inner { x: 1, y: 2 }, z: 3 }; o.inner.x + o.inner.y + o.z }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 6);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_nested_record_equality_equal() {
        let source = "record Inner { x: int, y: int } record Outer { inner: Inner, z: int } fn main() -> int { let a: Outer = Outer { inner: Inner { x: 1, y: 2 }, z: 3 }; let b: Outer = Outer { inner: Inner { x: 1, y: 2 }, z: 3 }; if a == b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_nested_record_equality_different_inner_field() {
        let source = "record Inner { x: int, y: int } record Outer { inner: Inner, z: int } fn main() -> int { let a: Outer = Outer { inner: Inner { x: 1, y: 2 }, z: 3 }; let b: Outer = Outer { inner: Inner { x: 1, y: 9 }, z: 3 }; if a == b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 0);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_nested_record_inequality() {
        let source = "record Inner { label: str, score: float } record Outer { inner: Inner, id: int } fn main() -> int { let a: Outer = Outer { inner: Inner { label: \"fi\", score: 1.5 }, id: 7 }; let b: Outer = Outer { inner: Inner { label: \"fi\", score: 2.5 }, id: 7 }; if a != b { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_nested_record_cross_fn() {
        let source = "record Inner { x: int } record Outer { inner: Inner, y: int } fn same(a: Outer, b: Outer) -> bool { a == b } fn main() -> int { let a: Outer = Outer { inner: Inner { x: 5 }, y: 6 }; let b: Outer = Outer { inner: Inner { x: 5 }, y: 6 }; if same(a, b) { 1 } else { 0 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_record_main_detected() {
        let source = "record Point { x: int } fn main() -> Point { Point { x: 42 } }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let jit = Jit::compile(&program).unwrap();
        assert!(jit.main_returns_record());
        let scalar = compile_source("fn main() -> int { 1 }");
        let jit = Jit::compile(&scalar).unwrap();
        assert!(!jit.main_returns_record());
    }

    #[test]
    fn jit_print_int() {
        let source = "fn main() -> int effects io { print(42); 9 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 9);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_print_bool() {
        let source = "fn main() -> int effects io { print(true); print(1 > 2); let flag: bool = 1 < 2; print(flag); 9 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 9);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_print_float() {
        let source = "fn main() -> int effects io { print(1.5); print(4.0); 9 }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 9);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_print_str_and_bytes() {
        let source =
            r#"fn main() -> int effects io { print("hi"); print("a" + "b"); print(b"ab"); 9 }"#;
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 9);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_print_bool_param() {
        let source = "fn show(flag: bool) -> int effects io { print(flag); 1 } fn main() -> int effects io { show(false) }";
        let program = compile_source(source);
        assert!(is_jittable(&program));
        let mut jit = Jit::compile(&program).unwrap();
        assert_eq!(jit.run_main(), 1);
        assert_eq!(jit.run_main(), run_vm(source));
    }

    #[test]
    fn jit_print_format_helpers() {
        assert_eq!(format_float(4.0), "4.0");
        assert_eq!(format_float(1.5), "1.5");
        assert_eq!(format_bytes(b"ab"), "bytes[2]{61 62}");
        assert_eq!(format_bytes(&[]), "bytes[0]{}");
        assert_eq!(format_bytes(&[0, 255]), "bytes[2]{00 ff}");
    }

    #[test]
    fn jit_assert_failure_message_returns_message() {
        let index = assert_message_index("boom");
        assert_eq!(assert_failure_message(1, index), None);
        assert_eq!(assert_failure_message(0, index), Some("boom".to_string()));
        assert_eq!(assert_message_index("boom"), index);
    }

    #[test]
    fn jit_bytes_index_bounds_check() {
        assert_eq!(bytes_index_value(b"abc", 0), Some(b'a'));
        assert_eq!(bytes_index_value(b"abc", 2), Some(b'c'));
        assert_eq!(bytes_index_value(b"abc", -1), None);
        assert_eq!(bytes_index_value(b"abc", 3), None);
        assert_eq!(bytes_index_value(b"", 0), None);
    }

    #[test]
    fn jit_slice_bounds_clamp() {
        assert_eq!(slice_bounds(3, -5, 100), (0, 3));
        assert_eq!(slice_bounds(6, 1, 4), (1, 3));
        assert_eq!(slice_bounds(3, 4, 1), (3, 0));
        assert_eq!(slice_bounds(3, 2, 2), (2, 0));
        assert_eq!(slice_bounds(3, -1, -2), (0, 0));
    }
}
