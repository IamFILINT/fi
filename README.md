# Fi

**Languages:** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi is an experimental systems programming language with an explicit, regular design. Its current implementation also explores tools for reliable machine-generated programs.

Current release: `0.6.7`. See [CHANGELOG.md](CHANGELOG.md) for release notes.

The usual approach teaches models to write human-oriented languages. Fi takes the
opposite route: a small, regular, fully explicit language whose rules make the
common mistakes of language models impossible to express silently.

## Design principles

1. **No implicit conversions.** `int` and `float` never mix without a cast.
2. **No null, no partial functions.** Every value is total; errors are values.
3. **Typed effects.** I/O and model calls must be declared on the function.
4. **Shape-checked tensors.** Tensor dimensions participate in type checking.
5. **Deterministic host API.** Model calls are reproducible; agent traces are explicit.
6. **Machine-readable diagnostics.** Every error has a stable `E####` code,
   a source span, and a suggested fix.
7. **Validated generation.** `assert`, `check`, and `ask` constraints keep model
   output inside declared bounds.
8. **Source-level tests.** `test` blocks and `fi test` make generated programs
   self-verifying.
9. **Typed structured outputs.** `record`, `schema`, and `ask_as` make model
   results nominal records instead of unchecked strings.
10. **Composable prompts.** Pure `prompt` declarations and traced `chain` blocks
    make prompt workflows explicit and reproducible.
11. **Metric-driven optimization.** `optimize` blocks score prompt candidates
    with source-level test metrics.
12. **Typed tool calls.** `tool`, `tools(...)`, and `ask_tool(...)` keep agent tool
    use deterministic, pure, and return-type checked.
13. **Fail-closed enforcement.** `fi enforce` turns diagnostics into a readable problem,
    requires passing regression tests, and accepts a sealed proof only after
    the compiler revalidates the repaired source and toolchain. Baseline tests are
    hash-bound, so a proof cannot delete or edit them, and new regression evidence
    must contain an `assert` and must not copy a baseline test. With `FI_ENFORCE_KEY`
    configured, CI writes/verifies a hidden approval that binds the test suite.
    Trusted mode verifies an existing approval and never creates one. `FI_ENFORCE_PREV_KEYS`
    allows key rotation while old approvals still verify. `fi enforce` appends hash-chained
    audit events to `.fi/enforce/<stem>.history`; a broken chain fails with `E0708`.
14. **Explicit mutability (M4 start).** Bindings are immutable by default. Use `let mut`
    and assignment (`x = expr;`) for mutable locals. Assignment to an immutable binding
    fails with `E0313`. References and borrow checking are the next M4 slices.

## How Fi compiles and runs a program

Fi has one shared front end and three execution paths:

```text
Fi source -> lexer -> parser -> type checker -> typed bytecode (FIBC)
                                                   /      |      \
                                                  VM   Cranelift  LLVM
                                               default    JIT     AOT
```

- **VM (default):** runs Fi bytecode and currently supports the broadest set of language features.
- **Cranelift JIT:** compiles supported code to machine code while the program runs. Use `fi run --jit` or `fi exec --jit`. Unsupported operations fall back to the VM.
- **LLVM AOT:** compiles supported code ahead of time into a native executable. Use `fi build --backend llvm`. Building requires LLVM 14 development files and a C compiler for linking.

The three paths do not yet support exactly the same features. Some JIT operations are currently Unix-only; agent, prompt, and tensor features still use the VM path.

## Quick start

```fi
fn square(x: int) -> int {
    x * x
}

fn main() -> int {
    let n: int = square(7);
    print(n);
    n
}
```

```fi
fn half(x: float) -> float {
    x / 2.0
}

fn main() -> float {
    half(5.0)
}
```

```sh
cargo run -p fi-cli -- check examples/hello.fi
cargo run -p fi-cli -- test examples/tests.fi
cargo run -p fi-cli -- enforce examples/tests.fi
cargo run -p fi-cli -- enforce examples/tests.fi --json
# Fix diagnostics, add regression test, fill .fi/enforce/tests.proof.txt, then:
FI_ENFORCE_KEY=ci-only-key-at-least-16-bytes cargo run -p fi-cli -- enforce examples/tests.fi
cargo run -p fi-cli -- optimize examples/optimize.fi
cargo run -p fi-cli -- run examples/hello.fi --allow-ffi
cargo run -p fi-cli -- run examples/py_bridge.fi --allow-py
cargo run -p fi-cli -- run examples/tools.fi --trace-jsonl --seed 0
cargo run -p fi-cli -- run examples/validation.fi --trace-jsonl --seed 0
cargo run -p fi-cli -- run examples/validation.fi --stream --seed 0
cargo run -p fi-cli -- run --jit examples/hello.fi
cargo run -p fi-cli -- run --jit examples/float.fi
cargo run -p fi-cli -- build examples/hello.fi -o hello.fib
cargo run -p fi-cli -- exec --jit hello.fib
cargo run -p fi-cli -- build --backend llvm examples/hello.fi -o hello
./hello
cargo run -p fi-cli -- explain E0301
cargo run -p fi-cli -- --version
```

