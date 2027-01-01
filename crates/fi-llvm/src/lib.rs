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
use inkwell::module::{Linkage, Module};
use inkwell::targets::{
    CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine,
};
use inkwell::types::{
    BasicMetadataTypeEnum, BasicType, BasicTypeEnum, FloatType, IntType, PointerType, StructType,
};
use inkwell::values::{BasicMetadataValueEnum, FunctionValue, IntValue, PointerValue};
use inkwell::{AddressSpace, FloatPredicate, IntPredicate};

#[derive(Clone, Debug, Default)]
pub struct ExternOptions {
    pub allow_ffi: bool,
    pub allowed_libs: Vec<String>,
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

fn collect_extern_libs(program: &Program) -> Vec<String> {
    let mut libs: Vec<String> = Vec::new();
    for func in program.functions.values() {
        for op in &func.code {
            if let Op::CallExtern { lib, .. } = op {
                if !libs.contains(lib) {
                    libs.push(lib.clone());
                }
            }
        }
    }
    libs
}

fn check_extern_permissions(
    program: &Program,
    options: &ExternOptions,
) -> Result<Vec<String>, AotError> {
    let libs = collect_extern_libs(program);
    if libs.is_empty() {
        return Ok(libs);
    }
    if !options.allow_ffi {
        return Err(AotError::UnsupportedOp(
            "R0103: extern C requires --allow-ffi".to_string(),
        ));
    }
    for lib in &libs {
        if !ffi_lib_allowed(lib, &options.allowed_libs) {
            return Err(AotError::UnsupportedOp(format!(
                "R0103: extern library `{}` is not allowed",
                lib
            )));
        }
    }
    Ok(libs)
}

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

const RUNTIME_C: &str = r#"#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    long long len;
    char *data;
} fi_string;

void fi_print_str(fi_string *value) {
    if (value->len > 0) {
        fwrite(value->data, 1, (size_t)value->len, stdout);
    }
    putchar('\n');
}

fi_string *fi_str_concat(fi_string *a, fi_string *b) {
    fi_string *out = malloc(sizeof *out);
    out->len = a->len + b->len;
    out->data = malloc((size_t)(out->len > 0 ? out->len : 1));
    if (a->len > 0) {
        memcpy(out->data, a->data, (size_t)a->len);
    }
    if (b->len > 0) {
        memcpy(out->data + a->len, b->data, (size_t)b->len);
    }
    return out;
}

long long fi_str_eq(fi_string *a, fi_string *b) {
    if (a->len != b->len) {
        return 0;
    }
    if (a->len == 0) {
        return 1;
    }
    return memcmp(a->data, b->data, (size_t)a->len) == 0;
}

void fi_print_bytes(fi_string *value) {
    printf("bytes[%lld]{", value->len);
    for (long long i = 0; i < value->len; i++) {
        if (i > 0) {
            putchar(' ');
        }
        printf("%02x", (unsigned char)value->data[i]);
    }
    printf("}\n");
}

long long fi_bytes_cmp(fi_string *a, fi_string *b) {
    long long limit = a->len < b->len ? a->len : b->len;
    int cmp = limit > 0 ? memcmp(a->data, b->data, (size_t)limit) : 0;
    if (cmp != 0) {
        return cmp < 0 ? -1 : 1;
    }
    if (a->len < b->len) {
        return -1;
    }
    if (a->len > b->len) {
        return 1;
    }
    return 0;
}

fi_string *fi_str_to_bytes(fi_string *s) {
    return s;
}

fi_string *fi_bytes_to_str(fi_string *s) {
    for (long long i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (c < 0x80) {
            continue;
        }
        if ((c & 0xE0) == 0xC0 || (c & 0xF0) == 0xE0 || (c & 0xF8) == 0xF0) {
            long long extra = (c & 0xE0) == 0xC0 ? 1 : ((c & 0xF0) == 0xE0 ? 2 : 3);
            if (i + extra >= s->len) {
                fprintf(stderr, "bytes_to_str: bytes are not valid UTF-8\n");
                exit(1);
            }
            for (long long j = 1; j <= extra; j++) {
                unsigned char cc = (unsigned char)s->data[i + j];
                if ((cc & 0xC0) != 0x80) {
                    fprintf(stderr, "bytes_to_str: bytes are not valid UTF-8\n");
                    exit(1);
                }
            }
            i += extra;
            continue;
        }
        fprintf(stderr, "bytes_to_str: bytes are not valid UTF-8\n");
        exit(1);
    }
    return s;
}

long long fi_bytes_len(fi_string *s) {
    return s->len;
}

long long fi_bytes_index(fi_string *s, long long index) {
    if (index < 0 || index >= s->len) {
        fprintf(stderr, "R0016: index out of bounds\n");
        exit(1);
    }
    return (unsigned char)s->data[index];
}

fi_string *fi_bytes_slice(fi_string *s, long long start, long long end) {
    long long start_idx = start < 0 ? 0 : (start > s->len ? s->len : start);
    long long end_idx = end < 0 ? 0 : (end > s->len ? s->len : end);
    long long len = end_idx > start_idx ? end_idx - start_idx : 0;
    fi_string *out = malloc(sizeof *out);
    out->len = len;
    out->data = malloc((size_t)(len > 0 ? len : 1));
    if (len > 0) {
        memcpy(out->data, s->data + start_idx, (size_t)len);
    }
    return out;
}

void fi_trace(const char *message) {
    printf("[trace] %s\n", message);
}

void fi_check(long long condition, const char *message) {
    if (!condition) {
        printf("[trace] %s\n", message);
    }
}

static void fi_print_double(double value) {
    if (value == trunc(value)) {
        printf("%.1f\n", value);
        return;
    }
    for (int precision = 1; precision <= 17; precision++) {
        char buffer[64];
        snprintf(buffer, sizeof buffer, "%.*g", precision, value);
        if (strtod(buffer, NULL) == value) {
            printf("%s\n", buffer);
            return;
        }
    }
    printf("%.17g\n", value);
}

void fi_print(long long value) {
    printf("%lld\n", value);
}

void fi_print_bool(long long value) {
    if (value) {
        printf("true\n");
    } else {
        printf("false\n");
    }
}

void fi_assert(long long condition, const char *message) {
    if (!condition) {
        fprintf(stderr, "R0009: %s\n", message);
        exit(1);
    }
}

void fi_print_f64(double value) {
    fi_print_double(value);
}

typedef struct {
    long long count;
    char **names;
    long long *values;
} fi_record;

void *fi_record_new(long long count, char **names, long long *values) {
    fi_record *out = malloc(sizeof *out);
    out->count = count;
    out->names = names;
    out->values = values;
    return out;
}

long long fi_record_get(void *record, const char *name) {
    fi_record *value = (fi_record *)record;
    for (long long i = 0; i < value->count; i++) {
        if (strcmp(value->names[i], name) == 0) {
            return value->values[i];
        }
    }
    fprintf(stderr, "R0012: record has no field `%s`\n", name);
    exit(1);
}
"#;

#[derive(Clone, Copy)]
enum MainKind {
    Int,
    Float,
    Bool,
    Unit,
}

