use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use fi_diagnostics::{explain, DiagnosticBag};
use fi_ir::{decode, disassemble, encode, test_function_name};
use fi_jit::{is_jittable, Jit, JitOptions};
use fi_parser::parse;
use fi_syntax::{Block, Expr, Program as SyntaxProgram, Span, Stmt};
use fi_typeck::check as typecheck;
use fi_vm::{run, run_function, VmOptions};

mod enforce;
mod standalone;

#[derive(Debug, PartialEq)]
struct OptimizationResult {
    name: String,
    prompt: String,
    candidate: String,
    passed: usize,
    total: usize,
}

pub fn run_cli() -> u8 {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        if let Some(payload) = standalone::read_self_payload() {
            return match decode(&payload) {
                Ok(program) => match run(&program, &VmOptions::default()) {
                    Ok(_) => 0,
                    Err(d) => {
                        eprintln!("{}[{}]: {}", d.severity, d.code, d.message);
                        1
                    }
                },
                Err(e) => fail(format!("standalone decode: {}", e)),
            };
        }
    }
    let command = args.first().map(String::as_str).unwrap_or("help");
    match command {
        "check" => {
            if let Err(code) = validate_flags(&args, &[], &[]) {
                return code;
            }
            let Some(path) = positional_args(&args, "check", &[]).first().cloned() else {
                return usage("check needs a source file");
            };
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let (functions, records, prompts, tests, optimizes, tools) =
                program.map_or((0, 0, 0, 0, 0, 0), |p| {
                    (
                        p.functions.len(),
                        p.records.len(),
                        p.prompts.len(),
                        p.tests.len(),
                        p.optimizes.len(),
                        p.tools.len(),
                    )
                });
            println!(
                "fi: checked {} function(s), {} record(s), {} prompt(s), {} test(s), {} optimize block(s), and {} tool(s) in `{}`",
                functions, records, prompts, tests, optimizes, tools, path
            );
            0
        }
        "test" => {
            if let Err(code) = validate_flags(
                &args,
                &[
                    "--allow-ffi",
                    "--allow-ffi-lib",
                    "--allow-py",
                    "--allow-py-module",
                ],
                &["--allow-ffi-lib", "--allow-py-module"],
            ) {
                return code;
            }
            let Some(path) =
                positional_args(&args, "test", &["--allow-ffi-lib", "--allow-py-module"])
                    .first()
                    .cloned()
            else {
                return usage("test needs a source file");
            };
            let allow_ffi = args.iter().any(|arg| arg == "--allow-ffi");
            let ffi_allowed_libs = flag_values(&args, "--allow-ffi-lib");
            let allow_py = args.iter().any(|arg| arg == "--allow-py");
            let py_allowed_modules = flag_values(&args, "--allow-py-module");
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let Some(program) = program else {
                return 1;
            };
            if program.tests.is_empty() {
                println!("fi: no tests found in `{}`", path);
                return 0;
            }
            let bytecode = fi_codegen::compile(&program);
            let mut failed = 0;
            let options = VmOptions {
                allow_ffi,
                ffi_allowed_libs: ffi_allowed_libs.clone(),
                allow_py,
                py_allowed_modules: py_allowed_modules.clone(),
                ..VmOptions::default()
            };
            for test in &program.tests {
                match run_function(&bytecode, &test_function_name(&test.name), &options) {
                    Ok(_) => println!("fi: test `{}` ... ok", test.name),
                    Err(diagnostic) => {
                        eprintln!("fi: test `{}` ... FAILED", test.name);
                        eprintln!(
                            "{}[{}]: {}",
                            diagnostic.severity, diagnostic.code, diagnostic.message
                        );
                        failed += 1;
                    }
                }
            }
            if failed == 0 {
                println!("fi: {} test(s) passed", program.tests.len());
                0
            } else {
                eprintln!("fi: {} test(s) failed", failed);
                1
            }
        }
        "enforce" => {
            if let Err(code) = validate_flags(
                &args,
                &[
                    "--proof",
                    "--json",
                    "--allow-ffi",
                    "--allow-ffi-lib",
                    "--allow-py",
                    "--allow-py-module",
                ],
                &["--proof", "--allow-ffi-lib", "--allow-py-module"],
            ) {
                return code;
            }
            let json = args.iter().any(|arg| arg == "--json");
            let proof_arg = match flag_path(&args, "--proof") {
                Ok(path) => path,
                Err(message) => return enforcement_failure(json, "E0702", message),
            };
            let Some(path) = positional_args(
                &args,
                "enforce",
                &["--proof", "--allow-ffi-lib", "--allow-py-module"],
            )
            .first()
            .cloned() else {
                return enforcement_failure(json, "E0704", "enforce needs a source file");
            };
            let Ok(source) = fs::read_to_string(&path) else {
                return enforcement_failure(json, "E0704", format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            let problem_path = enforce::problem_path(&path);
            let proof_path = proof_arg
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| enforce::proof_path(&path));
            let approval_path = enforce::approval_path(&path);
            let trusted = enforcement_trusted_mode();
            let key = match enforcement_key_optional() {
                Ok(k) => k,
                Err(e) => return enforcement_failure(json, "E0706", e),
            };
            let previous_keys = match enforcement_previous_keys() {
                Ok(k) => k,
                Err(e) => return enforcement_failure(json, "E0706", e),
            };
            let audit_path = enforce::audit_path(&path);
            if let Err(e) = enforce::read_audit(&audit_path) {
                return enforcement_failure(json, "E0708", e);
            }

            if !diagnostics.is_empty() {
                report(&diagnostics, &source, &path);
                let problem = enforce::problem_from(&source, program.as_ref(), &diagnostics);
                if let Err(e) = enforce::write_problem(&problem_path, &problem) {
                    return enforcement_failure(json, "E0701", e);
                }
                if let Err(e) = enforce::append_audit(
                    &audit_path,
                    "problem",
                    &problem.id,
                    &enforce::hash_source(&source),
                    "-",
                ) {
                    return enforcement_failure(json, "E0708", e);
                }
                if !proof_path.exists() {
                    let template = enforce::proof_template(&problem);
                    if let Err(e) =
                        fs::create_dir_all(proof_path.parent().unwrap_or(Path::new(".")))
                            .and_then(|_| fs::write(&proof_path, template))
                    {
                        return enforcement_failure(
                            json,
                            "E0701",
                            format!("cannot write `{}`: {e}", proof_path.display()),
                        );
                    }
                }
                if json {
                    println!("{}", enforce::problem_json(&problem, &problem_path));
                } else {
                    print_enforcement_checklist(
                        &path,
                        &problem,
                        &problem_path,
                        &proof_path,
                        false,
                        &[],
                        &[],
                        None,
                    );
                }
                return 1;
            }

            let Some(program) = program else {
                return enforcement_failure(json, "E0704", "source did not produce a program");
            };
            let tests = program
                .tests
                .iter()
                .map(|t| t.name.clone())
                .collect::<Vec<_>>();
            let test_hashes = enforce::test_hashes(&source, &program);
            let suite_hash = enforce::suite_hash(&test_hashes);
            let test_body_hashes = enforce::test_body_hashes(&source, &program);
            let test_assertions = enforce::test_assertions(&program);
            if tests.is_empty() {
                if json {
                    return enforcement_failure(
                        json,
                        "E0704",
                        "no tests found; enforcement requires at least one test",
                    );
                }
                print_enforcement_checklist(
                    &path,
                    &enforce::problem_from(&source, Some(&program), &DiagnosticBag::new()),
                    &problem_path,
                    &proof_path,
                    false,
                    &[],
                    &["no tests found; enforcement requires at least one test".to_string()],
                    None,
                );
                return 1;
            }
            let run_options = VmOptions {
                allow_ffi: args.iter().any(|arg| arg == "--allow-ffi"),
                ffi_allowed_libs: flag_values(&args, "--allow-ffi-lib"),
                allow_py: args.iter().any(|arg| arg == "--allow-py"),
                py_allowed_modules: flag_values(&args, "--allow-py-module"),
                ..VmOptions::default()
            };
            let (failed, passed) = run_program_tests(&program, json, &run_options);
            if failed > 0 {
                return enforcement_failure(json, "E0704", format!("{failed} test(s) failed"));
            }

            if !problem_path.exists() {
                if json {
                    println!(
                        "{}",
                        enforce::passed_json(&enforce::hash_source(&source), &tests, None)
                    );
                } else {
                    println!("fi: PASS `{}`", path);
                    println!("  [x] Checks passed");
                    println!("  [x] Tests passed ({} test(s))", tests.len());
                    println!("  [ ] No open problem");
                }
                return 0;
            }

            let problem = match enforce::read_problem(&problem_path) {
                Ok(p) => p,
                Err(e) => return enforcement_failure(json, "E0702", e),
            };
            let (proof, proof_text) = match enforce::read_proof(&proof_path) {
                Ok(v) => v,
                Err(e) => {
                    if json {
                        return enforcement_failure(json, "E0702", e);
                    }
                    print_enforcement_checklist(
                        &path,
                        &problem,
                        &problem_path,
                        &proof_path,
                        false,
                        &[],
                        &[e],
                        None,
                    );
                    return 1;
                }
            };
            let errors = enforce::verify_proof(
                &problem,
                &proof,
                &fi_diagnostics::toolchain_fingerprint(),
                &enforce::hash_source(&source),
                &tests,
                &passed,
                &test_hashes,
                &test_body_hashes,
                &test_assertions,
            );
            if !errors.is_empty() {
                if let Err(e) = enforce::append_audit(
                    &audit_path,
                    "rejected",
                    &problem.id,
                    &enforce::hash_source(&source),
                    &suite_hash,
                ) {
                    return enforcement_failure(json, "E0708", e);
                }
                if json {
                    let json_errors = errors
                        .iter()
                        .map(|e| (enforcement_error_code(e).to_string(), e.clone()))
                        .collect::<Vec<_>>();
                    println!("{}", enforce::errors_json(&json_errors));
                } else {
                    print_enforcement_checklist(
                        &path,
                        &problem,
                        &problem_path,
                        &proof_path,
                        false,
                        &[],
                        &errors,
                        None,
                    );
                }
                return 1;
            }

            let key_id = enforcement_key_id();
            let approval_ok = if trusted {
                let Some(key) = key.as_ref() else {
                    return enforcement_failure(
                        json,
                        "E0706",
                        format!("{} is required in trusted mode", enforce::KEY_ENV),
                    );
                };
                if !approval_path.exists() {
                    return enforcement_failure(
                        json,
                        "E0706",
                        "trusted mode requires an existing approval; run with FI_ENFORCE_KEY to create it",
                    );
                }
                match enforce::read_approval(&approval_path).and_then(|a| {
                    enforce::verify_approval(
                        &a,
                        &proof,
                        &proof_text,
                        &suite_hash,
                        Some(key),
                        &previous_keys,
                    )
                }) {
                    Ok(()) => true,
                    Err(e) => {
                        return enforcement_failure(json, "E0707", e);
                    }
                }
            } else if let Some(key) = key.as_ref() {
                let text = enforce::approval_for(&proof, &proof_text, &suite_hash, key, &key_id);
                if let Err(e) = enforce::write_approval(&approval_path, &text) {
                    return enforcement_failure(json, "E0706", e);
                }
                match enforce::read_approval(&approval_path).and_then(|a| {
                    enforce::verify_approval(
                        &a,
                        &proof,
                        &proof_text,
                        &suite_hash,
                        Some(key),
                        &previous_keys,
                    )
                }) {
                    Ok(()) => true,
                    Err(e) => return enforcement_failure(json, "E0707", e),
                }
            } else if approval_path.exists() {
                match enforce::read_approval(&approval_path).and_then(|a| {
                    enforce::verify_approval(
                        &a,
                        &proof,
                        &proof_text,
                        &suite_hash,
                        None,
                        &previous_keys,
                    )
                }) {
                    Ok(()) => true,
                    Err(e) => return enforcement_failure(json, "E0707", e),
                }
            } else {
                false
            };

            if !approval_ok {
                let msg =
                    "CI approval missing; run in CI with enforcement key configured".to_string();
                if json {
                    return enforcement_failure(json, "E0706", msg);
                }
                print_enforcement_checklist(
                    &path,
                    &problem,
                    &problem_path,
                    &proof_path,
                    false,
                    &[],
                    &[msg],
                    None,
                );
                return 1;
            }

            if let Err(e) = enforce::append_audit(
                &audit_path,
                "verified",
                &problem.id,
                &enforce::hash_source(&source),
                &suite_hash,
            ) {
                return enforcement_failure(json, "E0708", e);
            }
            if let Err(e) = enforce::remove_problem(&problem_path) {
                eprintln!(
                    "fi: warning: could not remove problem `{}`: {e}",
                    problem_path.display()
                );
            }
            if json {
                println!(
                    "{}",
                    enforce::passed_json(&enforce::hash_source(&source), &tests, Some(&problem.id))
                );
            } else {
                print_enforcement_checklist(
                    &path,
                    &problem,
                    &problem_path,
                    &proof_path,
                    true,
                    &tests,
                    &[],
                    Some(&problem.id),
                );
            }
            0
        }
        "optimize" => {
            if let Err(code) = validate_flags(&args, &["--write"], &[]) {
                return code;
            }
            let Some(path) = positional_args(&args, "optimize", &[]).first().cloned() else {
                return usage("optimize needs a source file");
            };
            let write = args.iter().any(|arg| arg == "--write");
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let Some(program) = program else {
                return 1;
            };
            let results = match optimize_program(&program) {
                Ok(results) => results,
                Err(message) => return fail(message),
            };
            for result in &results {
                println!(
                    "fi: optimize `{}` selected {:?} for `{}` ({}/{} metric test(s) passed)",
                    result.name, result.candidate, result.prompt, result.passed, result.total
                );
            }
            if !write {
                return 0;
            }
            match apply_optimizations_to_source(&source, &program, &results) {
                Ok(optimized) => match fs::write(&path, optimized) {
                    Ok(()) => {
                        println!("fi: wrote optimized source to `{}`", path);
                        0
                    }
                    Err(error) => fail(format!("cannot write `{}`: {}", path, error)),
                },
                Err(message) => fail(message),
            }
        }
        "run" => {
            if let Err(code) = validate_flags(
                &args,
                &[
                    "--trace",
                    "--trace-jsonl",
                    "--stream",
                    "--seed",
                    "--jit",
                    "--allow-ffi",
                    "--allow-ffi-lib",
                    "--allow-py",
                    "--allow-py-module",
                ],
                &["--seed", "--allow-ffi-lib", "--allow-py-module"],
            ) {
                return code;
            }
            let seed_value_index = args.iter().position(|arg| arg == "--seed").map(|i| i + 1);
            let seed = match seed_value_index {
                Some(index) => match args.get(index).and_then(|value| value.parse::<u64>().ok()) {
                    Some(value) => value,
                    None => return usage("--seed needs a non-negative integer"),
                },
                None => 0,
            };
            let Some(path) = positional_args(
                &args,
                "run",
                &["--seed", "--allow-ffi-lib", "--allow-py-module"],
            )
            .first()
            .cloned() else {
                return usage("run needs a source file");
            };
            let trace = args.iter().any(|arg| arg == "--trace");
            let trace_jsonl = args.iter().any(|arg| arg == "--trace-jsonl");
            let stream = args.iter().any(|arg| arg == "--stream");
            let jit_flag = args.iter().any(|arg| arg == "--jit");
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, _syntax_program, diagnostics) = analyze(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let Some(program) = program else {
                return 1;
            };
            if jit_flag && !trace && !trace_jsonl && !stream && is_jittable(&program) {
                let jit_options = JitOptions {
                    allow_ffi: args.iter().any(|arg| arg == "--allow-ffi"),
                    ffi_allowed_libs: flag_values(&args, "--allow-ffi-lib"),
                };
                match Jit::compile_with_options(&program, &jit_options) {
                    Ok(mut engine) => {
                        if engine.main_returns_record() {
                            engine.run_main();
                        } else {
                            let result = engine.run_main_value();
                            println!("{}", result);
                        }
                        return 0;
                    }
                    Err(e) => {
                        if trace {
                            eprintln!("fi: jit fallback: {}", e);
                        }
                    }
                }
            }
            let options = VmOptions {
                trace,
                trace_jsonl,
                stream,
                seed,
                allow_ffi: args.iter().any(|arg| arg == "--allow-ffi"),
                ffi_allowed_libs: flag_values(&args, "--allow-ffi-lib"),
                allow_py: args.iter().any(|arg| arg == "--allow-py"),
                py_allowed_modules: flag_values(&args, "--allow-py-module"),
            };
            match run(&program, &options) {
                Ok(_) => 0,
                Err(diagnostic) => {
                    eprintln!(
                        "{}[{}]: {}",
                        diagnostic.severity, diagnostic.code, diagnostic.message
                    );
                    1
                }
            }
        }
        "build" => {
            if let Err(code) = validate_flags(
                &args,
                &[
                    "-o",
                    "--standalone",
                    "--backend",
                    "--allow-ffi",
                    "--allow-ffi-lib",
                    "--allow-py",
                    "--allow-py-module",
                ],
                &["-o", "--backend", "--allow-ffi-lib", "--allow-py-module"],
            ) {
                return code;
            }
            let standalone = args.iter().any(|arg| arg == "--standalone");
            let Some(path) = positional_args(
                &args,
                "build",
                &["-o", "--backend", "--allow-ffi-lib", "--allow-py-module"],
            )
            .first()
            .cloned() else {
                return usage("build needs a source file");
            };
            let backend = args
                .iter()
                .position(|arg| arg == "--backend")
                .and_then(|i| args.get(i + 1))
                .cloned()
                .unwrap_or_else(|| "bytecode".to_string());
            if backend != "bytecode" && backend != "llvm" {
                return usage(&format!("unknown backend `{}`", backend));
            }
            if standalone && backend == "llvm" {
                return usage("--standalone cannot be combined with --backend llvm");
            }
            let output = args
                .iter()
                .position(|arg| arg == "-o")
                .and_then(|i| args.get(i + 1))
                .map_or_else(
                    || {
                        if backend == "llvm" {
                            "a.out".to_string()
                        } else {
                            "out.fib".to_string()
                        }
                    },
                    String::clone,
                );
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, _syntax_program, diagnostics) = analyze(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let Some(program) = program else {
                return 1;
            };
            if backend == "llvm" {
                let extern_options = fi_llvm::ExternOptions {
                    allow_ffi: args.iter().any(|arg| arg == "--allow-ffi"),
                    allowed_libs: flag_values(&args, "--allow-ffi-lib"),
                };
                return match fi_llvm::compile_executable_with_options(
                    &program,
                    Path::new(&output),
                    &extern_options,
                ) {
                    Ok(()) => {
                        println!("fi: wrote native executable to `{}`", output);
                        0
                    }
                    Err(error) => fail(format!(
                        "cannot build native executable `{}`: {}",
                        output, error
                    )),
                };
            }
            match encode(&program) {
                Ok(bytes) => {
                    if standalone {
                        match build_standalone(&output, &bytes) {
                            Ok(()) => {
                                println!("fi: wrote standalone executable to `{}`", output);
                                0
                            }
                            Err(error) => {
                                fail(format!("cannot write standalone `{}`: {}", output, error))
                            }
                        }
                    } else {
                        match fs::write(&output, bytes) {
                            Ok(()) => {
                                println!("fi: wrote bytecode to `{}`", output);
                                0
                            }
                            Err(error) => fail(format!("cannot write `{}`: {}", output, error)),
                        }
                    }
                }
                Err(error) => fail(format!("cannot encode bytecode: {}", error)),
            }
        }
        "dis" => {
            if let Err(code) = validate_flags(&args, &[], &[]) {
                return code;
            }
            let Some(path) = positional_args(&args, "dis", &[]).first().cloned() else {
                return usage("dis needs a bytecode file");
            };
            match fs::read(&path) {
                Ok(bytes) => match decode(&bytes) {
                    Ok(program) => {
                        print!("{}", disassemble(&program));
                        0
                    }
                    Err(error) => fail(format!("cannot decode `{}`: {}", path, error)),
                },
                Err(error) => fail(format!("cannot read `{}`: {}", path, error)),
            }
        }
        "explain" => {
            if let Err(code) = validate_flags(&args, &[], &[]) {
                return code;
            }
            let Some(code) = positional_args(&args, "explain", &[]).first().cloned() else {
                return usage("explain needs an error code");
            };
            match explain(&code) {
                Some(text) => {
                    println!("{}: {}", code, text);
                    0
                }
                None => fail(format!("unknown diagnostic code `{}`", code)),
            }
        }
        "exec" => {
            if let Err(code) = validate_flags(
                &args,
                &[
                    "--trace",
                    "--trace-jsonl",
                    "--stream",
                    "--seed",
                    "--jit",
                    "--allow-ffi",
                    "--allow-ffi-lib",
                    "--allow-py",
                    "--allow-py-module",
                ],
                &["--seed", "--allow-ffi-lib", "--allow-py-module"],
            ) {
                return code;
            }
            let seed_value_index = args.iter().position(|arg| arg == "--seed").map(|i| i + 1);
            let seed = match seed_value_index {
                Some(index) => match args.get(index).and_then(|value| value.parse::<u64>().ok()) {
                    Some(value) => value,
                    None => return usage("--seed needs a non-negative integer"),
                },
                None => 0,
            };
            let Some(path) = positional_args(
                &args,
                "exec",
                &["--seed", "--allow-ffi-lib", "--allow-py-module"],
            )
            .first()
            .cloned() else {
                return usage("exec needs a bytecode file");
            };
            let trace = args.iter().any(|arg| arg == "--trace");
            let trace_jsonl = args.iter().any(|arg| arg == "--trace-jsonl");
            let stream = args.iter().any(|arg| arg == "--stream");
            let jit_flag = args.iter().any(|arg| arg == "--jit");
            let bytes = match fs::read(&path) {
                Ok(b) => b,
                Err(e) => return fail(format!("cannot read `{}`: {}", path, e)),
            };
            let program = match decode(&bytes) {
                Ok(p) => p,
                Err(e) => return fail(format!("cannot decode `{}`: {}", path, e)),
            };
            if jit_flag && !trace && !trace_jsonl && !stream && is_jittable(&program) {
                let jit_options = JitOptions {
                    allow_ffi: args.iter().any(|arg| arg == "--allow-ffi"),
                    ffi_allowed_libs: flag_values(&args, "--allow-ffi-lib"),
                };
                match Jit::compile_with_options(&program, &jit_options) {
                    Ok(mut engine) => {
                        if engine.main_returns_record() {
                            engine.run_main();
                        } else {
                            let result = engine.run_main_value();
                            println!("{}", result);
                        }
                        return 0;
                    }
                    Err(e) => {
                        if trace {
                            eprintln!("fi: jit fallback: {}", e);
                        }
                    }
                }
            }
            let options = VmOptions {
                trace,
                trace_jsonl,
                stream,
                seed,
                allow_ffi: args.iter().any(|arg| arg == "--allow-ffi"),
                ffi_allowed_libs: flag_values(&args, "--allow-ffi-lib"),
                allow_py: args.iter().any(|arg| arg == "--allow-py"),
                py_allowed_modules: flag_values(&args, "--allow-py-module"),
            };
            match run(&program, &options) {
                Ok(_) => 0,
                Err(diagnostic) => {
                    eprintln!(
                        "{}[{}]: {}",
                        diagnostic.severity, diagnostic.code, diagnostic.message
                    );
                    1
                }
            }
        }
        "help" | "--help" | "-h" => {
            print_help();
            0
        }
        "--version" | "-V" => {
            println!("fi {}", env!("CARGO_PKG_VERSION"));
            0
        }
        other => {
            eprintln!("fi: unknown command `{}`", other);
            print_help();
            1
        }
    }
}

