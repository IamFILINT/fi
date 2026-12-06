use std::time::{Duration, Instant};

use fi_codegen::compile;
use fi_ir::{Program, Value};
use fi_jit::{is_jittable, Jit};
use fi_lexer::tokenize;
use fi_parser::parse;
use fi_typeck::check;
use fi_vm::{run, VmOptions};

fn compile_source(source: &str) -> Program {
    let (tokens, lex_errs) = tokenize(source);
    assert!(
        !lex_errs.has_errors(),
        "lex: {}",
        lex_errs.render_all(source, "bench.fi")
    );
    let (program, parse_errs) = parse(tokens);
    assert!(
        !parse_errs.has_errors(),
        "parse: {}",
        parse_errs.render_all(source, "bench.fi")
    );
    let type_errs = check(&program);
    assert!(
        !type_errs.has_errors(),
        "type: {}",
        type_errs.render_all(source, "bench.fi")
    );
    compile(&program)
}

fn fib_source(n: u32) -> String {
    format!(
        "fn fib(n: int) -> int {{ if n < 2 {{ n }} else {{ fib(n - 1) + fib(n - 2) }} }}\nfn main() -> int {{ fib({}) }}",
        n
    )
}

fn main() {
    let n = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(30);
    let program = compile_source(&fib_source(n));
    assert!(is_jittable(&program), "fib program must be jittable");

    let vm_start = Instant::now();
    let vm_value = run(&program, &VmOptions::default()).expect("VM run failed");
    let vm_time = vm_start.elapsed();

    let compile_start = Instant::now();
    let mut jit = Jit::compile(&program).expect("JIT compile failed");
    let jit_compile_time = compile_start.elapsed();

    let jit_start = Instant::now();
    let jit_value = jit.run_main();
    let jit_time = jit_start.elapsed();

    let vm_int = match vm_value {
        Value::Int(v) => v,
        other => panic!("expected int from VM, got {:?}", other),
    };
    assert_eq!(vm_int, jit_value, "JIT and VM disagree");

    println!("fib({}) = {}", n, vm_int);
    println!("VM run:      {}", fmt_duration(vm_time));
    println!("JIT compile: {}", fmt_duration(jit_compile_time));
    println!("JIT run:     {}", fmt_duration(jit_time));
    println!("speedup:     {:.1}x", speedup(vm_time, jit_time));
}

fn speedup(slow: Duration, fast: Duration) -> f64 {
    slow.as_secs_f64() / fast.as_secs_f64().max(1e-9)
}

fn fmt_duration(d: Duration) -> String {
    if d.as_secs() > 0 {
        format!("{:.3}s", d.as_secs_f64())
    } else {
        format!("{:.3}ms", d.as_secs_f64() * 1e3)
    }
}
