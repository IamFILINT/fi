use std::env;
use std::fs;
use std::process::ExitCode;

use fi_diagnostics::{explain, DiagnosticBag};
use fi_ir::{decode, disassemble, encode};
use fi_parser::parse;
use fi_typeck::check as typecheck;
use fi_vm::{run, VmOptions};

fn main() -> ExitCode {
    ExitCode::from(run_cli())
}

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
            let (program, diagnostics) = analyze(&source);
            report(&diagnostics, &source, path);
            if diagnostics.has_errors() {
                return 1;
            }
            let count = program.map_or(0, |p| p.functions.len());
            println!("fi: checked {} function(s) in `{}`", count, path);
            0
        }
        "run" => {
            let path = match args.iter().find(|arg| !arg.starts_with('-')) {
                Some(path) if path != "run" => path.clone(),
                _ => return usage("run needs a source file"),
            };
            let trace = args.iter().any(|arg| arg == "--trace");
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
            match run(&program, &VmOptions { trace }) {
                Ok(value) => match value {
                    fi_ir::Value::Int(code) => (code & 0xff) as u8,
                    fi_ir::Value::Unit => 0,
                    _ => 0,
                },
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
        other => {
            eprintln!("fi: unknown command `{}`", other);
            print_help();
            1
        }
    }
}

fn analyze(source: &str) -> (Option<fi_ir::Program>, DiagnosticBag) {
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
    (Some(fi_codegen::compile(&program)), diagnostics)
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
    println!("  fi run <file.fi> [--trace]  compile and run a program");
    println!("  fi build <file.fi> -o out   emit FIBC bytecode");
    println!("  fi dis <out.fib>            disassemble bytecode");
    println!("  fi explain <E0301>          explain a diagnostic code");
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
    fn runs_branch_example() {
        assert_eq!(
            run_example(include_str!("../../../examples/branch.fi")).unwrap(),
            Value::Int(0)
        );
    }
}