fn build_standalone(output: &str, payload: &[u8]) -> std::io::Result<()> {
    let exe = env::current_exe()?;
    fs::copy(&exe, output)?;
    standalone::append_payload(Path::new(output), payload)?;
    Ok(())
}

fn analyze(
    source: &str,
) -> (
    Option<fi_ir::Program>,
    Option<fi_syntax::Program>,
    DiagnosticBag,
) {
    let (syntax_program, diagnostics) = analyze_source(source);
    if !diagnostics.is_empty() {
        return (None, None, diagnostics);
    }
    let syntax_program = syntax_program.unwrap();
    let ir_program = fi_codegen::compile(&syntax_program);
    (Some(ir_program), Some(syntax_program), diagnostics)
}

fn analyze_source(source: &str) -> (Option<fi_syntax::Program>, DiagnosticBag) {
    let (tokens, mut diagnostics) = fi_lexer::tokenize(source);
    let has_lex_errors = !diagnostics.is_empty();
    let (program, parse_errors) = parse(tokens);
    let has_parse_errors = !parse_errors.is_empty();
    diagnostics.extend(parse_errors);
    if !has_lex_errors && !has_parse_errors {
        let type_errors = typecheck(&program);
        diagnostics.extend(type_errors);
    }
    (Some(program), diagnostics)
}

