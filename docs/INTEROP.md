# Fi Interop: Current Prototype and Roadmap

 > Status: **prototype**. This document records the currently implemented C ABI and Python bridge interfaces, while keeping proposed syntax and future binding ideas clearly separate. Fi does not modify upstream Rust or Python source.
>
> Related: [VISION.md](VISION.md), [ENFORCEMENT_PLAN.md](ENFORCEMENT_PLAN.md), [VERSIONING.md](VERSIONING.md).
> Last updated: 2027-01-01 (Fi 0.5.8)

## 1. Goal

Allow Fi programs to call existing ecosystems without forking or patching them:

- **Rust:** reuse crates/modules/libraries as compiled artifacts.
- **Python:** reuse packages/libraries as runtime modules.
- **No-modification rule:** upstream Rust/Python source is unchanged; integration lives in Fi bindings, manifests, generated wrappers, or build config.

## 2. Non-Goals (v0)

- Source-level Rust embedding in Fi (`rust { ... }` blocks) is not the default.
- Automatic semantic mapping of Rust traits/macros/generics/lifetimes into Fi.
- Zero-cost transparent Python object model inside Fi native code.
- Rewriting Python/Rust package managers.

## 3. Design Principles

1. **No modification upstream.** Bindings/wrappers are separate artifacts.
2. **Explicit boundaries.** FFI/bridge crossings are visible in type/effect signatures.
3. **Fail-closed.** Missing bindings, ABI mismatches, marshal errors, or Python exceptions become explicit errors.
4. **C ABI first for Rust.** Stable boundary; avoid Rust ABI fragility.
5. **Capability-gated Python.** Python runtime access is `io`/`ffi`/`agent-runtime` capability, never silent.
6. **Deterministic interface, explicit runtime.** Rust/C ABI calls can be pure if declared; Python calls are effectful unless proven otherwise.

## 4. Rust Interop

### 4.1 Model

Rust crates are compiled normally by Cargo/rustc. Fi consumes them through:

- **C ABI export** from Rust (`extern "C"`, `#[no_mangle]`, `cdylib`/`staticlib`).
- **Fi binding manifest** describing symbols, types, ownership, and error mapping.
- **Optional generated wrapper** in Fi or C for crates that do not expose C ABI.

Upstream crate remains unchanged when it already exposes C ABI or when a separate adapter crate wraps it. The adapter crate is new code; the upstream crate is unmodified.

### 4.2 Syntax Sketch

```fi
# Package/binding import (name TBD)
use rust "pkg:my_rust_lib@1" as my

fn main() -> Result[int, str]:
    let v: int = my.add(20, 22)?
    return Ok(v)
```

Lower-level explicit FFI declaration:

```fi
extern "C" from "libmy_rust_lib.so":
    fn add(a: i64, b: i64) -> i64
    fn parse_json(input: ptr[u8], len: usize) -> ptr[u8]

fn main() -> int !ffi:
    unsafe:
        return add(20, 22)
```

### 4.3 Semantics

- **ABI:** C ABI only at boundary. Rust ABI is unsupported.
- **Types:** map primitive scalars directly (`i32/u64/f64/bool`); strings/bytes/slices/structs require explicit layout contract.
- **Ownership:** every foreign handle has an explicit owner and destructor (`free_*`/`drop_*`). No implicit free.
- **Errors:** Rust `Result<T,E>` crossing C ABI must be represented as status+out params or opaque error handle; Fi sees `Result[T, E]`.
- **Panics:** must not unwind across C ABI; adapter catches panics and returns error codes.
- **Effects:** `ffi` effect required for raw extern calls; safe wrapper may be pure if proven/declared.

### 4.4 Binding Manifest (sketch)

```toml
[package]
name = "my_rust_lib"
version = "1.0.0"
kind = "rust-cabi"

[lib]
linux = "libmy_rust_lib.so"
darwin = "libmy_rust_lib.dylib"
windows = "my_rust_lib.dll"

[[symbols]]
fi = "add"
c = "my_add"
params = ["i64", "i64"]
ret = "i64"
effect = "pure"
```

## 5. Python Interop

### 5.1 Model

Python libraries are loaded through a Python runtime bridge. Upstream Python package is installed normally (`pip`, `uv`, venv, system package) and imported by name.

Two implementation options:

1. **Embedded CPython** - Fi links/libloads CPython; lower latency; complex packaging.
2. **Bridge process** - Fi talks to a Python worker over IPC; stronger isolation; higher call overhead.

v0 recommendation: **bridge process first** for safety/isolation and simpler ABI, with embedded CPython as future optimization.

