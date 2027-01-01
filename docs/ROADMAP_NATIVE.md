# Fi Native Compiler Roadmap

> Current implementation status aligned to Fi 0.6.7 (2027-01-01). This roadmap describes implemented backend slices and the remaining work; it is not a claim of full backend parity.

## Current state: VM, Cranelift JIT, and LLVM AOT

Fi has a shared front end and three execution/build paths. The VM (`fi-vm`) is the default reference runtime and has the broadest language-feature coverage. Cranelift JIT (`fi-jit`) compiles a supported subset during execution and falls back to the VM when an operation is unsupported or JIT compilation fails. LLVM AOT (`fi-llvm`) compiles its supported subset ahead of time into a native executable; unsupported programs fail to build rather than being transparently executed by the VM. Standalone executables embed FIBC bytecode and run it through the VM; they are not a separate native code-generation backend.

```
.fi source → lexer → parser → typeck → codegen → FIBC ─┬─→ VM (default, broadest semantics)
                                                          └─→ Cranelift JIT (--jit, integer/bool/float/string/record/bytes)
```

## Milestones

### M1: Standalone bytecode executable (done)

- `fi build --standalone` produces an executable with an embedded FIBC payload. This packages the VM program; it does not compile the program to native machine code.
- Trailer format: payload bytes + `u64 length` + 8-byte magic.
- Zero-argument invocation on a standalone binary decodes and runs its payload.
- CI step validates build and execution on Linux.
- Cross-platform: uses `env::current_exe()`, works on Linux/macOS/Termux/Android.

### M2: Cranelift JIT (done)

- Compile the supported subset to Cranelift machine code, including scalar arithmetic and comparisons, control flow, direct calls, printing, strings, records, bytes, `assert`, and `check`.
- VM fallback for unsupported ops (agents, prompts, tensors, string ops on non-Unix).
- Float remainder (`%`) compiles natively via libm `fmod` on Unix, matching VM semantics (zero-divisor trap, sign of dividend); falls back to VM on non-Unix or if libm is unavailable.
- String concatenation (`+`) and equality (`==`/`!=`) compile natively via `malloc`-allocated `{len, data}` structs on Unix; fall back to VM on non-Unix.
- Record structural equality (`==`/`!=`) compiles natively by comparing fields one-by-one on Unix (int/float/string/nested record fields).
- `main` returning a record compiles natively on Unix (malloc-allocated pointer returned); `fi run/exec --jit` run it on the JIT and print nothing (0.5.9), like the VM and LLVM AOT.
- Bytes literals (`b"..."`), concatenation (`+`), equality (`==`/`!=`), lexicographic ordering (`<`, `<=`, `>`, `>=`), `bytes_len`, `str_to_bytes`, and `bytes_to_str` compile natively on Unix, sharing the `{len, data}` struct layout with strings; fall back to VM on non-Unix.
- Automatic fallback: `fi run --jit` tries JIT; on unsupported or compilation error, falls back to VM.
- CI step validates JIT matches VM on arithmetic, if/else, bool and/or, neg/mul, Div/Mod, float arithmetic, calls, string literals/concat/equality, record equality, bytes literals/concat/equality/ordering/`bytes_len`/conversions/index/slice, `assert`/`check`, record-returning `main` (run and exec), and bytecode exec round-trip.
- Benchmark example (`cargo run --release -p fi-jit --example bench`) compares VM and JIT on recursive integer and float `fib`; CI smoke-runs it.

**Exit criteria:** `fi run --jit` flag works with automatic VM fallback; JIT tests pass in CI.

### M3: LLVM AOT backend (done)

- `fi build --backend llvm` produces native object files / executables via LLVM.
- First slice (`fi-llvm`, Inkwell on LLVM 14): integer/bool/float/string/bytes/unit arithmetic and concatenation, comparisons and bytes ordering, bytes indexing/slicing, control flow, direct calls, `print`, the `str_to_bytes`/`bytes_to_str`/`bytes_len` builtins, `assert`, and `check` trace output compile to a native executable through LLVM object emission plus the system linker. CI builds and runs `examples/hello.fi` natively.
- Records: record literals (`Name { field: expr, ... }`), field access (`record.field`), nested record fields, structural equality (`==`/`!=`), and records as function parameters/returns are supported across VM, Cranelift JIT, and LLVM AOT. LLVM AOT types field values for every supported operation, and a record-returning `main` prints nothing in the VM, JIT, and LLVM AOT paths.
- Supports the documented primitive and record operations and a subset of function/control-flow operations. This is not full language parity: agent/prompt operations and tensor execution are not part of the current LLVM AOT slice.
- Extern C calls are supported across the VM, Cranelift JIT, and LLVM AOT backends: `int`/`float`/`bool`/`unit` results and `int`/`float`/`bool` parameters use the same ABI, and `fi run`/`fi exec`/`fi build --backend llvm` honor `--allow-ffi` and `--allow-ffi-lib` gating.
- CI validates VM, JIT, and AOT extern C execution against a Rust cdylib fixture, including deny-by-default and library allowlist failures.

**Exit criteria:** `fi build --backend llvm examples/hello.fi` produces a native binary; native extern C calls are gated and tested in CI.

### M4: Ownership / borrow checker (started in 0.6.7)

- First slice (0.6.7): mutable locals. `let mut x: T = value;` declares a
  mutable binding; `x = expr;` assigns to it. Bindings are immutable by
  default; assignment to an immutable binding or parameter fails with
  `E0313`. Assignment uses the existing slot `Store` op, so `fi run`,
  `fi run --jit`, and `fi build --backend llvm` all run it.
- Planned: introduce `&T`, `&mut T`, and `*T` (raw pointers).
- Planned: borrow checker enforces no aliasing mutation.
- Planned: memory safety without GC; complete `examples/ownership.fi`.

**Exit criteria:** `examples/ownership.fi` compiles and runs; invalid borrows rejected at compile time.

### M5: Full native toolchain (2028)

- Self-hosting: Fi compiler written in Fi.
- Package manager (`fi pkg`) with registry support.
- IDE support: LSP server, syntax highlighting for VS Code / Zed.

**Exit criteria:** `fi` can compile itself from source.

## Backend decision matrix

| Backend | Pros | Cons |
|---------|------|------|
| Cranelift JIT | Fast compile, good for dev loops | Slower runtime than LLVM |
| LLVM AOT | Best runtime perf, mature toolchain | Slow compile, heavy dependency |
| Custom VM | Full control, small binary | Slower than native, more work |

**Recommendation:** Cranelift JIT first (M2), LLVM AOT second (M3). The VM remains the default/reference runtime and provides the broadest coverage, including current agent/prompt and tensor features.

## CI matrix additions

| Stage | Current | M1 | M2 | M3 |
|-------|---------|----|----|----|
| Format/Lint/Test | ✅ | ✅ | ✅ | ✅ |
| Release build | ✅ | ✅ | ✅ | ✅ |
| Python bridge | ✅ | ✅ | ✅ | ✅ |
| Extern C ABI | ✅ | ✅ | ✅ | ✅ |
| Native binary | — | ✅ | — | ✅ |
| JIT benchmark | — | — | ✅ | — |
| Cross-compile | — | ✅ | — | ✅ |