fn runtime_source(kind: MainKind) -> String {
    let main = match kind {
        MainKind::Float => {
            "extern double fi_main(void);

int main(void) {
    fi_print_double(fi_main());
    return 0;
}
"
        }
        MainKind::Bool => {
            "extern long long fi_main(void);

int main(void) {
    fi_print_bool(fi_main());
    return 0;
}
"
        }
        MainKind::Unit => {
            "extern long long fi_main(void);

int main(void) {
    fi_main();
    return 0;
}
"
        }
        MainKind::Int => {
            "extern long long fi_main(void);

int main(void) {
    printf(\"%lld\\n\", fi_main());
    return 0;
}
"
        }
    };
    format!("{}{}", RUNTIME_C, main)
}

pub fn compile_executable(program: &Program, output: &Path) -> Result<(), AotError> {
    compile_executable_with_options(program, output, &ExternOptions::default())
}

pub fn compile_executable_with_options(
    program: &Program,
    output: &Path,
    extern_options: &ExternOptions,
) -> Result<(), AotError> {
    let extern_libs = check_extern_permissions(program, extern_options)?;
    let dir = temp_dir();
    fs::create_dir_all(&dir).map_err(|e| AotError::Io(e.to_string()))?;
    let object = dir.join("program.o");
    let stub = dir.join("runtime.c");
    let main_kind = infer_types(program)?
        .funcs
        .get("main")
        .map(|info| match info.ret {
            Ty::Float => MainKind::Float,
            Ty::Bool => MainKind::Bool,
            Ty::Unit | Ty::Record(_) => MainKind::Unit,
            _ => MainKind::Int,
        })
        .unwrap_or(MainKind::Int);

    if let Err(error) = compile_object(program, &object) {
        let _ = fs::remove_dir_all(&dir);
        return Err(error);
    }
    fs::write(&stub, runtime_source(main_kind)).map_err(|e| AotError::Io(e.to_string()))?;

    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let mut cmd = Command::new(&cc);
    cmd.arg("-O2").arg(&stub).arg(&object).arg("-lm");
    let mut rpaths = Vec::new();
    for lib in &extern_libs {
        let path = std::path::Path::new(lib);
        if path.is_file() {
            let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            cmd.arg(&abs);
            if let Some(parent) = abs.parent() {
                let rpath = parent.to_string_lossy().to_string();
                if !rpaths.contains(&rpath) {
                    rpaths.push(rpath);
                }
            }
        } else {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.strip_prefix("lib").unwrap_or(s).to_string())
                .map(|s| s.split('.').next().unwrap_or("").to_string())
                .unwrap_or_else(|| lib.clone());
            cmd.arg(format!("-l{}", name));
        }
    }
    for rpath in &rpaths {
        cmd.arg(format!("-Wl,-rpath,{}", rpath));
    }
    let status = cmd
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
    let f64_type = context.f64_type();
    let void_type = context.void_type();
    let i8_ptr_type = context.i8_type().ptr_type(AddressSpace::default());
    let string_type = context.struct_type(&[i64_type.into(), i8_ptr_type.into()], false);
    let string_ptr_type = string_type.ptr_type(AddressSpace::default());

    let print_type = void_type.fn_type(&[i64_type.into()], false);
    let print_fn = module.add_function("fi_print", print_type, None);
    let print_bool_type = void_type.fn_type(&[i64_type.into()], false);
    let print_bool_fn = module.add_function("fi_print_bool", print_bool_type, None);
    let assert_type = void_type.fn_type(&[i64_type.into(), i8_ptr_type.into()], false);
    let assert_fn = module.add_function("fi_assert", assert_type, None);
    let print_f64_type = void_type.fn_type(&[f64_type.into()], false);
    let print_f64_fn = module.add_function("fi_print_f64", print_f64_type, None);
    let print_str_type = void_type.fn_type(&[string_ptr_type.into()], false);
    let print_str_fn = module.add_function("fi_print_str", print_str_type, None);
    let str_concat_type =
        string_ptr_type.fn_type(&[string_ptr_type.into(), string_ptr_type.into()], false);
    let str_concat_fn = module.add_function("fi_str_concat", str_concat_type, None);
    let str_eq_type = i64_type.fn_type(&[string_ptr_type.into(), string_ptr_type.into()], false);
    let str_eq_fn = module.add_function("fi_str_eq", str_eq_type, None);
    let print_bytes_type = void_type.fn_type(&[string_ptr_type.into()], false);
    let print_bytes_fn = module.add_function("fi_print_bytes", print_bytes_type, None);
    let bytes_cmp_type = i64_type.fn_type(&[string_ptr_type.into(), string_ptr_type.into()], false);
    let bytes_cmp_fn = module.add_function("fi_bytes_cmp", bytes_cmp_type, None);

    let arities = infer_arities(program)?;
    let type_info = infer_types(program)?;
    let mut names: Vec<&String> = program.functions.keys().collect();
    names.sort();

    let mut extern_fns: BTreeMap<String, FunctionValue> = BTreeMap::new();
    for func in program.functions.values() {
        for op in &func.code {
            if let Op::CallExtern {
                symbol, args, ret, ..
            } = op
            {
                if !extern_fns.contains_key(symbol.as_str()) {
                    let mut param_types: Vec<BasicMetadataTypeEnum> =
                        Vec::with_capacity(args.len());
                    for t in args {
                        param_types.push(match t {
                            fi_ir::ExternType::Float => f64_type.into(),
                            fi_ir::ExternType::Bool => context.i32_type().into(),
                            fi_ir::ExternType::Int => i64_type.into(),
                            fi_ir::ExternType::Unit => {
                                return Err(AotError::UnsupportedOp(
                                    "extern unit arguments are unsupported".to_string(),
                                ))
                            }
                        });
                    }
                    let fn_type = match ret {
                        fi_ir::ExternType::Float => f64_type.fn_type(&param_types, false),
                        fi_ir::ExternType::Bool => context.i32_type().fn_type(&param_types, false),
                        fi_ir::ExternType::Unit => void_type.fn_type(&param_types, false),
                        _ => i64_type.fn_type(&param_types, false),
                    };
                    let f = module.add_function(symbol, fn_type, None);
                    extern_fns.insert(symbol.clone(), f);
                }
            }
        }
    }

    let mut symbols: BTreeMap<String, FunctionValue> = BTreeMap::new();
    for (index, name) in names.iter().enumerate() {
        let argc = *arities.get(name.as_str()).unwrap_or(&0);
        let info = type_info
            .funcs
            .get(name.as_str())
            .ok_or_else(|| AotError::UnsupportedOp(format!("unknown function {}", name)))?;
        let params: Vec<BasicMetadataTypeEnum> = (0..argc)
            .map(|i| {
                let ty = info.slots.get(i as usize).copied().unwrap_or(Ty::Int);
                llvm_type(ty, i64_type, f64_type, string_ptr_type).into()
            })
            .collect();
        let fn_type =
            llvm_type(info.ret, i64_type, f64_type, string_ptr_type).fn_type(&params, false);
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

    let str_to_bytes_type = string_ptr_type.fn_type(&[string_ptr_type.into()], false);
    let str_to_bytes_fn = module.add_function("fi_str_to_bytes", str_to_bytes_type, None);
    symbols.insert("str_to_bytes".to_string(), str_to_bytes_fn);

    let bytes_to_str_type = string_ptr_type.fn_type(&[string_ptr_type.into()], false);
    let bytes_to_str_fn = module.add_function("fi_bytes_to_str", bytes_to_str_type, None);
    symbols.insert("bytes_to_str".to_string(), bytes_to_str_fn);

    let bytes_len_type = i64_type.fn_type(&[string_ptr_type.into()], false);
    let bytes_len_fn = module.add_function("fi_bytes_len", bytes_len_type, None);
    symbols.insert("bytes_len".to_string(), bytes_len_fn);
    let bytes_index_type = i64_type.fn_type(&[string_ptr_type.into(), i64_type.into()], false);
    let bytes_index_fn = module.add_function("fi_bytes_index", bytes_index_type, None);
    let bytes_slice_type = string_ptr_type.fn_type(
        &[string_ptr_type.into(), i64_type.into(), i64_type.into()],
        false,
    );
    let bytes_slice_fn = module.add_function("fi_bytes_slice", bytes_slice_type, None);
    let trace_type = void_type.fn_type(&[i8_ptr_type.into()], false);
    let trace_fn = module.add_function("fi_trace", trace_type, None);
    let check_type = void_type.fn_type(&[i64_type.into(), i8_ptr_type.into()], false);
    let check_fn = module.add_function("fi_check", check_type, None);

    let record_new_type = i8_ptr_type.fn_type(
        &[
            i64_type.into(),
            i8_ptr_type.ptr_type(AddressSpace::default()).into(),
            i64_type.ptr_type(AddressSpace::default()).into(),
        ],
        false,
    );
    let record_new_fn = module.add_function("fi_record_new", record_new_type, None);
    let record_get_type = i64_type.fn_type(&[i8_ptr_type.into(), i8_ptr_type.into()], false);
    let record_get_fn = module.add_function("fi_record_get", record_get_type, None);

    for (name, function) in &program.functions {
        let llvm_fn = symbols[name];
        let argc = *arities.get(name).unwrap_or(&0);
        let info = &type_info.funcs[name];
        let starts = &type_info.starts[name];
        let translator = Translator {
            context: &context,
            module: &module,
            builder: &builder,
            i64_type,
            i32_type: context.i32_type(),
            f64_type,
            i8_ptr_type,
            print_fn,
            print_bool_fn,
            assert_fn,
            print_f64_fn,
            print_str_fn,
            print_bytes_fn,
            str_concat_fn,
            str_eq_fn,
            bytes_cmp_fn,
            bytes_index_fn,
            bytes_slice_fn,
            trace_fn,
            check_fn,
            record_new_fn,
            record_get_fn,
            string_type,
            string_ptr_type,
            symbols: &symbols,
            func_types: &type_info.funcs,
            extern_fns: &extern_fns,
            schemas: &type_info.schemas,
            record_fields: &type_info.record_fields,
        };
        translator.translate(llvm_fn, function, argc, info, starts)?;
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
    module: &'map Module<'ctx>,
    builder: &'map Builder<'ctx>,
    i64_type: IntType<'ctx>,
    i32_type: IntType<'ctx>,
    f64_type: FloatType<'ctx>,
    i8_ptr_type: PointerType<'ctx>,
    print_fn: FunctionValue<'ctx>,
    print_bool_fn: FunctionValue<'ctx>,
    assert_fn: FunctionValue<'ctx>,
    print_f64_fn: FunctionValue<'ctx>,
    print_str_fn: FunctionValue<'ctx>,
    print_bytes_fn: FunctionValue<'ctx>,
    str_concat_fn: FunctionValue<'ctx>,
    str_eq_fn: FunctionValue<'ctx>,
    bytes_cmp_fn: FunctionValue<'ctx>,
    bytes_index_fn: FunctionValue<'ctx>,
    bytes_slice_fn: FunctionValue<'ctx>,
    trace_fn: FunctionValue<'ctx>,
    check_fn: FunctionValue<'ctx>,
    record_new_fn: FunctionValue<'ctx>,
    record_get_fn: FunctionValue<'ctx>,
    string_type: StructType<'ctx>,
    string_ptr_type: PointerType<'ctx>,
    symbols: &'map BTreeMap<String, FunctionValue<'ctx>>,
    func_types: &'map BTreeMap<String, FuncTypes>,
    extern_fns: &'map BTreeMap<String, FunctionValue<'ctx>>,
    schemas: &'map RecordSchemas,
    record_fields: &'map Vec<Vec<Ty>>,
}

fn llvm_type<'ctx>(
    ty: Ty,
    i64_type: IntType<'ctx>,
    f64_type: FloatType<'ctx>,
    string_ptr_type: PointerType<'ctx>,
) -> BasicTypeEnum<'ctx> {
    match ty {
        Ty::Float => f64_type.into(),
        Ty::Str | Ty::Bytes => string_ptr_type.into(),
        Ty::Unknown | Ty::Int | Ty::Bool | Ty::Unit | Ty::Record(_) => i64_type.into(),
    }
}

impl<'ctx, 'map> Translator<'ctx, 'map> {
    fn translate(
        &self,
        llvm_fn: FunctionValue<'ctx>,
        function: &IrFunction,
        argc: u16,
        info: &FuncTypes,
        starts: &BTreeMap<usize, Vec<Ty>>,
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
                let param = llvm_fn.get_nth_param(slot as u32).ok_or_else(|| {
                    AotError::UnsupportedOp(format!("missing parameter {}", slot))
                })?;
                match info.slots.get(slot).copied() {
                    Some(Ty::Float) => self
                        .builder
                        .build_bitcast(param.into_float_value(), self.i64_type, "pbits")
                        .into_int_value(),
                    Some(Ty::Str) | Some(Ty::Bytes) => self.builder.build_ptr_to_int(
                        param.into_pointer_value(),
                        self.i64_type,
                        "pbits",
                    ),
                    _ => param.into_int_value(),
                }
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
        let mut stack_tys: Vec<Ty> = Vec::new();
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
                if let Some(types) = starts.get(&ip) {
                    stack_tys = types.clone();
                }
                terminated = false;
            } else if terminated {
                let orphan = self
                    .context
                    .append_basic_block(llvm_fn, &format!("dead{}", ip));
                self.builder.position_at_end(orphan);
                stack_tys.clear();
                terminated = false;
            }