### 5.2 Syntax Sketch

```fi
use py "pkg:requests" as requests

fn fetch(url: str) -> Result[str, str] !io:
    let r = requests.get(url)?
    return Ok(r.text()?)
```

Explicit typed boundary:

```fi
py module requests:
    fn get(url: str) -> Response !io
    record Response:
        fn text(self) -> str !io
        status_code: int
```

### 5.3 Semantics

- **Dynamic by runtime, explicit at boundary.** Calls cross into Python runtime; return values are marshaled or opaque handles.
- **Errors:** Python exceptions map to `Result[..., PyError]` or Fi error type; never silent.
- **Effects:** Python calls default to `!io, !py` (or `!ffi`/`!runtime`); pure claims require explicit proof/wrapper contract.
- **Types:** primitives, str/bytes, lists/maps, records/dataclasses map via adapters; unsupported objects become opaque handles.
- **Ownership/lifetime:** opaque Py handles are refcount-managed by bridge; explicit `drop`/scope release.
- **No source modification:** use normal Python packages; optional stub/binding files describe typed surface.

## 6. Common Interop Rules

| Concern | Rust/C ABI | Python bridge |
|---|---|---|
| Upstream modified | No | No |
| Boundary | C ABI symbols | Python runtime/module calls |
| Default safety | `unsafe` for raw FFI | runtime-checked, capability-gated |
| Errors | status/error handle/Result | exception -> Result/Error |
| Performance | near-native | bridge overhead; batch/buffer APIs |
| Determinism | possible if declared | generally non-deterministic/effectful |
| Packaging | shared/static lib + manifest | Python env + package + stubs |

## 7. Security / Agent Containment

- Interop capabilities must be explicit in CLI/policy (`--allow-ffi`, `--allow-py`, or project policy).
- `fi enforce`/agent runs should treat FFI/Python calls as evidence-relevant effects.
- Bridge process should run with least privilege; no ambient network/fs unless allowed.
- ABI/layout mismatches are hard errors, not warnings.

## 8. Type Mapping (v0 proposal)

| Fi | Rust C ABI | Python | Notes |
|---|---|---|---|
| `int` | `i64` (v0) | `int` | Sized ints added later. |
| `float` | `f64` | `float` | |
| `bool` | `u8` / `bool` C ABI-safe | `bool` | 0/1 canonical. |
| `str` | `ptr+len` UTF-8, no NUL required | `str` | No implicit ownership transfer. |
| `bytes` | `ptr+len` | `bytes` | Python bridge implemented; C ABI planned. |
| `Result[T,E]` | status/out/error handle | exception -> `Result` | No unwinding across ABI. |
| opaque handle | `*mut c_void` | capsule/handle id | Explicit `drop_*`. |

## 9. Diagnostics (reserved)

| Code | Meaning | Fail-closed | Status |
|---|---|---:|---|
| `E0801` | Unknown/unsupported FFI ABI or declaration form | Yes | Implemented (0.4.x main) |
| `E0802` | ABI/type mapping mismatch | Yes | Implemented (0.4.x main) |
| `E0803` | FFI capability/effect missing (`ffi`/`py`/`io`) | Yes | Reserved |
| `E0804` | Invalid interop manifest/binding | Yes | Reserved |
| `R0101` | Runtime library load/symbol lookup failed | Yes | Implemented (0.4.x main) |
| `R0102` | Runtime marshal/call/signature mismatch | Yes | Implemented (0.4.x main) |
| `R0103` | FFI call blocked by capability/policy | Yes | Implemented (0.4.x main) |

## 10. Phase B MVP (Rust C ABI, no upstream modification)

**Implemented in Fi 0.5.8 (prototype):**
- Syntax: `extern "C" from "<lib>" { fn name(args...) -> ret; }`.
- Scalar types in MVP: `int`, `float`, `bool`, `unit` (no borrowed `str`/ptr yet).
- Declarations checked by typeck (`E0801`, `E0802`); extern functions carry `ffi` effect.
- The VM loads symbols via `dlopen`/`dlsym` on Unix and dispatches supported scalar signatures. The Cranelift JIT and LLVM AOT backends also support the documented scalar C extern subset.
- Runtime/build gating: FFI calls are blocked by default; `fi run`, `fi test`, and `fi enforce` require `--allow-ffi`, while LLVM AOT builds require the corresponding build-time permission. Optional `--allow-ffi-lib <path>` restricts loaded libraries (`R0103` when blocked). Allowlist matches exact string, basename, or canonicalized absolute path when resolvable; empty allowlist means "any library once FFI is enabled".
- Signature coverage: scalar int/float/bool args+returns, arity 0-4, generalized 3/4-arg dispatch; unit args rejected `R0102`.
- CI e2e: builds Rust `cdylib` fixture and runs `examples/extern_c.fi` with `--allow-ffi`.

