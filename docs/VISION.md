# Fi Vision - North-Star Source of Truth (Draft v0)

> Status: **DRAFT / decision-driven**. This is the canonical north-star document for Fi's language/product redesign: a C++ replacement for the agent era. It is intentionally explicit and will evolve by owner decisions.
>
> Related: [ENFORCEMENT_PLAN.md](ENFORCEMENT_PLAN.md) is the source of truth for the **current enforcement subsystem** (As-Is implementation and roadmap). [VERSIONING.md](VERSIONING.md) maps every feature/diagnostic/format to versions from `0.0.0` onward. Future enforcement changes must align with this vision.
>
> Last updated: 2026-12-31

## 1. North Star

Fi is a **native, Rust-speed systems programming language** designed to replace C++ in the age of agents.

- **Primary goal:** safe, fast, readable systems code that humans can audit and agents can generate/verify reliably.
- **First target:** native systems libraries and CLI tools, with C ABI interop.
- **Not the first target:** embedded kernels/drivers, full C++ ABI/source compatibility, GUI frameworks, or a huge stdlib.

## 2. Product Principles

1. **Agent-readable, human-readable.** Syntax is simple, regular, and low-noise.
2. **No hidden behavior.** No implicit conversions, no null, no hidden allocation, no hidden control flow.
3. **Safety by default.** Ownership/borrowing, explicit mutability, explicit `unsafe`.
4. **Native performance.** Compile to machine code; C++/Rust-class performance target.
5. **Fail-closed tooling.** Compiler/diagnostics/tests/enforcement prefer blocking over silent acceptance.
6. **Small core, strong tools.** Keep language surface small; put complexity in tooling/libraries when possible.

## 3. Scope

### In scope (v1 direction)

- Native compiler backend (LLVM/Cranelift/Machine code) for libs/CLI.
- Ownership/borrow memory model, no GC.
- C ABI FFI (call C, expose C ABI).
- Core systems types: integers, floats, bool, str/bytes, structs, enums, slices/arrays, pointers in `unsafe`.
- Result/Option error model; no exceptions, no null.
- Deterministic, machine-readable diagnostics.
- Package/build/test workflow suited for CI and agents.

### Out of scope (initially)

- Full C++ syntax/ABI compatibility.
- Garbage collection.
- Exceptions.
- Implicit type conversions.
- Inheritance-heavy OOP model.
- Agent/model keywords as mandatory core syntax (agent features become tooling/libs, see section 8).

## 4. Syntax Direction

**Dominant feel:** Python readability + Go typing, with Rust-safe systems semantics.

### 4.1 Block style

- **Indentation-based blocks** (Python-like).
- No braces required for normal blocks.
- Line-oriented, low punctuation.

### 4.2 Keywords

Short, readable keywords:

- `fn`, `let`, `mut`, `if`, `else`, `for`, `in`, `while`, `return`, `break`, `continue`
- `struct`, `enum`, `match`, `type`, `use`, `pub`, `mod`
- `unsafe`, `as` (explicit cast only)

### 4.3 Types and bindings

- Type annotations use `name: Type`.
- Primitives: `int`, `float`, `bool`, `str`, `byte`, `void` (exact sized types to be decided; aliases like `i32/i64/f64` may exist).
- Immutable by default: `let x: int = 1`
- Mutable explicit: `let mut x: int = 1`

### 4.4 Function style

```fi
fn add(a: int, b: int) -> int:
    return a + b

fn main() -> int:
    let mut total: int = 0
    for i in 1..10:
        total = total + i
    return total
```

### 4.5 Control flow

```fi
fn classify(n: int) -> str:
    if n > 0:
        return "positive"
    else:
        return "zero or negative"
```

### 4.6 Errors / absence (no null)

```fi
fn parse_port(s: str) -> Result[int, str]:
    if s == "":
        return Err("empty")
    return Ok(8080)

fn find_name(id: int) -> Option[str]:
    if id == 1:
        return Some("fi")
    return None
```

## 5. Memory and Safety Model

**Chosen direction:** Ownership/borrow, Rust-like, no GC.

- Every value has a clear owner.
- Borrows/references are checked at compile time.
- Mutation requires `mut`.
- No null pointers/references in safe code.
- `unsafe` is explicit and narrowly scoped.
- C interop may use raw pointers only inside `unsafe`/FFI boundaries.

Design goal: C++/Rust speed, with compiler-checked safety that agents can reason about.

## 6. Interop and Systems Target