## Execution backends

Fi runs bytecode via a stack VM (`fi-vm`) by default. A Cranelift JIT (`fi-jit`) provides a fast path:

- `fi run --jit` / `fi exec --jit` attempt JIT compilation.
- If the program uses unsupported operations (agents, prompts, tensors) or compilation fails, execution automatically falls back to the VM.
- JIT supports integer, bool, and float arithmetic/comparisons, including float `%` via libm `fmod` on Unix. Float remainder falls back to the VM on non-Unix platforms or if libm is unavailable.
- String literals, string concatenation (`+`), and string equality (`==`/`!=`) are JIT-compiled on Unix; string operations fall back to the VM on non-Unix platforms.
- Record structural equality (`==`/`!=`) is JIT-compiled on Unix (field-by-field over int/float/string/nested record fields).
- Record literals (`Name { field: expr }`) and field access (`record.field`) are JIT-compiled, including nested records; record equality is JIT-compiled.
- `main` returning a record is JIT-compiled and prints nothing, matching the VM and LLVM AOT.
- `assert`, `check`, bytes indexing (`b[i]`), and bytes slicing (`b[start..end]`) are JIT-compiled on Unix; `assert` failures report `R0009` and out-of-bounds indexing reports `R0016`, matching the VM.
- Bytes literals, concatenation (`+`), equality (`==`/`!=`), lexicographic ordering (`<`, `<=`, `>`, `>=`), `bytes_len`, `str_to_bytes`, and `bytes_to_str` are JIT-compiled on Unix; bytes operations fall back to the VM on non-Unix platforms.
- Direct function calls are JIT-compiled; recursion works.
- `print` is JIT-compiled on Unix for `int`, `float`, `bool`, `str`, and `bytes` arguments, using the same output formatting as the VM.
- Extern C calls are JIT-compiled on Unix for `int`/`float`/`bool`/`unit` results and `int`/`float`/`bool` parameters when `--allow-ffi` (and optionally `--allow-ffi-lib`) is supplied.
- Benchmark the JIT vs VM with `cargo run --release -p fi-jit --example bench -- [n]` (default `n=30`; CI uses `22` for speed).

The benchmark runs recursive integer and float `fib(n)` programs in both engines, checks that their results agree, and prints timings plus a speedup ratio for each.

An LLVM AOT backend (`fi-llvm`) provides ahead-of-time native builds:

- `fi build --backend llvm -o hello examples/hello.fi` emits an LLVM object and links it into a native executable with the system C compiler.
- The first slice supports integer/bool arithmetic, comparisons, control flow, direct calls, and `print(int)`.
- Integer, bool, float, string, bytes, unit, and record values are supported (including string/bytes concatenation, equality, bytes ordering, bytes indexing/slicing, printing, unit returns, `str_to_bytes`/`bytes_to_str`/`bytes_len`, `assert`, `check` trace output, record literals with field access, typed field values in any supported operation, structural record equality (`==`/`!=`) including nested records, records passed to and returned from functions, and record-returning `main` (no return value is printed)); other runtime features remain on the VM/JIT paths until later LLVM slices.
- Building requires LLVM 14 development files (`LLVM_SYS_140_PREFIX`) and a C compiler for linking.

## Layout

| Crate | Role |
| --- | --- |
| `fi-diagnostics` | error codes, rendering, `explain` catalog |
| `fi-syntax` | spans and AST |
| `fi-lexer` | tokens |
| `fi-parser` | recursive-descent parser with recovery |
| `fi-typeck` | types, effects, tensor shapes |
| `fi-ir` | bytecode and binary codec |
| `fi-codegen` | AST to bytecode |
| `fi-vm` | register-free stack VM and host builtins |
| `fi-jit` | Cranelift JIT fast path for integer/bool/float/string/record/bytes programs |
| `fi-llvm` | LLVM AOT native backend for integer/bool/float/string/bytes/unit/record programs |
| `fi-cli` | `fi check / test / enforce / optimize / run / build / explain` |

See [docs/VISION.md](docs/VISION.md) for the language/product north-star vision,
[docs/spec.md](docs/spec.md) for the current language reference,
[docs/ai-features.md](docs/ai-features.md) for the AI feature map,
[docs/ENFORCEMENT_PLAN.md](docs/ENFORCEMENT_PLAN.md) for the current enforcement subsystem plan, and
[docs/VERSIONING.md](docs/VERSIONING.md) for feature/diagnostic/format versioning.

## License

Apache-2.0. See [LICENSE](LICENSE).