            match op {
                Op::Push(IrValue::Int(value)) => {
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Int,
                        self.i64_type.const_int(*value as u64, true),
                    )?;
                }
                Op::Push(IrValue::Bool(value)) => {
                    let raw = if *value { 1 } else { 0 };
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Bool,
                        self.i64_type.const_int(raw, false),
                    )?;
                }
                Op::Push(IrValue::Unit) => {
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Unit,
                        self.i64_type.const_int(0, false),
                    )?;
                }
                Op::Push(IrValue::Float(value)) => {
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Float,
                        self.i64_type.const_int(value.to_bits(), false),
                    )?;
                }
                Op::Push(IrValue::Str(value)) => {
                    let bits = self.bytes_literal(value.as_bytes());
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Str,
                        bits,
                    )?;
                }
                Op::Push(IrValue::Bytes(value)) => {
                    let bits = self.bytes_literal(value);
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Bytes,
                        bits,
                    )?;
                }
                Op::Push(value) => {
                    return Err(AotError::UnsupportedOp(format!("{:?}", value)));
                }
                Op::Load(slot) => {
                    let ptr = *slot_ptrs.get(*slot as usize).ok_or_else(|| {
                        AotError::UnsupportedOp(format!("slot {} out of range", slot))
                    })?;
                    let value = self.builder.build_load(ptr, "load").into_int_value();
                    let ty = info.slots.get(*slot as usize).copied().unwrap_or(Ty::Int);
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        ty,
                        value,
                    )?;
                }
                Op::Store(slot) => {
                    let (_, value) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let ptr = *slot_ptrs.get(*slot as usize).ok_or_else(|| {
                        AotError::UnsupportedOp(format!("slot {} out of range", slot))
                    })?;
                    self.builder.build_store(ptr, value);
                }
                Op::Pop => {
                    pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                }
                Op::Add => {
                    if info.str_ops.contains(&ip) {
                        str_binop(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.str_concat_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                        )?;
                    } else {
                        arith_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            ArithKind::Add,
                        )?;
                    }
                }
                Op::Sub => arith_binop(
                    self.builder,
                    self.i64_type,
                    self.f64_type,
                    &info.float_ops,
                    &stack_ptrs,
                    &mut depth,
                    &mut stack_tys,
                    ip,
                    ArithKind::Sub,
                )?,
                Op::Mul => arith_binop(
                    self.builder,
                    self.i64_type,
                    self.f64_type,
                    &info.float_ops,
                    &stack_ptrs,
                    &mut depth,
                    &mut stack_tys,
                    ip,
                    ArithKind::Mul,
                )?,
                Op::Div => arith_binop(
                    self.builder,
                    self.i64_type,
                    self.f64_type,
                    &info.float_ops,
                    &stack_ptrs,
                    &mut depth,
                    &mut stack_tys,
                    ip,
                    ArithKind::Div,
                )?,
                Op::Mod => arith_binop(
                    self.builder,
                    self.i64_type,
                    self.f64_type,
                    &info.float_ops,
                    &stack_ptrs,
                    &mut depth,
                    &mut stack_tys,
                    ip,
                    ArithKind::Rem,
                )?,
                Op::Neg => {
                    let (ty, value) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    if info.float_ops.contains(&ip) {
                        let float = self
                            .builder
                            .build_bitcast(value, self.f64_type, "asf64")
                            .into_float_value();
                        let neg = self.builder.build_float_neg(float, "fneg");
                        let bits = self
                            .builder
                            .build_bitcast(neg, self.i64_type, "asbits")
                            .into_int_value();
                        push(
                            self.builder,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            Ty::Float,
                            bits,
                        )?;
                    } else {
                        let neg = self.builder.build_int_neg(value, "neg");
                        push(
                            self.builder,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            ty,
                            neg,
                        )?;
                    }
                }
                Op::Not => {
                    let (_, value) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let zero = self.i64_type.const_int(0, false);
                    let cmp = self
                        .builder
                        .build_int_compare(IntPredicate::EQ, value, zero, "not");
                    let flag = self.builder.build_int_z_extend(cmp, self.i64_type, "notz");
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Bool,
                        flag,
                    )?;
                }
                Op::Eq => {
                    if let Some(&record_idx) = info.record_eq_ops.get(&ip) {
                        self.record_eq_op(
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            record_idx,
                            false,
                        )?;
                    } else if info.str_cmp_ops.contains(&ip) {
                        str_cmp(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.str_eq_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            false,
                        )?;
                    } else {
                        cmp_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Eq,
                        )?;
                    }
                }
                Op::Ne => {
                    if let Some(&record_idx) = info.record_eq_ops.get(&ip) {
                        self.record_eq_op(
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            record_idx,
                            true,
                        )?;
                    } else if info.str_cmp_ops.contains(&ip) {
                        str_cmp(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.str_eq_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            true,
                        )?;
                    } else {
                        cmp_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Ne,
                        )?;
                    }
                }
                Op::Lt => {
                    if info.bytes_ord_ops.contains(&ip) {
                        bytes_ord(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.bytes_cmp_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Lt,
                        )?;
                    } else {
                        cmp_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Lt,
                        )?;
                    }
                }
                Op::Le => {
                    if info.bytes_ord_ops.contains(&ip) {
                        bytes_ord(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.bytes_cmp_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Le,
                        )?;
                    } else {
                        cmp_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Le,
                        )?;
                    }
                }
                Op::Gt => {
                    if info.bytes_ord_ops.contains(&ip) {
                        bytes_ord(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.bytes_cmp_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Gt,
                        )?;
                    } else {
                        cmp_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Gt,
                        )?;
                    }
                }
                Op::Ge => {
                    if info.bytes_ord_ops.contains(&ip) {
                        bytes_ord(
                            self.builder,
                            self.i64_type,
                            self.string_ptr_type,
                            self.bytes_cmp_fn,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Ge,
                        )?;
                    } else {
                        cmp_binop(
                            self.builder,
                            self.i64_type,
                            self.f64_type,
                            &info.float_ops,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            CmpKind::Ge,
                        )?;
                    }
                }
                Op::And => bool_binop(
                    self.builder,
                    &stack_ptrs,
                    &mut depth,
                    &mut stack_tys,
                    ip,
                    |b, l, r| b.build_and(l, r, "and"),
                )?,
                Op::Or => bool_binop(
                    self.builder,
                    &stack_ptrs,
                    &mut depth,
                    &mut stack_tys,
                    ip,
                    |b, l, r| b.build_or(l, r, "or"),
                )?,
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
                    let (_, condition) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let zero = self.i64_type.const_int(0, false);
                    let is_zero =
                        self.builder
                            .build_int_compare(IntPredicate::EQ, condition, zero, "jf");
                    self.builder
                        .build_conditional_branch(is_zero, blocks[target], fallthrough);
                    terminated = true;
                }
                Op::Assert { message } => {
                    let (_, condition) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let message = self.builder.build_global_string_ptr(message, "assertmsg");
                    self.builder.build_call(
                        self.assert_fn,
                        &[condition.into(), message.as_pointer_value().into()],
                        "",
                    );
                }
                Op::Index => {
                    let (_, index) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let (_, bytes) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let bytes =
                        self.builder
                            .build_int_to_ptr(bytes, self.string_ptr_type, "indexbytes");
                    let call = self.builder.build_call(
                        self.bytes_index_fn,
                        &[bytes.into(), index.into()],
                        "byteindex",
                    );
                    let value = match call.try_as_basic_value().left() {
                        Some(value) => value.into_int_value(),
                        None => self.i64_type.const_int(0, false),
                    };
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Int,
                        value,
                    )?;
                }
                Op::Slice => {
                    let (_, end) = pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let (_, start) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let (_, bytes) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let bytes =
                        self.builder
                            .build_int_to_ptr(bytes, self.string_ptr_type, "slicebytes");
                    let call = self.builder.build_call(
                        self.bytes_slice_fn,
                        &[bytes.into(), start.into(), end.into()],
                        "byteslice",
                    );
                    let value = match call.try_as_basic_value().left() {
                        Some(value) => self.builder.build_ptr_to_int(
                            value.into_pointer_value(),
                            self.i64_type,
                            "slicebits",
                        ),
                        None => self.i64_type.const_int(0, false),
                    };
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Bytes,
                        value,
                    )?;
                }
                Op::Trace(message) => {
                    let message = self
                        .builder
                        .build_global_string_ptr(message, "tracemessage");
                    self.builder.build_call(
                        self.trace_fn,
                        &[message.as_pointer_value().into()],
                        "",
                    );
                }
                Op::Check { message } => {
                    let (_, condition) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let message = self
                        .builder
                        .build_global_string_ptr(message, "checkmessage");
                    self.builder.build_call(
                        self.check_fn,
                        &[condition.into(), message.as_pointer_value().into()],
                        "",
                    );
                }
                Op::MakeRecord { name, fields } => {
                    let record_idx = self.schemas.index_of(name).ok_or_else(|| {
                        AotError::UnsupportedOp(format!("unknown record type {}", name))
                    })?;
                    let count = fields.len();
                    let mut values = Vec::with_capacity(count);
                    for _ in 0..count {
                        let (_, value) =
                            pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                        values.push(value);
                    }
                    values.reverse();

                    let mut name_values: Vec<PointerValue<'ctx>> = Vec::with_capacity(count);
                    for field in fields {
                        let global = self.builder.build_global_string_ptr(field, "field");
                        name_values.push(global.as_pointer_value());
                    }

                    let i8_ptr_ptr_type = self.i8_ptr_type.ptr_type(AddressSpace::default());
                    let names_array_type = self.i8_ptr_type.array_type(count as u32);
                    let names_alloca = self
                        .builder
                        .build_alloca(names_array_type, &format!("names{}", ip));
                    let names_const = self.i8_ptr_type.const_array(&name_values);
                    self.builder.build_store(names_alloca, names_const);
                    let names_ptr =
                        self.builder
                            .build_pointer_cast(names_alloca, i8_ptr_ptr_type, "names_ptr");

                    let values_array_type = self.i64_type.array_type(count as u32);
                    let values_alloca = self
                        .builder
                        .build_alloca(values_array_type, &format!("values{}", ip));
                    for (index, value) in values.iter().enumerate() {
                        let slot_ptr = unsafe {
                            self.builder.build_in_bounds_gep(
                                values_alloca,
                                &[
                                    self.i64_type.const_int(0, false),
                                    self.i64_type.const_int(index as u64, false),
                                ],
                                &format!("value{}", index),
                            )
                        };
                        self.builder.build_store(slot_ptr, *value);
                    }
                    let values_ptr = self.builder.build_pointer_cast(
                        values_alloca,
                        self.i64_type.ptr_type(AddressSpace::default()),
                        "values_ptr",
                    );

                    let count_value = self.i64_type.const_int(count as u64, false);
                    let call = self.builder.build_call(
                        self.record_new_fn,
                        &[count_value.into(), names_ptr.into(), values_ptr.into()],
                        "",
                    );

                    let record = call.try_as_basic_value().left().ok_or(AotError::NoReturn)?;
                    let record_bits = self.builder.build_ptr_to_int(
                        record.into_pointer_value(),
                        self.i64_type,
                        "recbits",
                    );
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        Ty::Record(record_idx),
                        record_bits,
                    )?;
                }
                Op::GetField(name) => {
                    let (record_ty, record_bits) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    let field_ty = match record_ty {
                        Ty::Record(idx) => {
                            let fi = self.schemas.field_index(idx, name).ok_or_else(|| {
                                AotError::UnsupportedOp(format!(
                                    "unknown field {} on record {}",
                                    name, idx
                                ))
                            })?;
                            self.record_fields
                                .get(idx as usize)
                                .and_then(|v| v.get(fi))
                                .copied()
                                .unwrap_or(Ty::Unknown)
                        }
                        _ => Ty::Unknown,
                    };
                    let record =
                        self.builder
                            .build_int_to_ptr(record_bits, self.i8_ptr_type, "recptr");
                    let name_ptr = self.builder.build_global_string_ptr(name, "getfieldname");
                    let call = self.builder.build_call(
                        self.record_get_fn,
                        &[record.into(), name_ptr.as_pointer_value().into()],
                        "get",
                    );
                    let value = call.try_as_basic_value().left().ok_or(AotError::NoReturn)?;
                    push(
                        self.builder,
                        &stack_ptrs,
                        &mut depth,
                        &mut stack_tys,
                        ip,
                        field_ty,
                        value.into_int_value(),
                    )?;
                }
                Op::Call { name, argc } => {
                    if name.as_str() == "print" {
                        if *argc != 1 {
                            return Err(AotError::UnsupportedOp(format!(
                                "print expects 1 argument, got {}",
                                argc
                            )));
                        }
                        let (ty, argument) =
                            pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                        match ty {
                            Ty::Bool => {
                                self.builder
                                    .build_call(self.print_bool_fn, &[argument.into()], "");
                            }
                            Ty::Float => {
                                let float = self
                                    .builder
                                    .build_bitcast(argument, self.f64_type, "asf64")
                                    .into_float_value();
                                self.builder
                                    .build_call(self.print_f64_fn, &[float.into()], "");
                            }
                            Ty::Str => {
                                let string = self.builder.build_int_to_ptr(
                                    argument,
                                    self.string_ptr_type,
                                    "asstr",
                                );
                                self.builder
                                    .build_call(self.print_str_fn, &[string.into()], "");
                            }
                            Ty::Bytes => {
                                let bytes = self.builder.build_int_to_ptr(
                                    argument,
                                    self.string_ptr_type,
                                    "asbytes",
                                );
                                self.builder
                                    .build_call(self.print_bytes_fn, &[bytes.into()], "");
                            }
                            _ => {
                                self.builder
                                    .build_call(self.print_fn, &[argument.into()], "");
                            }
                        }
                        push(
                            self.builder,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                            Ty::Unit,
                            self.i64_type.const_int(0, false),
                        )?;
                    } else {
                        let callee = self.symbols.get(name).ok_or_else(|| {
                            AotError::UnsupportedOp(format!("unknown function {}", name))
                        })?;
                        let callee_info = self.func_types.get(name).ok_or_else(|| {
                            AotError::UnsupportedOp(format!("unknown function {}", name))
                        })?;
                        let mut args: Vec<(Ty, IntValue<'ctx>)> =
                            Vec::with_capacity(*argc as usize);
                        for _ in 0..*argc {
                            args.push(pop(
                                self.builder,
                                &stack_ptrs,
                                &mut depth,
                                &mut stack_tys,
                                ip,
                            )?);
                        }
                        args.reverse();
                        let mut llvm_args: Vec<BasicMetadataValueEnum> =
                            Vec::with_capacity(args.len());
                        for (i, (_, bits)) in args.iter().enumerate() {
                            let expected = callee_info.slots.get(i).copied().unwrap_or(Ty::Int);
                            match expected {
                                Ty::Float => {
                                    let float = self
                                        .builder
                                        .build_bitcast(*bits, self.f64_type, "argf64")
                                        .into_float_value();
                                    llvm_args.push(float.into());
                                }
                                Ty::Str | Ty::Bytes => {
                                    let string = self.builder.build_int_to_ptr(
                                        *bits,
                                        self.string_ptr_type,
                                        "argstr",
                                    );
                                    llvm_args.push(string.into());
                                }
                                _ => {
                                    llvm_args.push((*bits).into());
                                }
                            }
                        }
                        let call = self.builder.build_call(*callee, &llvm_args, "call");
                        match callee_info.ret {
                            Ty::Float => {
                                let float = match call.try_as_basic_value().left() {
                                    Some(value) => value.into_float_value(),
                                    None => self.f64_type.const_float(0.0),
                                };
                                let bits = self
                                    .builder
                                    .build_bitcast(float, self.i64_type, "retbits")
                                    .into_int_value();
                                push(
                                    self.builder,
                                    &stack_ptrs,
                                    &mut depth,
                                    &mut stack_tys,
                                    ip,
                                    Ty::Float,
                                    bits,
                                )?;
                            }
                            Ty::Str | Ty::Bytes => {
                                let string = match call.try_as_basic_value().left() {
                                    Some(value) => value.into_pointer_value(),
                                    None => self.string_ptr_type.const_null(),
                                };
                                let bits =
                                    self.builder
                                        .build_ptr_to_int(string, self.i64_type, "retbits");
                                push(
                                    self.builder,
                                    &stack_ptrs,
                                    &mut depth,
                                    &mut stack_tys,
                                    ip,
                                    callee_info.ret,
                                    bits,
                                )?;
                            }
                            Ty::Unit => {
                                let value = self.i64_type.const_int(0, false);
                                push(
                                    self.builder,
                                    &stack_ptrs,
                                    &mut depth,
                                    &mut stack_tys,
                                    ip,
                                    Ty::Unit,
                                    value,
                                )?;
                            }
                            _ => {
                                let value = match call.try_as_basic_value().left() {
                                    Some(value) => value.into_int_value(),
                                    None => self.i64_type.const_int(0, false),
                                };
                                push(
                                    self.builder,
                                    &stack_ptrs,
                                    &mut depth,
                                    &mut stack_tys,
                                    ip,
                                    Ty::Int,
                                    value,
                                )?;
                            }
                        }
                    }
                }
                Op::CallExtern {
                    symbol,
                    args: arg_tys,
                    ret,
                    ..
                } => {
                    let extern_fn = self.extern_fns.get(symbol.as_str()).ok_or_else(|| {
                        AotError::UnsupportedOp(format!(
                            "extern function `{}` not declared",
                            symbol
                        ))
                    })?;
                    let mut args: Vec<(Ty, IntValue<'ctx>)> = Vec::with_capacity(arg_tys.len());
                    for _ in arg_tys {
                        args.push(pop(
                            self.builder,
                            &stack_ptrs,
                            &mut depth,
                            &mut stack_tys,
                            ip,
                        )?);
                    }
                    args.reverse();
                    let mut llvm_args: Vec<BasicMetadataValueEnum> = Vec::with_capacity(args.len());
                    for (i, (_, bits)) in args.iter().enumerate() {
                        let expected = arg_tys.get(i).cloned().unwrap_or(fi_ir::ExternType::Int);
                        match expected {
                            fi_ir::ExternType::Float => {
                                let float = self
                                    .builder
                                    .build_bitcast(*bits, self.f64_type, "argf64")
                                    .into_float_value();
                                llvm_args.push(float.into());
                            }
                            fi_ir::ExternType::Bool => {
                                let bool_val =
                                    self.builder.build_int_cast(*bits, self.i32_type, "argbool");
                                llvm_args.push(bool_val.into());
                            }
                            fi_ir::ExternType::Unit => {
                                return Err(AotError::UnsupportedOp(
                                    "extern unit arguments are unsupported".to_string(),
                                ));
                            }
                            _ => {
                                llvm_args.push((*bits).into());
                            }
                        }
                    }
                    let call = self.builder.build_call(*extern_fn, &llvm_args, "call");
                    match ret {
                        fi_ir::ExternType::Float => {
                            let float = match call.try_as_basic_value().left() {
                                Some(value) => value.into_float_value(),
                                None => self.f64_type.const_float(0.0),
                            };
                            let bits = self
                                .builder
                                .build_bitcast(float, self.i64_type, "retbits")
                                .into_int_value();
                            push(
                                self.builder,
                                &stack_ptrs,
                                &mut depth,
                                &mut stack_tys,
                                ip,
                                Ty::Float,
                                bits,
                            )?;
                        }
                        fi_ir::ExternType::Unit => {
                            push(
                                self.builder,
                                &stack_ptrs,
                                &mut depth,
                                &mut stack_tys,
                                ip,
                                Ty::Unit,
                                self.i64_type.const_int(0, false),
                            )?;
                        }
                        fi_ir::ExternType::Bool => {
                            let value = match call.try_as_basic_value().left() {
                                Some(value) => value.into_int_value(),
                                None => self.i32_type.const_int(0, false),
                            };
                            let zero = self.i32_type.const_int(0, false);
                            let cmp = self.builder.build_int_compare(
                                IntPredicate::NE,
                                value,
                                zero,
                                "retboolcmp",
                            );
                            let extended =
                                self.builder
                                    .build_int_z_extend(cmp, self.i64_type, "retbool");
                            push(
                                self.builder,
                                &stack_ptrs,
                                &mut depth,
                                &mut stack_tys,
                                ip,
                                Ty::Bool,
                                extended,
                            )?;
                        }
                        _ => {
                            let value = match call.try_as_basic_value().left() {
                                Some(value) => value.into_int_value(),
                                None => self.i64_type.const_int(0, false),
                            };
                            push(
                                self.builder,
                                &stack_ptrs,
                                &mut depth,
                                &mut stack_tys,
                                ip,
                                Ty::Int,
                                value,
                            )?;
                        }
                    }
                }
                Op::Ret => {
                    let (ty, value) =
                        pop(self.builder, &stack_ptrs, &mut depth, &mut stack_tys, ip)?;
                    if matches!(ty, Ty::Str | Ty::Bytes) || matches!(info.ret, Ty::Str | Ty::Bytes)
                    {
                        let string =
                            self.builder
                                .build_int_to_ptr(value, self.string_ptr_type, "asstr");
                        self.builder.build_return(Some(&string));
                    } else if ty == Ty::Float || info.ret == Ty::Float {
                        let float = self
                            .builder
                            .build_bitcast(value, self.f64_type, "asf64")
                            .into_float_value();
                        self.builder.build_return(Some(&float));
                    } else {
                        self.builder.build_return(Some(&value));
                    }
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

    #[allow(clippy::too_many_arguments)]
    fn record_eq_op(
        &self,
        stack_ptrs: &[PointerValue<'ctx>],
        depth: &mut usize,
        stack_tys: &mut Vec<Ty>,
        ip: usize,
        record_idx: u32,
        negate: bool,
    ) -> Result<(), AotError> {
        let (_, rhs) = pop(self.builder, stack_ptrs, depth, stack_tys, ip)?;
        let (_, lhs) = pop(self.builder, stack_ptrs, depth, stack_tys, ip)?;
        let mut active = BTreeSet::new();
        let mut value = self.record_fields_equal(lhs, rhs, record_idx, &mut active)?;
        if negate {
            let zero = self.i64_type.const_int(0, false);
            let not = self
                .builder
                .build_int_compare(IntPredicate::EQ, value, zero, "rnot");
            value = self.builder.build_int_z_extend(not, self.i64_type, "rnotz");
        }
        push(
            self.builder,
            stack_ptrs,
            depth,
            stack_tys,
            ip,
            Ty::Bool,
            value,
        )
    }

    fn record_fields_equal(
        &self,
        lhs_bits: IntValue<'ctx>,
        rhs_bits: IntValue<'ctx>,
        record_idx: u32,
        active: &mut BTreeSet<u32>,
    ) -> Result<IntValue<'ctx>, AotError> {
        if !active.insert(record_idx) {
            return Err(AotError::UnsupportedOp(
                "recursive record comparison not supported".to_string(),
            ));
        }
        let field_names = self
            .schemas
            .fields
            .get(record_idx as usize)
            .cloned()
            .ok_or_else(|| AotError::UnsupportedOp("unknown record type".to_string()))?;
        let field_tys = self
            .record_fields
            .get(record_idx as usize)
            .cloned()
            .unwrap_or_else(|| vec![Ty::Unknown; field_names.len()]);
        let lhs_ptr = self
            .builder
            .build_int_to_ptr(lhs_bits, self.i8_ptr_type, "reqlhs");
        let rhs_ptr = self
            .builder
            .build_int_to_ptr(rhs_bits, self.i8_ptr_type, "reqrhs");
        let mut result = self.i64_type.const_int(1, false);
        for (i, field_name) in field_names.iter().enumerate() {
            let name_ptr = self.builder.build_global_string_ptr(field_name, "eqfield");
            let lhs_call = self.builder.build_call(
                self.record_get_fn,
                &[lhs_ptr.into(), name_ptr.as_pointer_value().into()],
                "lhsfield",
            );
            let lhs_val = lhs_call
                .try_as_basic_value()
                .left()
                .ok_or(AotError::NoReturn)?
                .into_int_value();
            let rhs_call = self.builder.build_call(
                self.record_get_fn,
                &[rhs_ptr.into(), name_ptr.as_pointer_value().into()],
                "rhsfield",
            );
            let rhs_val = rhs_call
                .try_as_basic_value()
                .left()
                .ok_or(AotError::NoReturn)?
                .into_int_value();
            let field_ty = field_tys.get(i).copied().unwrap_or(Ty::Unknown);
            let eq = match field_ty {
                Ty::Float => {
                    let l = self
                        .builder
                        .build_bitcast(lhs_val, self.f64_type, "asf64")
                        .into_float_value();
                    let r = self
                        .builder
                        .build_bitcast(rhs_val, self.f64_type, "asf64")
                        .into_float_value();
                    let cmp = self
                        .builder
                        .build_float_compare(FloatPredicate::OEQ, l, r, "feq");
                    self.builder.build_int_z_extend(cmp, self.i64_type, "feqz")
                }
                Ty::Str | Ty::Bytes => {
                    let l = self
                        .builder
                        .build_int_to_ptr(lhs_val, self.string_ptr_type, "lstr");
                    let r = self
                        .builder
                        .build_int_to_ptr(rhs_val, self.string_ptr_type, "rstr");
                    let call =
                        self.builder
                            .build_call(self.str_eq_fn, &[l.into(), r.into()], "seq");
                    call.try_as_basic_value()
                        .left()
                        .ok_or(AotError::NoReturn)?
                        .into_int_value()
                }
                Ty::Int | Ty::Bool | Ty::Unknown => {
                    let cmp =
                        self.builder
                            .build_int_compare(IntPredicate::EQ, lhs_val, rhs_val, "ieq");
                    self.builder.build_int_z_extend(cmp, self.i64_type, "ieqz")
                }
                Ty::Record(nested) => self.record_fields_equal(lhs_val, rhs_val, nested, active)?,
                other => {
                    return Err(AotError::UnsupportedOp(format!(
                        "record field type {:?} not comparable in AOT",
                        other
                    )))
                }
            };
            result = self.builder.build_and(result, eq, "reqand");
        }
        active.remove(&record_idx);
        Ok(result)
    }

    fn bytes_literal(&self, bytes: &[u8]) -> IntValue<'ctx> {
        let id = STRING_COUNTER.fetch_add(1, Ordering::Relaxed);
        let count = bytes.len().max(1) as u32;
        let i8_type = self.context.i8_type();
        let values: Vec<IntValue<'ctx>> = if bytes.is_empty() {
            vec![i8_type.const_int(0, false)]
        } else {
            bytes
                .iter()
                .map(|byte| i8_type.const_int(u64::from(*byte), false))
                .collect()
        };
        let data_global = self.module.add_global(
            i8_type.array_type(count),
            None,
            &format!("fi_str_data_{}", id),
        );
        data_global.set_initializer(&i8_type.const_array(&values));
        data_global.set_constant(true);
        data_global.set_linkage(Linkage::Private);
        let initializer = self.string_type.const_named_struct(&[
            self.i64_type.const_int(bytes.len() as u64, false).into(),
            data_global.as_pointer_value().into(),
        ]);
        let object_global =
            self.module
                .add_global(self.string_type, None, &format!("fi_str_obj_{}", id));
        object_global.set_initializer(&initializer);
        object_global.set_constant(true);
        object_global.set_linkage(Linkage::Private);
        self.builder
            .build_ptr_to_int(object_global.as_pointer_value(), self.i64_type, "str")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    Unknown,
    Int,
    Float,
    Bool,
    Str,
    Bytes,
    Unit,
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

fn collect_record_schemas(program: &Program) -> Result<RecordSchemas, AotError> {
    let mut schemas = RecordSchemas::default();
    for func in program.functions.values() {
        for op in &func.code {
            if let Op::MakeRecord { name, fields } = op {
                if let Some(idx) = schemas.index_of(name) {
                    if schemas.fields[idx as usize] != *fields {
                        return Err(AotError::UnsupportedOp(format!(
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

#[derive(Clone, Copy)]
enum ArithKind {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Copy)]
enum CmpKind {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[allow(clippy::too_many_arguments)]
fn str_binop<'ctx>(
    builder: &Builder<'ctx>,
    i64_type: IntType<'ctx>,
    string_ptr_type: PointerType<'ctx>,
    concat_fn: FunctionValue<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
) -> Result<(), AotError> {
    let (_, rhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let (_, lhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let a = builder.build_int_to_ptr(lhs, string_ptr_type, "lstr");
    let b = builder.build_int_to_ptr(rhs, string_ptr_type, "rstr");
    let call = builder.build_call(concat_fn, &[a.into(), b.into()], "concat");
    let string = match call.try_as_basic_value().left() {
        Some(value) => value.into_pointer_value(),
        None => string_ptr_type.const_null(),
    };
    let bits = builder.build_ptr_to_int(string, i64_type, "concatbits");
    push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Str, bits)
}

#[allow(clippy::too_many_arguments)]
fn str_cmp<'ctx>(
    builder: &Builder<'ctx>,
    i64_type: IntType<'ctx>,
    string_ptr_type: PointerType<'ctx>,
    eq_fn: FunctionValue<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
    invert: bool,
) -> Result<(), AotError> {
    let (_, rhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let (_, lhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let a = builder.build_int_to_ptr(lhs, string_ptr_type, "lstr");
    let b = builder.build_int_to_ptr(rhs, string_ptr_type, "rstr");
    let call = builder.build_call(eq_fn, &[a.into(), b.into()], "streq");
    let value = match call.try_as_basic_value().left() {
        Some(value) => value.into_int_value(),
        None => i64_type.const_int(0, false),
    };
    let value = if invert {
        let zero = i64_type.const_int(0, false);
        let cmp = builder.build_int_compare(IntPredicate::EQ, value, zero, "strne");
        builder.build_int_z_extend(cmp, i64_type, "strnez")
    } else {
        value
    };
    push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Bool, value)
}

#[allow(clippy::too_many_arguments)]
fn bytes_ord<'ctx>(
    builder: &Builder<'ctx>,
    i64_type: IntType<'ctx>,
    string_ptr_type: PointerType<'ctx>,
    cmp_fn: FunctionValue<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
    kind: CmpKind,
) -> Result<(), AotError> {
    let (_, rhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let (_, lhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let a = builder.build_int_to_ptr(lhs, string_ptr_type, "lbytes");
    let b = builder.build_int_to_ptr(rhs, string_ptr_type, "rbytes");
    let call = builder.build_call(cmp_fn, &[a.into(), b.into()], "bytescmp");
    let value = match call.try_as_basic_value().left() {
        Some(value) => value.into_int_value(),
        None => i64_type.const_int(0, false),
    };
    let zero = i64_type.const_int(0, false);
    let predicate = match kind {
        CmpKind::Lt => IntPredicate::SLT,
        CmpKind::Le => IntPredicate::SLE,
        CmpKind::Gt => IntPredicate::SGT,
        CmpKind::Ge => IntPredicate::SGE,
        CmpKind::Eq => IntPredicate::EQ,
        CmpKind::Ne => IntPredicate::NE,
    };
    let cmp = builder.build_int_compare(predicate, value, zero, "bytesord");
    let flag = builder.build_int_z_extend(cmp, i64_type, "bytesordz");
    push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Bool, flag)
}

fn push<'ctx>(
    builder: &Builder<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
    ty: Ty,
    value: IntValue<'ctx>,
) -> Result<(), AotError> {
    let ptr = *stack_ptrs.get(*depth).ok_or(AotError::StackUnderflow(ip))?;
    builder.build_store(ptr, value);
    stack_tys.truncate(*depth);
    stack_tys.push(ty);
    *depth += 1;
    Ok(())
}

fn pop<'ctx>(
    builder: &Builder<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
) -> Result<(Ty, IntValue<'ctx>), AotError> {
    if *depth == 0 {
        return Err(AotError::StackUnderflow(ip));
    }
    *depth -= 1;
    let ptr = stack_ptrs[*depth];
    let ty = stack_tys.pop().unwrap_or(Ty::Int);
    Ok((ty, builder.build_load(ptr, "stk").into_int_value()))
}

fn bool_binop<'ctx, F>(
    builder: &Builder<'ctx>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
    apply: F,
) -> Result<(), AotError>
where
    F: FnOnce(&Builder<'ctx>, IntValue<'ctx>, IntValue<'ctx>) -> IntValue<'ctx>,
{
    let (_, rhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let (_, lhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let value = apply(builder, lhs, rhs);
    push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Bool, value)
}

#[allow(clippy::too_many_arguments)]
fn arith_binop<'ctx>(
    builder: &Builder<'ctx>,
    i64_type: IntType<'ctx>,
    f64_type: FloatType<'ctx>,
    float_ops: &BTreeSet<usize>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
    kind: ArithKind,
) -> Result<(), AotError> {
    let (_, rhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let (_, lhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    if float_ops.contains(&ip) {
        let a = builder
            .build_bitcast(lhs, f64_type, "asf64")
            .into_float_value();
        let b = builder
            .build_bitcast(rhs, f64_type, "asf64")
            .into_float_value();
        let value = match kind {
            ArithKind::Add => builder.build_float_add(a, b, "fadd"),
            ArithKind::Sub => builder.build_float_sub(a, b, "fsub"),
            ArithKind::Mul => builder.build_float_mul(a, b, "fmul"),
            ArithKind::Div => builder.build_float_div(a, b, "fdiv"),
            ArithKind::Rem => builder.build_float_rem(a, b, "frem"),
        };
        let bits = builder
            .build_bitcast(value, i64_type, "asbits")
            .into_int_value();
        push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Float, bits)
    } else {
        let value = match kind {
            ArithKind::Add => builder.build_int_add(lhs, rhs, "add"),
            ArithKind::Sub => builder.build_int_sub(lhs, rhs, "sub"),
            ArithKind::Mul => builder.build_int_mul(lhs, rhs, "mul"),
            ArithKind::Div => builder.build_int_signed_div(lhs, rhs, "div"),
            ArithKind::Rem => builder.build_int_signed_rem(lhs, rhs, "mod"),
        };
        push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Int, value)
    }
}

#[allow(clippy::too_many_arguments)]
fn cmp_binop<'ctx>(
    builder: &Builder<'ctx>,
    i64_type: IntType<'ctx>,
    f64_type: FloatType<'ctx>,
    float_ops: &BTreeSet<usize>,
    stack_ptrs: &[PointerValue<'ctx>],
    depth: &mut usize,
    stack_tys: &mut Vec<Ty>,
    ip: usize,
    kind: CmpKind,
) -> Result<(), AotError> {
    let (_, rhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let (_, lhs) = pop(builder, stack_ptrs, depth, stack_tys, ip)?;
    let value = if float_ops.contains(&ip) {
        let a = builder
            .build_bitcast(lhs, f64_type, "asf64")
            .into_float_value();
        let b = builder
            .build_bitcast(rhs, f64_type, "asf64")
            .into_float_value();
        let (predicate, invert) = match kind {
            CmpKind::Eq => (FloatPredicate::OEQ, false),
            CmpKind::Ne => (FloatPredicate::OEQ, true),
            CmpKind::Lt => (FloatPredicate::OLT, false),
            CmpKind::Le => (FloatPredicate::OGT, true),
            CmpKind::Gt => (FloatPredicate::OGT, false),
            CmpKind::Ge => (FloatPredicate::OLT, true),
        };
        let cmp = builder.build_float_compare(predicate, a, b, "fcmp");
        let flag = builder.build_int_z_extend(cmp, i64_type, "fcmpz");
        if invert {
            let zero = i64_type.const_int(0, false);
            let not = builder.build_int_compare(IntPredicate::EQ, flag, zero, "fnot");
            builder.build_int_z_extend(not, i64_type, "fnotz")
        } else {
            flag
        }
    } else {
        let predicate = match kind {
            CmpKind::Eq => IntPredicate::EQ,
            CmpKind::Ne => IntPredicate::NE,
            CmpKind::Lt => IntPredicate::SLT,
            CmpKind::Le => IntPredicate::SLE,
            CmpKind::Gt => IntPredicate::SGT,
            CmpKind::Ge => IntPredicate::SGE,
        };
        let cmp = builder.build_int_compare(predicate, lhs, rhs, "cmp");
        builder.build_int_z_extend(cmp, i64_type, "cmpz")
    };
    push(builder, stack_ptrs, depth, stack_tys, ip, Ty::Int, value)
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

#[derive(Clone, PartialEq, Eq, Debug)]
struct FuncTypes {
    slots: Vec<Ty>,
    ret: Ty,
    float_ops: BTreeSet<usize>,
    str_ops: BTreeSet<usize>,
    str_cmp_ops: BTreeSet<usize>,
    bytes_ord_ops: BTreeSet<usize>,
    record_eq_ops: BTreeMap<usize, u32>,
}

struct SimResult {
    own: FuncTypes,
    callee_params: BTreeMap<String, Vec<Ty>>,
    starts: BTreeMap<usize, Vec<Ty>>,
    record_fields: BTreeMap<u32, Vec<Ty>>,
}

struct TypeInfo {
    funcs: BTreeMap<String, FuncTypes>,
    starts: BTreeMap<String, BTreeMap<usize, Vec<Ty>>>,
    schemas: RecordSchemas,
    record_fields: Vec<Vec<Ty>>,
}

fn merge_ty(a: Ty, b: Ty) -> Result<Ty, AotError> {
    match (a, b) {
        (Ty::Unknown, other) | (other, Ty::Unknown) => Ok(other),
        (Ty::Int, Ty::Int) => Ok(Ty::Int),
        (Ty::Float, Ty::Float) => Ok(Ty::Float),
        (Ty::Bool, Ty::Bool) => Ok(Ty::Bool),
        (Ty::Str, Ty::Str) => Ok(Ty::Str),
        (Ty::Bytes, Ty::Bytes) => Ok(Ty::Bytes),
        (Ty::Unit, Ty::Unit) => Ok(Ty::Unit),
        (Ty::Record(a), Ty::Record(b)) if a == b => Ok(Ty::Record(a)),
        _ => Err(AotError::UnsupportedOp(format!(
            "mixed {:?} and {:?} types",
            a, b
        ))),
    }
}

fn merge_into(
    entry: &mut BTreeMap<usize, Vec<Ty>>,
    target: usize,
    stack: &[Ty],
    changed: &mut bool,
) -> Result<(), AotError> {
    if let Some(existing) = entry.get_mut(&target) {
        if existing.len() != stack.len() {
            return Err(AotError::UnsupportedOp(
                "branch stack depth mismatch".to_string(),
            ));
        }
        for i in 0..stack.len() {
            let merged = merge_ty(existing[i], stack[i])?;
            if merged != existing[i] {
                existing[i] = merged;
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
    func: &IrFunction,
    snapshot: &BTreeMap<String, FuncTypes>,
    schemas: &RecordSchemas,
    record_fields: &[Vec<Ty>],
) -> Result<SimResult, AotError> {
    let base = snapshot
        .get(func_name)
        .ok_or_else(|| AotError::UnsupportedOp(format!("unknown function {}", func_name)))?;
    let (targets, _, _) = analyze_stack(&func.code)?;

    let mut slots = base.slots.clone();
    let mut ret = base.ret;
    let mut float_ops = base.float_ops.clone();
    let mut str_ops = base.str_ops.clone();
    let mut str_cmp_ops = base.str_cmp_ops.clone();
    let mut bytes_ord_ops = base.bytes_ord_ops.clone();
    let mut record_eq_ops = base.record_eq_ops.clone();
    let mut record_field_updates: BTreeMap<u32, Vec<Ty>> = BTreeMap::new();
    let mut callee_params: BTreeMap<String, Vec<Ty>> = BTreeMap::new();
    let mut entry: BTreeMap<usize, Vec<Ty>> = BTreeMap::new();

    let mut converged = false;
    for _pass in 0..256 {
        let mut changed = false;
        let mut stack: Vec<Ty> = Vec::new();
        let mut reachable = true;

        for (ip, op) in func.code.iter().enumerate() {
            if targets.contains(&ip) {
                if let Some(existing) = entry.get_mut(&ip) {
                    if reachable {
                        if existing.len() != stack.len() {
                            return Err(AotError::UnsupportedOp(format!(
                                "stack depth mismatch at ip {}",
                                ip
                            )));
                        }
                        for i in 0..stack.len() {
                            let merged = merge_ty(stack[i], existing[i])?;
                            if merged != existing[i] {
                                existing[i] = merged;
                                changed = true;
                            }
                            stack[i] = merged;
                        }
                    } else {
                        stack = existing.clone();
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
                Op::Push(IrValue::Unit) => stack.push(Ty::Unit),
                Op::Push(IrValue::Float(_)) => stack.push(Ty::Float),
                Op::Push(IrValue::Str(_)) => stack.push(Ty::Str),
                Op::Push(IrValue::Bytes(_)) => stack.push(Ty::Bytes),
                Op::Load(slot) => {
                    let index = *slot as usize;
                    if index >= slots.len() {
                        return Err(AotError::UnsupportedOp(format!(
                            "slot {} out of bounds",
                            slot
                        )));
                    }
                    stack.push(slots[index]);
                }
                Op::Store(slot) => {
                    let ty = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let index = *slot as usize;
                    if index >= slots.len() {
                        return Err(AotError::UnsupportedOp(format!(
                            "slot {} out of bounds",
                            slot
                        )));
                    }
                    let merged = merge_ty(slots[index], ty)?;
                    if merged != slots[index] {
                        slots[index] = merged;
                        changed = true;
                    }
                }
                Op::Pop => {
                    stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                }
                Op::Add => {
                    let rhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    if matches!(merged, Ty::Str | Ty::Bytes) && str_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(merged);
                }
                Op::Sub | Op::Mul | Op::Div => {
                    let rhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if matches!(merged, Ty::Str | Ty::Bytes) {
                        return Err(AotError::UnsupportedOp(
                            "string or bytes arithmetic is not supported".to_string(),
                        ));
                    }
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(merged);
                }
                Op::Mod => {
                    let rhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(merged);
                }
                Op::Neg => {
                    let ty = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    if ty == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(ty);
                }
                Op::Not => {
                    let ty = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(ty, Ty::Bool)?;
                    stack.push(Ty::Bool);
                }
                Op::And | Op::Or => {
                    let rhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(lhs, Ty::Bool)?;
                    merge_ty(rhs, Ty::Bool)?;
                    stack.push(Ty::Bool);
                }
                Op::Eq | Op::Ne => {
                    let rhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if let Ty::Record(idx) = merged {
                        if record_eq_ops.insert(ip, idx).is_none() {
                            changed = true;
                        }
                        stack.push(Ty::Bool);
                        continue;
                    }
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    if matches!(merged, Ty::Str | Ty::Bytes) && str_cmp_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(Ty::Bool);
                }
                Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let rhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let lhs = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let merged = merge_ty(lhs, rhs)?;
                    if matches!(merged, Ty::Record(_)) {
                        return Err(AotError::UnsupportedOp(
                            "record ordering is not supported".to_string(),
                        ));
                    }
                    if merged == Ty::Str {
                        return Err(AotError::UnsupportedOp(
                            "string ordering is not supported".to_string(),
                        ));
                    }
                    if merged == Ty::Bytes && bytes_ord_ops.insert(ip) {
                        changed = true;
                    }
                    if merged == Ty::Float && float_ops.insert(ip) {
                        changed = true;
                    }
                    stack.push(Ty::Bool);
                }
                Op::Jump(target) => {
                    merge_into(&mut entry, *target, &stack, &mut changed)?;
                    reachable = false;
                }
                Op::JumpIfFalse(target) => {
                    let cond = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(cond, Ty::Bool)?;
                    merge_into(&mut entry, *target, &stack, &mut changed)?;
                }
                Op::Assert { .. } => {
                    let cond = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(cond, Ty::Bool)?;
                }
                Op::Index => {
                    let index = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let bytes = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(index, Ty::Int)?;
                    merge_ty(bytes, Ty::Bytes)?;
                    stack.push(Ty::Int);
                }
                Op::Slice => {
                    let end = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let start = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let bytes = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(end, Ty::Int)?;
                    merge_ty(start, Ty::Int)?;
                    merge_ty(bytes, Ty::Bytes)?;
                    stack.push(Ty::Bytes);
                }
                Op::Trace(_) => {}
                Op::Check { .. } => {
                    let cond = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    merge_ty(cond, Ty::Bool)?;
                }
                Op::Call { name, argc } => {
                    let mut args = Vec::with_capacity(*argc as usize);
                    for _ in 0..*argc {
                        args.push(stack.pop().ok_or(AotError::StackUnderflow(ip))?);
                    }
                    args.reverse();
                    if name == "print" {
                        stack.push(Ty::Unit);
                    } else if name == func_name {
                        for (i, ty) in args.iter().enumerate() {
                            if i < slots.len() {
                                let merged = merge_ty(slots[i], *ty)?;
                                if merged != slots[i] {
                                    slots[i] = merged;
                                    changed = true;
                                }
                            }
                        }
                        stack.push(ret);
                    } else {
                        let info = snapshot.get(name).ok_or_else(|| {
                            AotError::UnsupportedOp(format!("unknown function {}", name))
                        })?;
                        let mut callee_slots = callee_params
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| info.slots.clone());
                        for (i, ty) in args.iter().enumerate() {
                            if i < callee_slots.len() {
                                callee_slots[i] = merge_ty(callee_slots[i], *ty)?;
                            }
                        }
                        callee_params.insert(name.clone(), callee_slots);
                        stack.push(info.ret);
                    }
                }
                Op::CallExtern {
                    args: arg_tys, ret, ..
                } => {
                    let mut popped = Vec::with_capacity(arg_tys.len());
                    for _ in arg_tys {
                        popped.push(stack.pop().ok_or(AotError::StackUnderflow(ip))?);
                    }
                    popped.reverse();
                    for (ty, arg_ty) in popped.iter().zip(arg_tys.iter()) {
                        let expected = match arg_ty {
                            fi_ir::ExternType::Int => Ty::Int,
                            fi_ir::ExternType::Float => Ty::Float,
                            fi_ir::ExternType::Bool => Ty::Bool,
                            fi_ir::ExternType::Unit => Ty::Unit,
                        };
                        merge_ty(*ty, expected)?;
                    }
                    stack.push(match ret {
                        fi_ir::ExternType::Int => Ty::Int,
                        fi_ir::ExternType::Float => Ty::Float,
                        fi_ir::ExternType::Bool => Ty::Bool,
                        fi_ir::ExternType::Unit => Ty::Unit,
                    });
                }
                Op::MakeRecord { name, fields } => {
                    let idx = schemas.index_of(name).ok_or_else(|| {
                        AotError::UnsupportedOp(format!("unknown record type {}", name))
                    })?;
                    let mut field_tys = Vec::with_capacity(fields.len());
                    for _ in fields {
                        field_tys.push(stack.pop().ok_or(AotError::StackUnderflow(ip))?);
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
                    let t = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    match t {
                        Ty::Record(idx) => {
                            let fi = schemas.field_index(idx, field_name).ok_or_else(|| {
                                AotError::UnsupportedOp(format!(
                                    "unknown field {} on record {}",
                                    field_name, idx
                                ))
                            })?;
                            let fty = record_fields
                                .get(idx as usize)
                                .and_then(|v| v.get(fi))
                                .copied()
                                .unwrap_or(Ty::Unknown);
                            stack.push(fty);
                        }
                        Ty::Unknown => stack.push(Ty::Unknown),
                        other => {
                            return Err(AotError::UnsupportedOp(format!(
                                "GetField on non-record type {:?}",
                                other
                            )));
                        }
                    }
                }
                Op::Ret => {
                    let ty = stack.pop().ok_or(AotError::StackUnderflow(ip))?;
                    let merged = merge_ty(ret, ty)?;
                    if merged != ret {
                        ret = merged;
                        changed = true;
                    }
                    reachable = false;
                }
                _ => {
                    return Err(AotError::UnsupportedOp(format!("{:?}", op)));
                }
            }
        }

        if !changed {
            converged = true;
            break;
        }
    }

    if !converged {
        return Err(AotError::UnsupportedOp(
            "type inference did not converge".to_string(),
        ));
    }

    Ok(SimResult {
        own: FuncTypes {
            slots,
            ret,
            float_ops,
            str_ops,
            str_cmp_ops,
            bytes_ord_ops,
            record_eq_ops,
        },
        callee_params,
        starts: entry,
        record_fields: record_field_updates,
    })
}

fn builtin_func_types() -> BTreeMap<String, FuncTypes> {
    let mut m = BTreeMap::new();
    m.insert(
        "str_to_bytes".to_string(),
        FuncTypes {
            slots: vec![Ty::Str],
            ret: Ty::Bytes,
            float_ops: BTreeSet::new(),
            str_ops: BTreeSet::new(),
            str_cmp_ops: BTreeSet::new(),
            bytes_ord_ops: BTreeSet::new(),
            record_eq_ops: BTreeMap::new(),
        },
    );
    m.insert(
        "bytes_to_str".to_string(),
        FuncTypes {
            slots: vec![Ty::Bytes],
            ret: Ty::Str,
            float_ops: BTreeSet::new(),
            str_ops: BTreeSet::new(),
            str_cmp_ops: BTreeSet::new(),
            bytes_ord_ops: BTreeSet::new(),
            record_eq_ops: BTreeMap::new(),
        },
    );
    m.insert(
        "bytes_len".to_string(),
        FuncTypes {
            slots: vec![Ty::Bytes],
            ret: Ty::Int,
            float_ops: BTreeSet::new(),
            str_ops: BTreeSet::new(),
            str_cmp_ops: BTreeSet::new(),
            bytes_ord_ops: BTreeSet::new(),
            record_eq_ops: BTreeMap::new(),
        },
    );
    m
}

fn infer_types(program: &Program) -> Result<TypeInfo, AotError> {
    let schemas = collect_record_schemas(program)?;
    let mut record_fields: Vec<Vec<Ty>> = schemas
        .fields
        .iter()
        .map(|f| vec![Ty::Unknown; f.len()])
        .collect();

    let mut infos: BTreeMap<String, FuncTypes> = BTreeMap::new();
    for (name, func) in &program.functions {
        infos.insert(
            name.clone(),
            FuncTypes {
                slots: vec![Ty::Unknown; func.slots as usize],
                ret: Ty::Unknown,
                float_ops: BTreeSet::new(),
                str_ops: BTreeSet::new(),
                str_cmp_ops: BTreeSet::new(),
                bytes_ord_ops: BTreeSet::new(),
                record_eq_ops: BTreeMap::new(),
            },
        );
    }
    infos.extend(builtin_func_types());

    let mut converged = false;
    for _round in 0..256 {
        let snapshot = infos.clone();
        let snapshot_fields = record_fields.clone();
        let mut results: Vec<(String, SimResult)> = Vec::new();
        for (name, func) in &program.functions {
            let result = simulate_function(name, func, &snapshot, &schemas, &snapshot_fields)?;
            results.push((name.clone(), result));
        }
        let mut next = snapshot.clone();
        let mut next_fields = snapshot_fields.clone();
        for (name, result) in &results {
            next.insert(name.clone(), result.own.clone());
        }
        for (_name, result) in &results {
            for (callee, callee_slots) in &result.callee_params {
                if let Some(callee_info) = next.get_mut(callee) {
                    for (i, ty) in callee_slots.iter().enumerate() {
                        if i < callee_info.slots.len() {
                            callee_info.slots[i] = merge_ty(callee_info.slots[i], *ty)?;
                        }
                    }
                }
            }
            for (idx, fields) in &result.record_fields {
                let idx = *idx as usize;
                if idx < next_fields.len() {
                    if next_fields[idx].len() != fields.len() {
                        next_fields[idx] = fields.clone();
                    } else {
                        for (i, t) in fields.iter().enumerate() {
                            next_fields[idx][i] =
                                merge_ty(next_fields[idx][i], *t).unwrap_or(next_fields[idx][i]);
                        }
                    }
                }
            }
        }
        let changed = next != snapshot || next_fields != snapshot_fields;
        infos = next;
        record_fields = next_fields;
        if !changed {
            converged = true;
            break;
        }
    }

    if !converged {
        return Err(AotError::UnsupportedOp(
            "type inference did not converge".to_string(),
        ));
    }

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
    for fields in record_fields.iter_mut() {
        for field in fields.iter_mut() {
            if *field == Ty::Unknown {
                *field = Ty::Int;
            }
        }
    }

    let mut starts: BTreeMap<String, BTreeMap<usize, Vec<Ty>>> = BTreeMap::new();
    for (name, func) in &program.functions {
        let result = simulate_function(name, func, &funcs, &schemas, &record_fields)?;
        starts.insert(name.clone(), result.starts);
    }

    Ok(TypeInfo {
        funcs,
        starts,
        schemas,
        record_fields,
    })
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
        Op::Neg | Op::Not | Op::Assert { .. } => 1,
        Op::Index => 2,
        Op::Slice => 3,
        Op::Check { .. } => 1,
        Op::MakeRecord { fields, .. } => fields.len(),
        Op::GetField(_) => 1,
        Op::Jump(_) => 0,
        Op::JumpIfFalse(_) => 1,
        Op::Call { argc, .. } => *argc as usize,
        Op::CallExtern { args, .. } => args.len(),
        Op::CallPy { args, .. } => args.len(),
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
        Op::Neg | Op::Not | Op::Index | Op::Slice | Op::Check { .. } => 1,
        Op::MakeRecord { .. } | Op::GetField(_) => 1,
        Op::Jump(_) | Op::JumpIfFalse(_) | Op::Ret => 0,
        Op::Call { .. } => 1,
        Op::CallExtern { .. } | Op::CallPy { .. } => 1,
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
static STRING_COUNTER: AtomicU64 = AtomicU64::new(0);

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

    fn run_native_output(label: &str, source: &str) -> std::process::Output {
        let program = compile_source(source);
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let executable = dir.join(format!("{}.bin", label));
        compile_executable(&program, &executable).expect("AOT build failed");
        let output = Command::new(&executable)
            .output()
            .expect("failed to run native executable");
        let _ = fs::remove_dir_all(&dir);
        output
    }

    fn run_native(label: &str, source: &str) -> String {
        let output = run_native_output(label, source);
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
    fn aot_executable_runs_float_math() {
        let source = r#"
fn main() -> float {
    (1.5 + 2.5) * 2.0
}
"#;
        assert_eq!(run_native("float_math", source), "8.0\n");
    }

    #[test]
    fn aot_executable_float_call_and_compare() {
        let source = r#"
fn half(x: float) -> float {
    x / 2.0
}

fn main() -> float {
    if half(5.0) < 3.0 { 1.5 } else { 2.5 }
}
"#;
        assert_eq!(run_native("float_if", source), "1.5\n");
    }

    #[test]
    fn aot_executable_check_failure_emits_trace() {
        let source = r#"
fn main() -> int effects io {
    check false, "boom";
    0
}
"#;
        assert_eq!(run_native("check_fail", source), "[trace] boom\n0\n");
    }

    #[test]
    fn aot_executable_indexes_bytes() {
        let source = r#"
fn main() -> int {
    b"abc"[1]
}
"#;
        assert_eq!(run_native("bytes_index", source), "98\n");
    }

    #[test]
    fn aot_executable_slices_bytes() {
        let source = r#"
fn main() -> int effects io {
    let b: bytes = b"abcdef"[1..4];
    print(b);
    0
}
"#;
        assert_eq!(run_native("bytes_slice", source), "bytes[3]{62 63 64}\n0\n");
    }

    #[test]
    fn aot_executable_bytes_index_out_of_bounds_exits_nonzero() {
        let source = r#"
fn main() -> int {
    b"a"[1]
}
"#;
        let output = run_native_output("bytes_index_oob", source);
        assert!(!output.status.success());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "R0016: index out of bounds\n"
        );
    }

    #[test]
    fn aot_executable_assert_passes() {
        let source = r#"
fn main() -> int {
    assert true, "must hold";
    7
}
"#;
        assert_eq!(run_native("assert_pass", source), "7\n");
    }

    #[test]
    fn aot_executable_assert_failure_exits_nonzero() {
        let source = r#"
fn main() -> int {
    assert false, "boom";
    0
}
"#;
        let output = run_native_output("assert_fail", source);
        assert!(!output.status.success());
        assert_eq!(String::from_utf8(output.stderr).unwrap(), "R0009: boom\n");
    }

    #[test]
    fn aot_executable_bool_main() {
        let source = r#"
fn main() -> bool {
    true
}
"#;
        assert_eq!(run_native("bool_main", source), "true\n");
    }

    #[test]
    fn aot_executable_prints_bool() {
        let source = r#"
fn main() -> int effects io {
    print(true);
    print(false);
    0
}
"#;
        assert_eq!(run_native("bool_print", source), "true\nfalse\n0\n");
    }

    #[test]
    fn aot_executable_prints_float() {
        let source = r#"
fn main() -> float effects io {
    print(1.5);
    2.5
}
"#;
        assert_eq!(run_native("float_print", source), "1.5\n2.5\n");
    }

    #[test]
    fn aot_executable_prints_string() {
        let source = r#"
fn main() -> int effects io {
    print("hello");
    0
}
"#;
        assert_eq!(run_native("string_print", source), "hello\n0\n");
    }

    #[test]
    fn aot_executable_concatenates_strings() {
        let source = r#"
fn main() -> int effects io {
    let greeting: str = "foo" + "bar";
    print(greeting);
    0
}
"#;
        assert_eq!(run_native("string_concat", source), "foobar\n0\n");
    }

    #[test]
    fn aot_executable_compares_strings() {
        let source = r#"
fn main() -> int {
    if "a" + "b" == "ab" { 1 } else { 0 }
}
"#;
        assert_eq!(run_native("string_eq", source), "1\n");
    }

    #[test]
    fn aot_executable_passes_strings_through_functions() {
        let source = r#"
fn greet(name: str) -> str {
    "hi " + name
}

fn main() -> int effects io {
    print(greet("fi"));
    0
}
"#;
        assert_eq!(run_native("string_call", source), "hi fi\n0\n");
    }

    #[test]
    fn aot_executable_prints_bytes() {
        let source = r#"
fn main() -> int effects io {
    print(b"ab");
    0
}
"#;
        assert_eq!(run_native("bytes_print", source), "bytes[2]{61 62}\n0\n");
    }

    #[test]
    fn aot_executable_concatenates_and_compares_bytes() {
        let source = r#"
fn main() -> int {
    if b"a" + b"b" == b"ab" { 1 } else { 0 }
}
"#;
        assert_eq!(run_native("bytes_eq", source), "1\n");
    }

    #[test]
    fn aot_executable_orders_bytes() {
        let source = r#"
fn main() -> int {
    if b"ab" < b"ac" { 1 } else { 0 }
}
"#;
        assert_eq!(run_native("bytes_ord", source), "1\n");
    }

    #[test]
    fn aot_executable_passes_bytes_through_functions() {
        let source = r#"
fn identity(value: bytes) -> bytes {
    value
}

fn main() -> int effects io {
    print(identity(b"hi"));
    0
}
"#;
        assert_eq!(run_native("bytes_call", source), "bytes[2]{68 69}\n0\n");
    }

    #[test]
    fn aot_executable_unit_main_prints_only_print_output() {
        let source = r#"
fn main() -> unit effects io {
    print("hi");
}
"#;
        assert_eq!(run_native("unit_main", source), "hi\n");
    }

    #[test]
    fn aot_executable_unit_literal_main() {
        let source = r#"
fn main() -> unit {
}

"#;
        assert_eq!(run_native("unit_literal", source), "");
    }

    #[test]
    fn aot_executable_calls_unit_function() {
        let source = r#"
fn log() -> unit effects io {
    print("x");
}
fn main() -> unit effects io {
    log();
}
"#;
        assert_eq!(run_native("unit_call", source), "x\n");
    }

    #[test]
    fn aot_executable_converts_str_to_bytes() {
        let source = r#"
fn main() -> int effects io {
    let b: bytes = str_to_bytes("hi");
    print(b);
    0
}
"#;
        assert_eq!(run_native("str_to_bytes", source), "bytes[2]{68 69}\n0\n");
    }

    #[test]
    fn aot_executable_converts_bytes_to_str() {
        let source = r#"
fn main() -> int effects io {
    let s: str = bytes_to_str(b"hi");
    print(s);
    0
}
"#;
        assert_eq!(run_native("bytes_to_str", source), "hi\n0\n");
    }

    #[test]
    fn aot_executable_gets_bytes_len() {
        let source = r#"
fn main() -> int {
    bytes_len(b"hello")
}
"#;
        assert_eq!(run_native("bytes_len", source), "5\n");
    }

    #[test]
    fn aot_executable_float_remainder() {
        let source = r#"
fn main() -> float {
    7.5 % 2.0
}
"#;
        assert_eq!(run_native("float_mod", source), "1.5\n");
    }

    #[test]
    fn aot_executable_record_literals_int_fields() {
        let source = r#"
record Point { x: int, y: int, }
fn main() -> int {
    let p: Point = Point { x: 1, y: 2 };
    p.x + p.y
}
"#;
        assert_eq!(run_native("record_int", source), "3\n");
    }

    #[test]
    fn aot_executable_record_literal_field_order() {
        let source = r#"
record Point { x: int, y: int, }
fn main() -> int {
    let p: Point = Point { y: 40, x: 2 };
    p.x + p.y
}
"#;
        assert_eq!(run_native("record_order", source), "42\n");
    }

    #[test]
    fn aot_executable_record_field_comparison() {
        let source = r#"
record Box { w: int, h: int, }
fn main() -> int {
    let b: Box = Box { w: 10, h: 20 };
    if b.w < b.h { 1 } else { 0 }
}
"#;
        assert_eq!(run_native("record_cmp", source), "1\n");
    }

    #[test]
    fn aot_executable_record_equality() {
        let source = r#"
record Person { name: str, age: int, active: bool, score: float, }
fn main() -> int {
    let a: Person = Person { name: "fi", age: 3, active: true, score: 1.5 };
    let b: Person = Person { name: "fi", age: 3, active: true, score: 1.5 };
    let c: Person = Person { name: "fi", age: 4, active: true, score: 1.5 };
    let equal: int = if a == b { 1 } else { 0 };
    let different: int = if a == c { 1 } else { 0 };
    let not_equal: int = if a != c { 1 } else { 0 };
    equal * 10 + different * 4 + not_equal
}
"#;
        assert_eq!(run_native("record_eq", source), "11\n");
    }

    #[test]
    fn aot_executable_record_field_print() {
        let source = r#"
record Person { name: str, age: int, active: bool, score: float, }
fn main() -> int effects io {
    let p: Person = Person { name: "fi", age: 3, active: true, score: 4.0 };
    print(p.name);
    print(p.age);
    print(p.active);
    print(p.score);
    0
}
"#;
        assert_eq!(
            run_native("record_field_print", source),
            "fi\n3\ntrue\n4.0\n0\n"
        );
    }

    #[test]
    fn aot_executable_nested_record_equality() {
        let source = r#"
record Inner { x: int, label: str, }
record Outer { inner: Inner, id: int, }
fn same(a: Outer, b: Outer) -> bool { a == b }
fn main() -> int {
    let a: Outer = Outer { inner: Inner { x: 1, label: "fi" }, id: 7 };
    let b: Outer = Outer { inner: Inner { x: 1, label: "fi" }, id: 7 };
    let c: Outer = Outer { inner: Inner { x: 2, label: "fi" }, id: 7 };
    let equal: int = if same(a, b) { 1 } else { 0 };
    let different: int = if same(a, c) { 1 } else { 0 };
    equal * 10 + different
}
"#;
        assert_eq!(run_native("nested_record_eq", source), "10\n");
    }

    #[test]
    fn aot_executable_record_main_prints_nothing() {
        let source = r#"
record Point { x: int, y: int, }
fn main() -> Point {
    Point { x: 1, y: 2 }
}
"#;
        let output = run_native_output("record_main", source);
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "");
    }
}