**Not in MVP:** borrowed strings/bytes in the C ABI, structs, callbacks, generics, Rust ABI, automatic bindgen, and a Windows loader.

### 10.1 Python Bridge Prototype (on main)

**Implemented in Fi 0.5.8:**
- Syntax: `extern "Python" from "<module>" { fn name(args...) -> ret; }`.
- Effects: Python extern functions carry the `py` effect; callers must declare `effects py`.
- Runtime: Fi VM starts a persistent `python3`/`python` worker on the first call, imports modules once, and exchanges length-prefixed binary frames; scalar int/float/bool/str/bytes/unit args and returns are marshaled (`str` and `bytes` are Python-only).
- Capability gate: Python calls are blocked by default (`R0103`); `fi run/test/enforce --allow-py` enables them. Optional `--allow-py-module <name>` allowlists modules; an entry also covers dotted submodules (`os` allows `os.path`), and an empty allowlist means "any module once enabled".
- Errors: Python exceptions (including import failures) map to `R0102`; a missing interpreter maps to `R0101`.
- Tracing: `--trace`/`--trace-jsonl` emit `ffi_call`/`py_call` events with the target, arguments, and result.
- CI e2e: `examples/py_bridge.fi` calls stdlib `math` and `os.path` with `--allow-py`, checks deny-default, module allowlist, and trace events.

**Not yet:** embedded CPython, opaque handles, lists/dicts, records, stubs/manifests, batched calls, per-call least-privilege policy.

## 11. Implementation Plan

### Phase A - Design (0.5.x planning)
- Finalize this doc as accepted direction.
- Lock manifest schema, type mapping, error mapping, effect/capability names.
- Reserve `E08xx`/`R01xx` diagnostics in `VERSIONING.md`.

### Phase B - Rust C ABI prototype
- Add `extern "C"` declarations in lexer/parser/syntax/typeck.
- Add runtime loader/invoker (`dlopen`/`LoadLibrary`) and scalar marshal.
- Add diagnostics `E0801`-`E0804`, `R0101`.
- CI test: compile small Rust cdylib, call from Fi without modifying Rust crate.

### Phase C - Python bridge prototype
- **Prototype on main:** persistent subprocess bridge (`extern "Python"` + scalar marshal + `py` effect + `--allow-py`/`--allow-py-module`, `R0101`-`R0103`).
- Next: `use py "pkg:..."` import syntax, list/dict marshal, exception -> `Result` typing.
- CI: stdlib module e2e is green; add venv package e2e later.

### Phase D - Binding tooling
- `fi bind rust` / `fi bind py` generate manifests/stubs.
- Package metadata in `fi.toml`/project config.
- Docs, diagnostics codes, and VERSIONING entries.

## 9. Open Decisions

1. Syntax: `use rust ...` / `use py ...` vs `import` vs manifest-only.
2. Rust boundary: manual `extern "C"` first, or bindgen-like generation first?
3. Python runtime: embedded CPython vs bridge process as default.
4. Type mapping: how much automatic conversion for records/classes/dicts?
5. Effects/capabilities: `ffi`, `py`, `io` naming and policy.
6. Packaging: how Fi project declares native/Python dependencies.
7. Determinism: can any Python/Rust wrapper be marked pure?
8. Ownership: opaque handle destructors and borrow rules across FFI.


## 12. Current implementation boundary

The implemented interface is deliberately smaller than the future design
sketched above:

- Rust libraries are called through an explicit C ABI declaration. Fi does not
  load Rust crates directly and does not understand the Rust ABI.
- C extern support is limited to scalar `int`, `float`, and `bool`
  parameters and `int`, `float`, `bool`, or `unit` results. The current
  runtime loader is Unix-based.
- Python calls use a persistent worker process and a length-prefixed protocol.
  Supported values are scalar `int`, `float`, `bool`, `str`, `bytes`,
  and `unit`; this is not an embedded Python runtime.
- Both interfaces are capability-gated. Enabling a capability is explicit;
  allowlists further restrict the library or module that may be loaded.
- FFI and Python calls are effectful and observable in trace output. They are
  not pure merely because a particular target function appears deterministic.

The syntax sketches and longer-term ideas in this document are proposals, not
promises that the parser or runtime already supports them. For the authoritative
current syntax, see [spec.md](spec.md). For version history, see
[VERSIONING.md](VERSIONING.md).
