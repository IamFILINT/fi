use std::env;
use std::fs;

use fi_diagnostics::{explain, DiagnosticBag};
use fi_ir::{decode, disassemble, encode, test_function_name};
use fi_parser::parse;
use fi_typeck::check as typecheck;
use fi_vm::{run, run_function, VmOptions};

pub fn run_cli() -> u8 {
    let args: Vec<String> = env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("help");
    match command {
        "check" => {
            let Some(path) = args.get(1) else {
                return usage("check needs a source file");
            };
            let Ok(source) = fs::read_to_string(path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            report(&diagnostics, &source, path);
            if diagnostics.has_errors() {
                return 1;
            }
            let (functions, records, prompts, tests) = program.map_or((0, 0, 0, 0), |p| {
                (
                    p.functions.len(),
                    p.records.len(),
                    p.prompts.len(),
                    p.tests.len(),
                )
            });
            println!(
                "fi: checked {} function(s), {} record(s), {} prompt(s), and {} test(s) in `{}`",
                functions, records, prompts, tests, path
            );
            0
        }
        "test" => {
            let Some(path) = args.get(1) else {
                return usage("test needs a source file");
            };
            let Ok(source) = fs::read_to_string(path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze_source(&source);
            report(&diagnostics, &source, path);
            if diagnostics.has_errors() {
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
        "run" => {
            let seed_value_index = args.iter().position(|arg| arg == "--seed").map(|i| i + 1);
            let seed = match seed_value_index {
                Some(index) => match args.get(index).and_then(|value| value.parse::<u64>().ok()) {
                    Some(value) => value,
                    None => return usage("--seed needs a non-negative integer"),
                },
                None => 0,
            };
            let path = args
                .iter()
                .enumerate()
                .find_map(|(index, arg)| {
                    if !arg.starts_with('-')
                        && arg.as_str() != "run"
                        && Some(index) != seed_value_index
                    {
                        Some(arg.clone())
                    } else {
                        None
                    }
                })
                .ok_or_else(|| usage("run needs a source file"));
            let path = match path {
                Ok(path) => path,
                Err(code) => return code,
            };
            let trace = args.iter().any(|arg| arg == "--trace");
            let trace_jsonl = args.iter().any(|arg| arg == "--trace-jsonl");
            let stream = args.iter().any(|arg| arg == "--stream");
            let Ok(source) = fs::read_to_string(&path) else {
                return fail(format!("cannot read `{}`", path));
            };
            let (program, diagnostics) = analyze(&source);
            report(&diagnostics, &source, &path);
            if diagnostics.has_errors() {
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
            let path = match args
                .iter()
                .find(|arg| !arg.starts_with('-') && arg.as_str() != "build")
            {
                Some(path) => path.clone(),
                None => return usage("build needs a source file"),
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
            if diagnostics.has_errors() {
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
            let Some(path) = args.get(1) else {
                return usage("dis needs a bytecode file");
            };
            match fs::read(path) {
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
            let Some(code) = args.get(1) else {
                return usage("explain needs an error code");
            };
            match explain(code) {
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
    (
        program.map(|program| fi_codegen::compile(&program)),
        diagnostics,
    )
}

fn analyze_source(source: &str) -> (Option<fi_syntax::Program>, DiagnosticBag) {
    let (tokens, mut diagnostics) = fi_lexer::tokenize(source);
    let (program, parse_errors) = parse(tokens);
    diagnostics.extend(parse_errors);
    if diagnostics.has_errors() {
        return (None, diagnostics);
    }
    let type_errors = typecheck(&program);
    diagnostics.extend(type_errors);
    if diagnostics.has_errors() {
        return (None, diagnostics);
    }
    (Some(program), diagnostics)
}

fn report(diagnostics: &DiagnosticBag, source: &str, file: &str) {
    if diagnostics.is_empty() {
        return;
    }
    let rendered = diagnostics.render_all(source, file);
    if diagnostics.has_errors() {
        eprint!("{}", rendered);
    } else {
        print!("{}", rendered);
    }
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

fn print_help() {
    println!("fi - a language designed for machine-generated code\n");
    println!("usage:");
    println!("  fi check <file.fi>          check types, effects, and tensor shapes");
    println!("  fi test <file.fi>           run source-level test blocks");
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
        if diagnostics.has_errors() {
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
}