fn run_program_tests(
    program: &SyntaxProgram,
    quiet: bool,
    options: &VmOptions,
) -> (usize, HashSet<String>) {
    let bytecode = fi_codegen::compile(program);
    let mut failed = 0;
    let mut passed = HashSet::new();
    for test in &program.tests {
        match run_function(&bytecode, &test_function_name(&test.name), options) {
            Ok(_) => {
                if !quiet {
                    println!("fi: test `{}` ... ok", test.name);
                }
                passed.insert(test.name.clone());
            }
            Err(diagnostic) => {
                eprintln!("fi: test `{}` ... FAILED", test.name);
                eprintln!(
                    "{}[{}]: {}",
                    diagnostic.severity, diagnostic.code, diagnostic.message
                );
                failed += 1;
            }
        }
    }
    (failed, passed)
}

fn enforcement_error_code(error: &str) -> &'static str {
    let lower = error.to_ascii_lowercase();
    if lower.starts_with("toolchain mismatch") {
        "E0703"
    } else if lower.contains("problem mismatch")
        || lower.contains("source mismatch")
        || lower.contains("approval")
        || lower.contains("proof hash")
    {
        "E0707"
    } else if lower.contains("missing resolution")
        || lower.contains("duplicate resolution")
        || lower.contains("unknown diagnostic id")
        || lower.contains("must have status")
        || lower.contains("needs at least one regression test")
        || lower.contains("unknown test")
        || lower.contains("failing test")
        || lower.contains("new regression test")
        || lower.contains("has no assert")
        || lower.contains("copies baseline test")
        || lower.contains("suite mismatch")
        || lower.contains("no diagnostics")
        || lower.contains("no tests found")
    {
        "E0704"
    } else {
        "E0702"
    }
}

