use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::Path;

use fi_diagnostics::{explain, DiagnosticBag};
use fi_ir::{decode, disassemble, encode, test_function_name};
use fi_parser::parse;
use fi_syntax::{Block, Expr, Program as SyntaxProgram, Span, Stmt};
use fi_typeck::check as typecheck;
use fi_vm::{run, run_function, VmOptions};

mod enforce;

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
            if let Err(code) = validate_flags(&args, &[], &[]) {
                return code;
            }
            let Some(path) = positional_args(&args, "test", &[]).first().cloned() else {
                return usage("test needs a source file");
            };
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
            for test in &program.tests {
                match run_function(
                    &bytecode,
                    &test_function_name(&test.name),
                    &VmOptions::default(),
                ) {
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
                    "--receipt",
                    "--attest",
                    "--attest-verify",
                    "--json",
                    "--require-key",
                ],
                &["--receipt", "--attest", "--attest-verify"],
            ) {
                return code;
            }
            let json = args.iter().any(|arg| arg == "--json");
            let require_key =
                args.iter().any(|arg| arg == "--require-key") || enforcement_trusted_mode();
            let receipt_path = match flag_path(&args, "--receipt") {
                Ok(path) => path,
                Err(message) => {
                    if json {
                        return enforcement_failure(json, "E0702", message);
                    }
                    return usage(&message);
                }
            };
            let attest_path = match flag_path(&args, "--attest") {
                Ok(path) => path,
                Err(message) => {
                    if json {
                        return enforcement_failure(json, "E0702", message);
                    }
                    return usage(&message);
                }
            };
            let attest_verify_path = match flag_path(&args, "--attest-verify") {
                Ok(path) => path,
                Err(message) => {
                    if json {
                        return enforcement_failure(json, "E0702", message);
                    }
                    return usage(&message);
                }
            };
            if attest_path.is_some() && attest_verify_path.is_some() {
                return enforcement_failure(
                    json,
                    "E0702",
                    "use only one of --attest or --attest-verify",
                );
            }
            if receipt_path.is_none() && (attest_path.is_some() || attest_verify_path.is_some()) {
                return enforcement_failure(json, "E0702", "attestation requires --receipt");
            }
            let Some(path) = positional_args(
                &args,
                "enforce",
                &["--receipt", "--attest", "--attest-verify"],
            )
            .first()
            .cloned() else {
                if json {
                    return enforcement_failure(json, "E0704", "enforce needs a source file");
                }
                return usage("enforce needs a source file");
            };
            let Ok(source) = fs::read_to_string(&path) else {
                if json {
                    return enforcement_failure(json, "E0704", format!("cannot read `{}`", path));
                }
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            let challenge_path = enforce::challenge_path(&path);
            if let Some(receipt_path) = receipt_path {
                let challenge = match enforce::read_challenge(&challenge_path) {
                    Ok(challenge) => challenge,
                    Err(error) => {
                        let code = if challenge_path.exists() {
                            "E0702"
                        } else {
                            "E0705"
                        };
                        return enforcement_failure(json, code, error);
                    }
                };
                let enforcement_key = match enforcement_key_optional() {
                    Ok(key) => key,
                    Err(error) => return enforcement_failure(json, "E0706", error),
                };
                if let Some(key) = &enforcement_key {
                    let key_id = enforcement_key_id();
                    let verified = enforce::verify_challenge_mac(&challenge_path, key, &key_id);
                    if let Err(error) = verified {
                        return enforcement_failure(json, "E0708", error);
                    }
                } else if require_key {
                    return enforcement_failure(
                        json,
                        "E0708",
                        format!(
                            "{} is required to verify challenge MAC in trusted mode",
                            enforce::KEY_ENV
                        ),
                    );
                }
                let (receipt, receipt_text) = match enforce::read_receipt(Path::new(&receipt_path))
                {
                    Ok(receipt) => receipt,
                    Err(error) => return enforcement_failure(json, "E0702", error),
                };
                if let Some(key) = &enforcement_key {
                    let key_id = enforcement_key_id();
                    let receipt_verified =
                        enforce::verify_receipt_mac(Path::new(&receipt_path), key, &key_id);
                    if let Err(error) = receipt_verified {
                        return enforcement_failure(json, "E0709", error);
                    }
                } else if require_key {
                    return enforcement_failure(
                        json,
                        "E0709",
                        format!(
                            "{} is required to verify receipt MAC in trusted mode",
                            enforce::KEY_ENV
                        ),
                    );
                }
                if !diagnostics.is_empty() {
                    report(&diagnostics, &source, &path);
                    return enforcement_failure(
                        json,
                        "E0704",
                        format!("{} diagnostic(s) remain", diagnostics.len()),
                    );
                }
                let Some(program) = program else {
                    return enforcement_failure(json, "E0704", "source did not produce a program");
                };
                if program.tests.is_empty() {
                    return enforcement_failure(json, "E0704", "no tests found");
                }
                let (failed, passed) = run_program_tests(&program, json);
                if failed > 0 {
                    return enforcement_failure(json, "E0704", format!("{failed} test(s) failed"));
                }
                let tests = program
                    .tests
                    .iter()
                    .map(|test| test.name.clone())
                    .collect::<Vec<_>>();
                let errors = enforce::verify_receipt(
                    &challenge,
                    &receipt,
                    &fi_diagnostics::toolchain_fingerprint(),
                    &enforce::hash_source(&source),
                    &tests,
                    &passed,
                );
                if !errors.is_empty() {
                    if json {
                        let json_errors = errors
                            .iter()
                            .map(|error| (enforcement_error_code(error).to_string(), error.clone()))
                            .collect::<Vec<_>>();
                        println!("{}", enforce::errors_json(&json_errors));
                    } else {
                        for error in &errors {
                            eprintln!("error[{}]: {error}", enforcement_error_code(error));
                        }
                    }
                    return 1;
                }
                if let Some(path) = attest_path {
                    let Some(key) = enforcement_key.as_ref() else {
                        return enforcement_failure(
                            json,
                            "E0706",
                            format!("{} is not set", enforce::KEY_ENV),
                        );
                    };
                    let key_id = enforcement_key_id();
                    let text = enforce::attestation_for(&receipt, &receipt_text, key, &key_id);
                    if let Err(error) = enforce::write_attestation(Path::new(&path), &text) {
                        return enforcement_failure(json, "E0706", error);
                    }
                } else if require_key {
                    return enforcement_failure(
                        json,
                        "E0706",
                        "attestation is required in trusted enforcement mode; use --attest <file>",
                    );
                }
                if let Some(path) = attest_verify_path {
                    let Some(key) = enforcement_key.as_ref() else {
                        return enforcement_failure(
                            json,
                            "E0706",
                            format!("{} is not set", enforce::KEY_ENV),
                        );
                    };
                    let text = match fs::read_to_string(&path) {
                        Ok(text) => text,
                        Err(error) => {
                            return enforcement_failure(
                                json,
                                "E0706",
                                format!("cannot read `{}`: {error}", path),
                            );
                        }
                    };
                    let key_id = enforcement_key_id();
                    let errors =
                        enforce::verify_attestation(&text, &receipt, &receipt_text, key, &key_id);
                    if !errors.is_empty() {
                        if json {
                            println!("{}", enforce::errors_json(&errors));
                        } else {
                            for (code, message) in &errors {
                                eprintln!("error[{code}]: {message}");
                            }
                        }
                        return 1;
                    }
                }
                if let Err(error) = enforce::remove_challenge(&challenge_path) {
                    eprintln!(
                        "fi: warning: could not remove challenge `{}`: {}",
                        challenge_path.display(),
                        error
                    );
                }
                if json {
                    println!(
                        "{}",
                        enforce::passed_json(
                            &enforce::hash_source(&source),
                            &tests,
                            Some(&challenge.id)
                        )
                    );
                } else {
                    println!("fi: enforcement gate passed for `{}`", path);
                }
                return 0;
            }
            if !diagnostics.is_empty() {
                if challenge_path.exists() {
                    return enforcement_failure(
                        json,
                        "E0701",
                        format!(
                            "open challenge `{}` exists; provide --receipt or remove it explicitly",
                            challenge_path.display()
                        ),
                    );
                }
                let enforcement_key = match enforcement_key_optional() {
                    Ok(key) => key,
                    Err(error) => return enforcement_failure(json, "E0706", error),
                };
                let challenge = enforce::challenge_from(&source, program.as_ref(), &diagnostics);
                if let Err(error) = enforce::write_challenge(&challenge_path, &challenge) {
                    return enforcement_failure(json, "E0701", error);
                }
                if let Some(key) = &enforcement_key {
                    let key_id = enforcement_key_id();
                    let signed = enforce::sign_challenge(&challenge_path, key, &key_id);
                    if let Err(error) = signed {
                        let _ = enforce::remove_challenge(&challenge_path);
                        return enforcement_failure(json, "E0706", error);
                    }
                } else if require_key {
                    let _ = enforce::remove_challenge(&challenge_path);
                    return enforcement_failure(
                        json,
                        "E0706",
                        format!(
                            "{} is required to sign challenges in trusted mode",
                            enforce::KEY_ENV
                        ),
                    );
                }
                report(&diagnostics, &source, &path);
                if json {
                    println!("{}", enforce::challenge_json(&challenge, &challenge_path));
                } else {
                    eprintln!(
                        "fi: enforcement challenge `{}` written to `{}`",
                        challenge.id,
                        challenge_path.display()
                    );
                    eprintln!(
                        "fi: fix every diagnostic, add regression tests, then run `fi enforce {} --receipt <receipt>`",
                        path
                    );
                }
                return 1;
            }
            if challenge_path.exists() {
                return enforcement_failure(
                    json,
                    "E0701",
                    format!(
                        "open challenge `{}` exists; provide --receipt or remove it explicitly",
                        challenge_path.display()
                    ),
                );
            }
            let Some(program) = program else {
                return enforcement_failure(json, "E0704", "source did not produce a program");
            };
            if program.tests.is_empty() {
                return enforcement_failure(
                    json,
                    "E0704",
                    "no tests found; enforcement requires at least one test",
                );
            }
            let tests = program
                .tests
                .iter()
                .map(|test| test.name.clone())
                .collect::<Vec<_>>();
            let (failed, _) = run_program_tests(&program, json);
            if failed > 0 {
                return enforcement_failure(json, "E0704", format!("{failed} test(s) failed"));
            }
            if json {
                println!(
                    "{}",
                    enforce::passed_json(&enforce::hash_source(&source), &tests, None)
                );
            } else {
                println!("fi: enforcement gate passed for `{}`", path);
            }
            0
        }
        "sign-receipt" => {
            if let Err(code) = validate_flags(&args, &[], &[]) {
                return code;
            }
            let positional = positional_args(&args, "sign-receipt", &[]);
            let Some(path) = positional.first().cloned() else {
                return usage("sign-receipt needs a receipt file");
            };
            let key = match enforcement_key_optional() {
                Ok(Some(key)) => key,
                Ok(None) => {
                    if enforcement_trusted_mode() {
                        return enforcement_failure(
                            false,
                            "E0706",
                            format!(
                                "{} is required to sign receipts in trusted mode",
                                enforce::KEY_ENV
                            ),
                        );
                    }
                    return enforcement_failure(
                        false,
                        "E0706",
                        format!("{} is not set", enforce::KEY_ENV),
                    );
                }
                Err(error) => return enforcement_failure(false, "E0706", error),
            };
            let key_id = enforcement_key_id();
            let result = enforce::sign_receipt(Path::new(&path), &key, &key_id);
            if let Err(error) = result {
                return enforcement_failure(false, "E0709", error);
            }
            println!("fi: signed receipt `{}` with key id `{}`", path, key_id);
            0
        }
        "verify-attestation" => {
            if let Err(code) = validate_flags(
                &args,
                &["--receipt", "--source", "--json"],
                &["--receipt", "--source"],
            ) {
                return code;
            }
            let json = args.iter().any(|arg| arg == "--json");
            let receipt_path = match flag_path(&args, "--receipt") {
                Ok(Some(path)) => path,
                Ok(None) => {
                    return enforcement_failure(
                        json,
                        "E0702",
                        "verify-attestation requires --receipt",
                    );
                }
                Err(message) => {
                    if json {
                        return enforcement_failure(json, "E0702", message);
                    }
                    return usage(&message);
                }
            };
            let source_path = match flag_path(&args, "--source") {
                Ok(path) => path,
                Err(message) => {
                    if json {
                        return enforcement_failure(json, "E0704", message);
                    }
                    return usage(&message);
                }
            };
            let positional =
                positional_args(&args, "verify-attestation", &["--receipt", "--source"]);
            let Some(path) = positional.first().cloned() else {
                if json {
                    return enforcement_failure(
                        json,
                        "E0706",
                        "verify-attestation needs an attestation file",
                    );
                }
                return usage("verify-attestation needs an attestation file");
            };
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    return enforcement_failure(
                        json,
                        "E0706",
                        format!("cannot read `{}`: {error}", path),
                    );
                }
            };
            let (receipt, receipt_text) = match enforce::read_receipt(Path::new(&receipt_path)) {
                Ok(receipt) => receipt,
                Err(error) => return enforcement_failure(json, "E0702", error),
            };
            let key = match enforcement_key() {
                Ok(key) => key,
                Err(error) => return enforcement_failure(json, "E0706", error),
            };
            let key_id = enforcement_key_id();
            let errors = enforce::verify_attestation(&text, &receipt, &receipt_text, &key, &key_id);
            if !errors.is_empty() {
                if json {
                    println!("{}", enforce::errors_json(&errors));
                } else {
                    for (code, message) in &errors {
                        eprintln!("error[{code}]: {message}");
                    }
                }
                return 1;
            }
            if let Some(source_path) = source_path {
                let source = match fs::read_to_string(&source_path) {
                    Ok(source) => source,
                    Err(error) => {
                        return enforcement_failure(
                            json,
                            "E0704",
                            format!("cannot read `{}`: {error}", source_path),
                        );
                    }
                };
                let source_hash = enforce::hash_source(&source);
                if source_hash != receipt.source {
                    let errors = vec![(
                        "E0707".to_string(),
                        format!(
                            "source hash `{source_hash}` does not match receipt `{}`",
                            receipt.source
                        ),
                    )];
                    if json {
                        println!("{}", enforce::errors_json(&errors));
                    } else {
                        for (code, message) in &errors {
                            eprintln!("error[{code}]: {message}");
                        }
                    }
                    return 1;
                }
            }
            if json {
                println!(
                    "{{\"status\":\"passed\",\"attestation\":\"{}\",\"receipt\":\"{}\"}}",
                    enforce::json_escape(&path),
                    enforce::json_escape(&receipt_path)
                );
            } else {
                println!("fi: attestation verified for `{}`", path);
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
                &["--trace", "--trace-jsonl", "--stream", "--seed"],
                &["--seed"],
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
            let Some(path) = positional_args(&args, "run", &["--seed"]).first().cloned() else {
                return usage("run needs a source file");
            };
            let trace = args.iter().any(|arg| arg == "--trace");
            let trace_jsonl = args.iter().any(|arg| arg == "--trace-jsonl");
            let stream = args.iter().any(|arg| arg == "--stream");
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let Some(program) = program else {
                return 1;
            };
            let options = VmOptions {
                trace,
                trace_jsonl,
                stream,
                seed,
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
            if let Err(code) = validate_flags(&args, &["-o"], &["-o"]) {
                return code;
            }
            let Some(path) = positional_args(&args, "build", &["-o"]).first().cloned() else {
                return usage("build needs a source file");
            };
            let output = args
                .iter()
                .position(|arg| arg == "-o")
                .and_then(|i| args.get(i + 1))
                .map_or_else(|| "out.fib".to_string(), String::clone);
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze(&source);
            report(&diagnostics, &source, &path);
            if !diagnostics.is_empty() {
                return 1;
            }
            let Some(program) = program else {
                return 1;
            };
            match encode(&program) {
                Ok(bytes) => match fs::write(&output, bytes) {
                    Ok(()) => {
                        println!("fi: wrote bytecode to `{}`", output);
                        0
                    }
                    Err(error) => fail(format!("cannot write `{}`: {}", output, error)),
                },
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

fn analyze(source: &str) -> (Option<fi_ir::Program>, DiagnosticBag) {
    let (program, diagnostics) = analyze_source(source);
    if !diagnostics.is_empty() {
        return (None, diagnostics);
    }
    (
        program.map(|program| fi_codegen::compile(&program)),
        diagnostics,
    )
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

fn run_program_tests(program: &SyntaxProgram, quiet: bool) -> (usize, HashSet<String>) {
    let bytecode = fi_codegen::compile(program);
    let mut failed = 0;
    let mut passed = HashSet::new();
    for test in &program.tests {
        match run_function(
            &bytecode,
            &test_function_name(&test.name),
            &VmOptions::default(),
        ) {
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
    } else if lower.contains("challenge mismatch")
        || lower.contains("source mismatch")
        || lower.contains("attestation")
        || lower.contains("receipt hash")
    {
        "E0707"
    } else if lower.contains("missing resolution")
        || lower.contains("duplicate resolution")
        || lower.contains("unknown diagnostic id")
        || lower.contains("must have status")
        || lower.contains("must use verifier")
        || lower.contains("needs at least one regression test")
        || lower.contains("unknown test")
        || lower.contains("failing test")
        || lower.contains("new regression test")
        || lower.contains("no diagnostics")
    {
        "E0704"
    } else {
        "E0702"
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
        Stmt::Let { value, .. } | Stmt::Expr { value, .. } | Stmt::Return { value, .. } => {
            first_expr_string_span(value)
        }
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

fn enforcement_key() -> Result<String, String> {
    enforcement_key_optional()?.ok_or_else(|| format!("{} is not set", enforce::KEY_ENV))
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
    println!("  fi test <file.fi>           run source-level test blocks");
    println!("  fi enforce <file.fi> [--receipt <file>] [--attest <file> | --attest-verify <file>] [--json] [--require-key]");
    println!(
        "                             fail-closed repair gate, receipt, and attestation check"
    );
    println!("  fi sign-receipt <file>          sign a receipt with the enforcement key");
    println!("  fi verify-attestation <file> --receipt <file> [--source <file>] [--json]");
    println!("                             verify a CI-authority receipt attestation");
    println!("  fi optimize <file.fi> [--write]");
    println!("                             score prompt candidates against test metrics");
    println!("  fi run <file.fi> [--trace] [--trace-jsonl] [--stream] [--seed N]");
    println!("                             compile and run a program");
    println!("  fi build <file.fi> -o out   emit FIBC bytecode");
    println!("  fi dis <out.fib>            disassemble bytecode");
    println!("  fi explain <E0301>          explain a diagnostic code");
    println!("  fi --version                print the Fi version");
}

#[cfg(test)]
mod tests {
    use super::*;
    use fi_ir::Value;

    fn run_example(source: &str) -> Result<Value, String> {
        let (program, diagnostics) = analyze(source);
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