- **Primary interop:** C ABI first.
- Fi should call C libraries and export C ABI symbols.
- **Rust interop:** reuse existing Rust crates/modules without modifying upstream source by compiling them as C ABI artifacts (`cdylib`/`staticlib`) and consuming them through Fi bindings/manifests; adapter crates are allowed, upstream crates are not modified. **Phase B MVP is on main** (`extern "C"`, scalar `dlopen/dlsym`, `ffi` effect, `--allow-ffi`, `--allow-ffi-lib`).
- **Python interop:** reuse existing Python packages without modifying upstream source through a capability-gated Python bridge/runtime (bridge process first, embedded CPython later as optimization). **Prototype on main:** persistent `extern "Python"` scalar bridge (incl. `str`), `py` effect, `--allow-py`/`--allow-py-module`; embedded CPython/opaque handles still planned.
- C++ interop is a later layer via C wrappers or dedicated tooling.
- Target artifacts: native executables, static/shared libraries.
- Build should be deterministic and CI-friendly.
- See [INTEROP.md](INTEROP.md) for the draft interop model.

## 7. Tooling and Diagnostics

- Compiler diagnostics are machine-readable and stable (codes, spans, fixes).
- `fi check`, `fi test`, `fi build`, `fi run` (names can evolve) must be fast and scriptable.
- Fail-closed mode for agent workflows: warnings/diagnostics can block in CI.
- Formatter/linter should be canonical to reduce style ambiguity for agents.

## 8. Agent Features (Core, but Secondary)

Fi keeps agent strengths, but they are **not** the primary language identity.

- Systems language comes first: syntax, memory model, native backend, C ABI.
- Agent features (proof/enforcement, structured generation, tool workflows) should prefer:
  - standard library packages,
  - compiler/tooling interfaces,
  - or optional language extensions.
- Any agent feature that enters core syntax must be small, explicit, and deterministic.

## 9. Current Implementation and Migration Path

Current Fi (v0.6.7) is an experimental compiler and language with a bytecode VM, a Cranelift JIT path, and an LLVM AOT path. Several agent-oriented features are already implemented. This vision describes the longer-term systems-language direction, not the current feature set.

- Keep: explicitness, no implicit conversion, no null, machine-readable diagnostics, fail-closed enforcement.
- Re-evaluate: the long-term role of the VM, agent-related syntax in the core language, and the current `.fi` syntax.
- In progress or partly implemented: native compilation through Cranelift JIT and LLVM AOT, C ABI interop, and Python interop.
- Started in 0.6.7: explicit mutability with `let mut` and assignment (`E0313` rejects assignment to immutable bindings). Still to design and implement: references, raw pointers, a complete borrow checker, a systems standard library, and a mature package/build workflow.

## 10. Decisions Made (Owner)

- Target: native systems libs/CLI, C++ replacement direction.
- Performance: Rust-speed goal.
- Syntax feel: Python readability + Go typing.
- Block style: indentation.
- Type style: `name: Type`.
- Keywords: short (`fn`, `let`, etc.).
- Primitives: `int`, `float`, `bool`, `str` (initial readable set).
- Mutability: `let` / `let mut`.
- Errors/absence: `Result`/`Option`, no null.
- Memory: ownership/borrow, no GC.
- Interop: C ABI first.
- Agent features: core but secondary.
- Source of truth: this `docs/VISION.md`.

## 11. Open Decisions (Need Owner Input)

1. **Sized types:** keep `int/float` only, or include `i32/i64/u64/f32/f64/usize` from day one?
2. **String/bytes model:** UTF-8 `str` + `bytes`? mutable buffers?
3. **Generics syntax:** `fn id[T](x: T) -> T` or `fn id(x: T[T])`? (needs design)
4. **Modules/packages:** how imports and package layout look.
5. **Concurrency:** async/await, threads, channels - what is v1?
6. **Unsafe/FFI syntax:** how raw pointers and C calls look in indentation syntax.
7. **Compile target/toolchain:** LLVM first, Cranelift, or custom backend plan.
8. **Compatibility:** clean break from current `.fi` syntax, or migration mode?
9. **Agent tooling surface:** keep `fi enforce` as tool, redesign it later under new syntax?
10. **Name of language:** keep “Fi”, or rename for the new scope?

## 12. Next Drafts

- `docs/SYNTAX_DRAFT.md` - concrete syntax examples and grammar sketch.
- `docs/MEMORY_MODEL.md` - ownership/borrow rules for agents and humans.
- `docs/FFI_C_ABI.md` - C interop and layout rules.
- `docs/ROADMAP_NATIVE.md` - milestones from VM prototype to native compiler.