#[allow(clippy::too_many_arguments)]
fn print_enforcement_checklist(
    path: &str,
    problem: &enforce::Problem,
    problem_path: &Path,
    proof_path: &Path,
    passed: bool,
    tests: &[String],
    errors: &[String],
    problem_id: Option<&str>,
) {
    if passed {
        println!("fi: PASS `{}`", path);
        println!("  [x] Checks passed");
        println!("  [x] Tests passed ({} test(s))", tests.len());
        println!(
            "  [x] Proof accepted{}",
            problem_id.map(|id| format!(" ({id})")).unwrap_or_default()
        );
        println!("  [x] CI approval present");
        return;
    }
    println!("fi: FAIL `{}`", path);
    let checks_ok = problem.diagnostics.is_empty();
    println!("  [{}] Checks passed", if checks_ok { "x" } else { " " });
    if !checks_ok {
        for d in &problem.diagnostics {
            println!("      - {} {}: {}", d.id, d.code, d.message);
        }
        println!("  [ ] Problem file: {}", problem_path.display());
        println!("  [ ] Proof file: {}", proof_path.display());
        println!(
            "  Next: fix diagnostics, add regression test(s), update proof, run `fi enforce {}`",
            path
        );
    } else {
        println!("  [x] Tests passed");
        println!("  [ ] Proof accepted: {}", proof_path.display());
        for e in errors {
            println!("      - {e}");
        }
        println!("  Next: update proof and run `fi enforce {}`", path);
    }
}

