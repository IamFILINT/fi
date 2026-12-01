# Fi

Fi is an experimental programming language built for machine-generated code.

Current release: `0.4.0`. See [CHANGELOG.md](CHANGELOG.md) for release notes.

The usual approach teaches models to write human-oriented languages. Fi takes the
opposite route: a small, regular, fully explicit language whose rules make the
common mistakes of language models impossible to express silently.

## Design rules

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
13. **Fail-closed enforcement.** `fi enforce` turns diagnostics into a challenge,
    requires passing regression tests, and accepts a sealed fix receipt only after
    the compiler revalidates the repaired source and toolchain. CI can add an
    HMAC-attested receipt using a key the agent does not have.

## Pipeline

```
source -> lexer -> parser -> AST -> type/effect/shape check -> typed IR -> bytecode -> VM
```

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

```sh
cargo run -p fi-cli -- check examples/hello.fi
cargo run -p fi-cli -- test examples/tests.fi
cargo run -p fi-cli -- enforce examples/tests.fi
cargo run -p fi-cli -- enforce examples/tests.fi --json
FI_ENFORCE_KEY=ci-only-key-at-least-16-bytes cargo run -p fi-cli -- enforce examples/tests.fi --receipt receipt --attest receipt.attest
FI_ENFORCE_KEY=ci-only-key-at-least-16-bytes cargo run -p fi-cli -- verify-attestation receipt.attest --receipt receipt --source examples/tests.fi
cargo run -p fi-cli -- optimize examples/optimize.fi
cargo run -p fi-cli -- run examples/hello.fi
cargo run -p fi-cli -- run examples/tools.fi --trace-jsonl --seed 0
cargo run -p fi-cli -- run examples/validation.fi --trace-jsonl --seed 0
cargo run -p fi-cli -- run examples/validation.fi --stream --seed 0
cargo run -p fi-cli -- build examples/hello.fi -o hello.fib
cargo run -p fi-cli -- explain E0301
cargo run -p fi-cli -- --version
```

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
| `fi-cli` | `fi check / test / enforce / verify-attestation / optimize / run / build / explain` |

See [docs/VISION.md](docs/VISION.md) for the language/product north-star vision,
[docs/spec.md](docs/spec.md) for the current language reference,
[docs/ai-features.md](docs/ai-features.md) for the AI feature map,
[docs/ENFORCEMENT_PLAN.md](docs/ENFORCEMENT_PLAN.md) for the current enforcement subsystem plan, and
[docs/VERSIONING.md](docs/VERSIONING.md) for feature/diagnostic/format versioning.

## License

Apache-2.0. See [LICENSE](LICENSE).