fn enforcement_failure(json: bool, code: &str, message: impl Into<String>) -> u8 {
    let message = message.into();
    if json {
        println!("{}", enforce::error_json(code, &message));
    } else {
        eprintln!("error[{code}]: {message}");
    }
    1
}

fn optimize_program(program: &SyntaxProgram) -> Result<Vec<OptimizationResult>, String> {
    let mut results = Vec::new();
    for optimize in &program.optimizes {
        let mut best: Option<(String, usize)> = None;
        for candidate in &optimize.candidates {
            let mut candidate_program = program.clone();
            if !replace_first_prompt_string(
                &mut candidate_program,
                &optimize.prompt.name,
                candidate,
            ) {
                return Err(format!(
                    "prompt `{}` has no string literal to optimize",
                    optimize.prompt.name
                ));
            }
            if !typecheck(&candidate_program).is_empty() {
                continue;
            }
            let bytecode = fi_codegen::compile(&candidate_program);
            let mut passed = 0;
            for metric in &optimize.metrics {
                if run_function(
                    &bytecode,
                    &test_function_name(metric),
                    &VmOptions::default(),
                )
                .is_ok()
                {
                    passed += 1;
                }
            }
            let should_replace = match &best {
                Some((_, best_passed)) => passed > *best_passed,
                None => true,
            };
            if should_replace {
                best = Some((candidate.clone(), passed));
            }
        }
        let Some((candidate, passed)) = best else {
            return Err(format!("optimize `{}` has no candidates", optimize.name));
        };
        results.push(OptimizationResult {
            name: optimize.name.clone(),
            prompt: optimize.prompt.name.clone(),
            candidate,
            passed,
            total: optimize.metrics.len(),
        });
    }
    Ok(results)
}

fn replace_first_prompt_string(
    program: &mut SyntaxProgram,
    prompt_name: &str,
    value: &str,
) -> bool {
    let Some(prompt) = program
        .prompts
        .iter_mut()
        .find(|prompt| prompt.name.name == prompt_name)
    else {
        return false;
    };
    replace_first_expr_string(prompt.body.as_mut(), value)
}

fn replace_first_expr_string(expr: &mut Expr, value: &str) -> bool {
    match expr {
        Expr::Str(old, _) => {
            *old = value.to_string();
            true
        }
        Expr::Unary { expr, .. } => replace_first_expr_string(expr, value),
        Expr::Binary { lhs, rhs, .. } => {
            replace_first_expr_string(lhs, value) || replace_first_expr_string(rhs, value)
        }
        Expr::Call { callee, args, .. } => {
            replace_first_expr_string(callee, value)
                || args
                    .iter_mut()
                    .any(|arg| replace_first_expr_string(arg, value))
        }
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            replace_first_expr_string(cond, value)
                || replace_first_block_string(then_branch, value)
                || else_branch
                    .as_mut()
                    .is_some_and(|block| replace_first_block_string(block, value))
        }
        Expr::Block(block) => replace_first_block_string(block, value),
        Expr::Tensor(items, _) => items
            .iter_mut()
            .any(|item| replace_first_expr_string(item, value)),
        Expr::Agent { body, .. } | Expr::Chain { body, .. } => {
            replace_first_block_string(body, value)
        }
        Expr::FieldAccess { value: inner, .. } => replace_first_expr_string(inner, value),
        _ => false,
    }
}

fn replace_first_block_string(block: &mut Block, value: &str) -> bool {
    for stmt in &mut block.stmts {
        if replace_first_stmt_string(stmt, value) {
            return true;
        }
    }
    block
        .tail
        .as_mut()
        .is_some_and(|tail| replace_first_expr_string(tail, value))
}

fn replace_first_stmt_string(stmt: &mut Stmt, value: &str) -> bool {
    match stmt {
        Stmt::Let { value: expr, .. }
        | Stmt::Assign { value: expr, .. }
        | Stmt::Expr { value: expr, .. }
        | Stmt::Return { value: expr, .. } => replace_first_expr_string(expr, value),
        Stmt::While { body, .. } => replace_first_block_string(body, value),
        Stmt::Assert { .. } | Stmt::Check { .. } => false,
    }
}

fn first_prompt_string_span(program: &SyntaxProgram, prompt_name: &str) -> Option<Span> {
    let prompt = program
        .prompts
        .iter()
        .find(|prompt| prompt.name.name == prompt_name)?;
    first_expr_string_span(&prompt.body)
}

fn first_expr_string_span(expr: &Expr) -> Option<Span> {
    match expr {
        Expr::Str(_, span) => Some(*span),
        Expr::Unary { expr, .. } => first_expr_string_span(expr),
        Expr::Binary { lhs, rhs, .. } => {
            first_expr_string_span(lhs).or_else(|| first_expr_string_span(rhs))
        }
        Expr::Call { callee, args, .. } => {
            first_expr_string_span(callee).or_else(|| args.iter().find_map(first_expr_string_span))
        }
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => first_expr_string_span(cond)
            .or_else(|| first_block_string_span(then_branch))
            .or_else(|| else_branch.as_ref().and_then(first_block_string_span)),
        Expr::Block(block) => first_block_string_span(block),
        Expr::Tensor(items, _) => items.iter().find_map(first_expr_string_span),
        Expr::Agent { body, .. } | Expr::Chain { body, .. } => first_block_string_span(body),
        Expr::FieldAccess { value, .. } => first_expr_string_span(value),
        _ => None,
    }
}

fn first_block_string_span(block: &Block) -> Option<Span> {
    block
        .stmts
        .iter()
        .find_map(first_stmt_string_span)
        .or_else(|| {
            block
                .tail
                .as_ref()
                .and_then(|tail| first_expr_string_span(tail))
        })
}

fn first_stmt_string_span(stmt: &Stmt) -> Option<Span> {
    match stmt {
        Stmt::Let { value, .. }
        | Stmt::Assign { value, .. }
        | Stmt::Expr { value, .. }
        | Stmt::Return { value, .. } => first_expr_string_span(value),
        Stmt::While { body, .. } => first_block_string_span(body),
        Stmt::Assert { .. } | Stmt::Check { .. } => None,
    }
}

fn apply_optimizations_to_source(
    source: &str,
    program: &SyntaxProgram,
    results: &[OptimizationResult],
) -> Result<String, String> {
    let mut patches = Vec::new();
    for result in results {
        let span = first_prompt_string_span(program, &result.prompt).ok_or_else(|| {
            format!(
                "prompt `{}` has no string literal to optimize",
                result.prompt
            )
        })?;
        patches.push((
            span,
            format!("\"{}\"", escape_source_string(&result.candidate)),
        ));
    }
    patches.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    let mut optimized = source.to_string();
    for (span, replacement) in patches {
        if span.start > span.end || span.end > optimized.len() {
            return Err("invalid source span while writing optimized source".to_string());
        }
        optimized.replace_range(span.start..span.end, &replacement);
    }
    Ok(optimized)
}

fn escape_source_string(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn report(diagnostics: &DiagnosticBag, source: &str, file: &str) {
    if diagnostics.is_empty() {
        return;
    }
    eprint!("{}", diagnostics.render_all(source, file));
}

fn usage(message: &str) -> u8 {
    eprintln!("fi: {}", message);
    print_help();
    1
}

fn fail(message: String) -> u8 {
    eprintln!("fi: {}", message);
    1
}

fn flag_path(args: &[String], flag: &str) -> Result<Option<String>, String> {
    match args.iter().position(|arg| arg == flag) {
        Some(index) => match args.get(index + 1) {
            Some(path) => Ok(Some(path.clone())),
            None => Err(format!("{flag} needs a path")),
        },
        None => Ok(None),
    }
}

fn flag_values(args: &[String], flag: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            if let Some(v) = args.get(i + 1) {
                values.push(v.clone());
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    values
}

fn enforcement_trusted_mode() -> bool {
    std::env::var("FI_ENFORCE_TRUSTED")
        .ok()
        .map(|value| {
            let value = value.trim().to_ascii_lowercase();
            matches!(value.as_str(), "1" | "true" | "yes" | "required")
        })
        .unwrap_or(false)
}

fn enforcement_key_optional() -> Result<Option<String>, String> {
    match std::env::var(enforce::KEY_ENV) {
        Ok(key) if !key.is_empty() => {
            if key.len() < enforce::KEY_MIN_BYTES {
                return Err(format!(
                    "{} must be at least {} bytes",
                    enforce::KEY_ENV,
                    enforce::KEY_MIN_BYTES
                ));
            }
            Ok(Some(key))
        }
        _ => {
            if enforcement_trusted_mode() {
                Err(format!(
                    "{} is required in trusted enforcement mode",
                    enforce::KEY_ENV
                ))
            } else {
                Ok(None)
            }
        }
    }
}

fn enforcement_previous_keys() -> Result<Vec<String>, String> {
    let Ok(raw) = std::env::var(enforce::PREV_KEYS_ENV) else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::new();
    for part in raw.split(',') {
        let key = part.trim();
        if key.is_empty() {
            continue;
        }
        if key.len() < enforce::KEY_MIN_BYTES {
            return Err(format!(
                "{} keys must be at least {} bytes",
                enforce::PREV_KEYS_ENV,
                enforce::KEY_MIN_BYTES
            ));
        }
        keys.push(key.to_string());
    }
    Ok(keys)
}

fn enforcement_key_id() -> String {
    std::env::var(enforce::KEY_ID_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| enforce::DEFAULT_KEY_ID.to_string())
}

fn positional_args(args: &[String], command: &str, value_flags: &[&str]) -> Vec<String> {
    let mut values = Vec::new();
    let mut skip_value = false;
    for arg in args.iter().skip(1) {
        if skip_value {
            skip_value = false;
            continue;
        }
        if value_flags.contains(&arg.as_str()) {
            skip_value = true;
            continue;
        }
        if !arg.starts_with('-') && arg != command {
            values.push(arg.clone());
        }
    }
    values
}

fn validate_flags(args: &[String], allowed: &[&str], value_flags: &[&str]) -> Result<(), u8> {
    let mut skip_value = false;
    for arg in args.iter().skip(1) {
        if skip_value {
            skip_value = false;
            continue;
        }
        if value_flags.contains(&arg.as_str()) {
            skip_value = true;
            continue;
        }
        if arg.starts_with('-') && !allowed.contains(&arg.as_str()) {
            return Err(usage(&format!("unknown option `{}`", arg)));
        }
    }
    Ok(())
}

fn print_help() {
    println!("fi - a language designed for machine-generated code\n");
    println!("usage:");
    println!("  fi check <file.fi>          check types, effects, and tensor shapes");
    println!(
        "  fi test <file.fi> [--allow-ffi] [--allow-ffi-lib <path>] [--allow-py] [--allow-py-module <name>]"
    );
    println!("                             run source-level test blocks");
    println!(
        "  fi enforce <file.fi> [--proof <file>] [--json] [--allow-ffi] [--allow-ffi-lib <path>] [--allow-py] [--allow-py-module <name>]"
    );
    println!(
        "                             fail-closed enforcement gate with readable problem/proof"
    );
    println!("  fi optimize <file.fi> [--write]");
    println!("                             score prompt candidates against test metrics");
    println!(
        "  fi run <file.fi> [--trace] [--trace-jsonl] [--stream] [--seed N] [--jit] [--allow-ffi] [--allow-ffi-lib <path>] [--allow-py] [--allow-py-module <name>]"
    );
    println!("                             compile and run a program");
    println!("  fi build <file.fi> [-o out] [--standalone] [--backend llvm]");
    println!("                             emit FIBC bytecode, a standalone executable, or a native LLVM executable");
    println!("  fi dis <out.fib>            disassemble bytecode");
    println!(
        "  fi exec <out.fib> [--trace] [--trace-jsonl] [--stream] [--seed N] [--jit] [--allow-ffi] [--allow-ffi-lib <path>] [--allow-py] [--allow-py-module <name>]"
    );
    println!("                             run compiled bytecode");
    println!("  fi explain <E0301>          explain a diagnostic code");
    println!("  fi --version                print the Fi version");
}

#[cfg(test)]
mod tests {
    use super::*;
    use fi_ir::Value;

    fn run_example(source: &str) -> Result<Value, String> {
        let (program, _syntax_program, diagnostics) = analyze(source);
        if !diagnostics.is_empty() {
            return Err(diagnostics.render_all(source, "example.fi"));
        }
        let program = program.ok_or_else(|| "no program".to_string())?;
        run(&program, &VmOptions::default()).map_err(|error| error.message.clone())
    }

    #[test]
    fn runs_hello_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/hello.fi")).unwrap(),
            Value::Int(42)
        );
    }

    #[test]
    fn runs_tensor_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/tensor.fi")).unwrap(),
            Value::Float(0.0)
        );
    }

    #[test]
    fn runs_agent_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/agent.fi")).unwrap(),
            Value::Unit
        );
    }

    #[test]
    fn runs_structured_example() {
        let source = "record Person { name: str, age: int, } fn main() -> unit effects agent { agent \"a\" { let p: Person = ask_as(\"profile\", schema(\"Person\")); assert p.name == \"name\", \"canonical name\"; } }";
        assert_eq!(run_example(source).unwrap(), Value::Unit);
    }

    #[test]
    fn runs_prompt_workflow_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/prompts.fi")).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn runs_branch_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/branch.fi")).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn runs_tools_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/tools.fi")).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn optimizer_selects_metric_passing_candidate() {
        let source = "prompt Greet(name: str) -> str { \"Hello, \" + name } test \"greeting\" { @@assert Greet(\"Fi\") == \"Hello, Fi\", \"greeting\"; } optimize \"best\" { prompt Greet; candidates \"Hi, \", \"Hello, \"; metrics \"greeting\"; }";
        let (program, diagnostics) = analyze_source(source);
        assert!(
            !diagnostics.has_errors(),
            "{}",
            diagnostics.render_all(source, "optimize.fi")
        );
        let program = program.unwrap();
        let results = optimize_program(&program).unwrap();
        assert_eq!(
            results,
            vec![OptimizationResult {
                name: "best".to_string(),
                prompt: "Greet".to_string(),
                candidate: "Hello, ".to_string(),
                passed: 1,
                total: 1,
            }]
        );
        let optimized = apply_optimizations_to_source(source, &program, &results).unwrap();
        assert!(optimized.contains("\"Hello, \" + name"));
    }

    #[test]
    fn build_exec_round_trip() {
        let source = "fn main() -> int { 1 + 2 * 3 }";
        let (program, diagnostics) = analyze_source(source);
        assert!(!diagnostics.has_errors());
        let ir = fi_codegen::compile(&program.unwrap());
        let bytes = fi_ir::encode(&ir).unwrap();
        let decoded = fi_ir::decode(&bytes).unwrap();
        let options = VmOptions::default();
        let result = run(&decoded, &options).unwrap();
        assert_eq!(result, Value::Int(7));
    }

    #[test]
    fn standalone_trailer_round_trip() {
        let payload = b"FIBC_TEST_PAYLOAD";
        let tmp = std::env::temp_dir().join("fi_standalone_test.bin");
        fs::write(&tmp, b"fake_exe_prefix").unwrap();
        standalone::append_payload(&tmp, payload).unwrap();
        let loaded = standalone::read_payload_from(&tmp).unwrap();
        assert_eq!(loaded, Some(payload.to_vec()));
        fs::remove_file(&tmp).unwrap();
    }

    #[test]
    fn standalone_trailer_absent() {
        let tmp = std::env::temp_dir().join("fi_no_trailer.bin");
        fs::write(&tmp, b"plain binary without trailer").unwrap();
        let loaded = standalone::read_payload_from(&tmp).unwrap();
        assert!(loaded.is_none());
        fs::remove_file(&tmp).unwrap();
    }

    #[test]
    fn runs_source_tests() {
        let source = include_str!("../../../examples/tests.fi");
        let (program, diagnostics) = analyze_source(source);
        assert!(
            !diagnostics.has_errors(),
            "{}",
            diagnostics.render_all(source, "tests.fi")
        );
        let program = program.unwrap();
        let bytecode = fi_codegen::compile(&program);
        assert!(!program.tests.is_empty());
        for test in &program.tests {
            run_function(
                &bytecode,
                &test_function_name(&test.name),
                &VmOptions::default(),
            )
            .unwrap_or_else(|error| panic!("test `{}`: {}", test.name, error.message));
        }
    }

    #[test]
    fn positional_args_skip_option_values() {
        let args = vec![
            "build".to_string(),
            "-o".to_string(),
            "out.fib".to_string(),
            "examples/hello.fi".to_string(),
        ];
        assert_eq!(
            positional_args(&args, "build", &["-o"]),
            vec!["examples/hello.fi".to_string()]
        );
    }

    #[test]
    fn validate_flags_rejects_unknown_options() {
        let args = vec![
            "run".to_string(),
            "examples/hello.fi".to_string(),
            "--trace-json".to_string(),
        ];
        assert!(validate_flags(
            &args,
            &["--trace", "--trace-jsonl", "--stream", "--seed"],
            &["--seed"]
        )
        .is_err());
    }
}
