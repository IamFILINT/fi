# Fi Versioning Source of Truth

> Status: living document. This is the canonical version map for Fi features,
> diagnostics, formats, CLI behavior, and planned releases. When behavior
> changes, update this document in the same change.
>
> Current release line: **0.6.7** (workspace/package version in `Cargo.toml`).
> Version model: **SemVer `MAJOR.MINOR.PATCH`**, starting from `0.0.0`.
> Last updated: 2027-01-01.

## 1. Versioning Policy

### 1.1 SemVer rules (pre-1.0)

Fi is pre-1.0. While pre-1.0, minor versions may include breaking changes, but
we still use SemVer intentionally:

| Change | Version bump | Examples |
|---|---:|---|
| Every shipped feature | PATCH (`0.x.y`, caps at 9) | new backend capability, new command, new optional field; rollover bumps MINOR |
| Breaking language/format/CLI/diagnostic behavior | MINOR (`0.x.0`) | syntax change, bytecode format bump, diagnostic meaning change, removed flag |
| Bug fix / docs / internal refactor with no contract change | PATCH (`0.x.y`) | parser bugfix, clippy fix, doc correction |
| Stability contract lock / v1 language | MAJOR (`1.0.0`) | stable language/spec/format guarantees |

> **Feature policy:** every merged feature increments the PATCH version
> (`0.5.0` -> `0.5.1` -> ... -> `0.5.9`). PATCH caps at 9: when PATCH reaches
> 9, the next feature bumps MINOR and resets PATCH to 0 (`0.5.9` -> `0.6.0`,
> `0.9.9` -> `1.0.0`). Only breaking contract changes bump MINOR ahead of that
> rollover; the v1 guarantee bumps MAJOR.

### 1.2 What counts as a public contract

- Language syntax and semantics (`docs/spec.md`).
- Diagnostic codes, meanings, and fail-closed behavior.
- CLI commands, flags, exit behavior, and JSON/text output contracts.
- FIBC bytecode format and `FORMAT_VERSION`.
- Enforcement artifact formats (`fi-enforce-*`, `fi-receipt-*`, `fi-attest-*`, `fi-challenge-mac-*`, `fi-receipt-mac-*`).
- Toolchain fingerprint format.

### 1.3 Diagnostic code policy

- Codes are **stable identifiers** once released.
- Never reuse a retired code for a different meaning.
- If meaning changes materially, add a new code and document migration.
- Error codes: `E####`. Runtime/validation diagnostics: `R####`.
- Existing ranges:
  - `E01xx`: lexical
  - `E02xx`: parse/syntax
  - `E03xx`: type/name/semantic
  - `E04xx`: effects/capabilities
  - `E05xx`: tensor/shape
  - `E06xx`: tests
  - `E07xx`: enforcement
  - `R00xx`: runtime/validation

### 1.4 Error handling model

| Layer | Mechanism | Fail-closed? | User-visible form |
|---|---|---:|---|
| Lexer/Parser/Typeck | `DiagnosticBag` with `E####` | Yes | rendered diagnostic + exit 1 |
| Runtime VM | `Diagnostic`/runtime error `R####` | Yes | rendered runtime diagnostic |
| CLI validation | usage/enforcement failure | Yes | text or `--json` error |
| Enforcement | challenge/receipt/attestation verification | Yes | `E0701`-`E0709` + JSON/text |
| Tests/assert/check | `test` blocks, `@@assert`, `check` | `assert` fatal, `check` non-fatal trace | `R0009` / trace event |

## 2. Release Timeline (Known)

| Version | Date | Status | Notes |
|---:|---|---|---|
| 0.0.0 | - | conceptual | Pre-release starting point; no shipped contract. |
| 0.1.0 | 2026-11-29 | released | Initial compiler pipeline, CLI, diagnostics, effects, tensors, deterministic `ask`. |
| 0.2.0 | 2026-11-29 | released | Records/schema/ask_as, validation/check/assert, tests, traces/stream/seed, prompts/chains, FIBC v2. |
| 0.3.0 | 2026-11-29 | released | Optimize blocks, `fi optimize`, optimizer diagnostics. |
| 0.4.0 | 2026-11-30 | released | Typed tools/ask_tool, parser/runtime fixes, enforcement gate/challenges/receipts/attestations/MACs. |
| 0.4.x | TBD | patch line | Bugfix/docs/CI-only changes; no contract breaks. |
| 0.5.0 | 2026-12-09 | released | JIT record support (MakeRecord/GetField), native float remainder (libm fmod), FFI allowlist hardening, Python bridge prototype, bytes type, M1 standalone executables, enforcement human-first surface. |
| 0.5.1 | 2026-12-09 | released | JIT string support: string literals, `+` concatenation, `==`/`!=` on Unix. |
| 0.5.2 | 2026-12-09 | released | JIT record equality: structural `==`/`!=` comparison on Unix (Int/Float/Str fields). |
| 0.5.3 | 2026-12-09 | released | JIT bytes support: literals, `+` concat, `==`/`!=`, ordering, `bytes_len`, `str_to_bytes`, `bytes_to_str` on Unix. |
| 0.5.4 | 2026-12-12 | released | JIT `main` returning record: record is malloc-allocated and returned as pointer on Unix; VM fallback removed. |
| 0.5.5 | 2026-12-31 | released | JIT `assert`, `check`, bytes index, bytes slice on Unix (`R0009`/`R0016` fail-closed); record-returning `main` falls back to VM so no raw pointer is printed. |
| 0.5.6 | 2026-12-31 | released | Nested record fields (forward references allowed, recursive record types rejected with `E0309`); JIT nested record equality. |
| 0.5.7 | 2026-12-31 | released | JIT `print` on Unix for int/float/bool/str/bytes with VM-matching output; JIT type inference tracks `bool` separately from `int`. |
| 0.5.8 | 2026-12-31 | released | LLVM AOT record completeness: typed field access, structural record equality (including nested records), records as parameters/returns, and record-returning `main` prints nothing. |
| 0.5.9 | 2027-01-01 | released | JIT record-returning `main` parity: `fi run/exec --jit` run it on the JIT and print nothing, removing the VM fallback. |
| 0.6.0 | 2027-01-01 | released | Enforcement baseline test integrity: SHA-256 hashes of baseline test definitions in `fi-problem-v1`; proof verification rejects removed or edited baseline tests (`E0704`). |
| 0.6.1 | 2027-01-01 | released | Enforcement evidence quality: regression-test evidence must contain at least one `assert` statement; assert-free evidence is rejected (`E0704`). |
| 0.6.2 | 2027-01-01 | released | Enforcement evidence copy check: baseline test body hashes are stored in `fi-problem-v1`; regression evidence that copies a baseline test body is rejected (`E0704`). |
| 0.6.3 | 2027-01-01 | released | Enforcement approval suite binding: the hidden approval stores the SHA-256 of all current test definition hashes and the HMAC covers it; approval is rejected when the suite does not match (`E0707`). |
| 0.6.4 | 2027-01-01 | released | Trusted enforcement mode verifies an existing approval and never creates one; a missing approval fails closed (`E0706`). |
| 0.6.5 | 2027-01-01 | released | Enforcement key rotation: `FI_ENFORCE_PREV_KEYS` lists comma-separated previous keys that approval verification accepts; new approvals still use `FI_ENFORCE_KEY`. |
| 0.6.6 | 2027-01-01 | released | Enforcement audit ledger: `.fi/enforce/<stem>.history` stores hash-chained `fi-audit-v1` events (`problem`, `rejected`, `verified`); a broken chain fails closed with `E0708`. |
| 0.6.7 | 2027-01-01 | released | M4 first slice: mutable locals `let mut`, assignment statements, and compile-time rejection of assignment to immutable bindings (`E0313`). |
| 0.7.0 | TBD | planned | Agent containment/protocol, stronger crypto/ops. |
| 1.0.0 | TBD | target | Stable native/systems-oriented Fi contract after redesign milestones. |

> Dates for 0.1.0-0.4.0 come from `CHANGELOG.md`.

## 3. Feature Version Matrix

Status: `Implemented`, `Deferred`, `Planned`, `Removed`, `Changed`.

### 3.1 Language / Compiler Features

| Feature | Since | Status | Version detail / contract | Error handling |
|---|---:|---|---|---|
| Lexer/tokenizer | 0.1.0 | Implemented | ASCII identifiers, ints/floats/strings, comments, operators. | `E0101`-`E0103` fail-closed. |
| Parser with recovery | 0.1.0 | Implemented | Recursive-descent parser, AST, recovery. | `E0201`-`E0203`. |
| Core types `int/float/bool/str/unit` | 0.1.0 | Implemented | Invariant types, no implicit numeric conversion. | `E0301`. |
| Functions/effects declarations | 0.1.0 | Implemented | `fn`, `->`, optional `effects io, agent`. | `E0401`-`E0403`. |
| Type/effect checking | 0.1.0 | Implemented | Static checks before codegen/VM. | `E03xx`, `E04xx`. |
| Tensor types/shapes | 0.1.0 | Implemented | `tensor[N,...]` with literal dims, static shape checks. | `E0501`-`E0503`, `R0006`. |
| Bytecode VM execution | 0.1.0 | Implemented | Stack VM executes FIBC. | `R0001`-`R0008`, `R0014`. |
| Deterministic `ask` stub | 0.1.0 | Implemented | `ask(prompt)->str` in agent effect; deterministic under seed. | `E0403`, runtime validation codes. |
| Records | 0.2.0 | Implemented | Nominal top-level `record` declarations. | `E0308`, `E0309`, `R0012`. |
| `schema` / `ask_as` | 0.2.0 | Implemented | Typed structured model output. | `E0310`, `R0012`. |
| `assert` / `check` | 0.2.0 | Implemented | `assert` fatal, `check` non-fatal trace-visible. | `R0009` for assert failure. |
| Source-level `test` blocks | 0.2.0 | Implemented | `test "name" { ... }`, `fi test`. | `E0601`, `R0011`. |
| Prompt declarations | 0.2.0 | Implemented | Pure `prompt` templates callable as functions. | `E0406` on impure prompt/tool bodies. |
| Chain blocks | 0.2.0 | Implemented | `chain "name" { ... }` workflow grouping. | normal type/effect/runtime rules. |
| Constraints `choices/max_tokens/stop_at/regex/decoder` | 0.2.0 | Implemented | Deterministic ask constraints. | `R0010`. |
| Trace JSONL / streaming / seed | 0.2.0 | Implemented | `--trace-jsonl`, `--stream`, `--seed N`; interop emits `ffi_call`/`py_call`. | CLI validation errors; runtime trace events. |
| String concatenation `+` | 0.2.0 | Implemented | String `+` in expressions/prompts. | type mismatch `E0301`. |
| Optimize blocks / `fi optimize` | 0.3.0 | Implemented | Prompt candidate scoring against source tests. | `E0311`. |
| Typed tools / `ask_tool` | 0.4.0 | Implemented | `tool`, `tools(...)`, `ask_tool(...)`, deterministic pure tools. | `E0312`, `E0406`, `R0013`. |
| Enforcement gate | 0.4.0 | Implemented | `fi enforce` fail-closed problem/proof/approval verification. | `E0701`-`E0709`. |
| Hidden CI approval | 0.4.0/0.5.0 | Implemented | HMAC-SHA256 approval over verified proof when key/trusted. | `E0706`, `E0707`. |
| Challenge/receipt MAC sidecars | 0.4.0 | Removed in 0.5.0 UX | Replaced by hidden `.approval` file. | `E0706`,`E0707`. |
| Trusted enforcement mode | 0.4.x/0.5.0 main | Implemented | `FI_ENFORCE_TRUSTED`; requires key and an existing valid approval MAC. Since 0.6.4 it does not create the approval file. | `E0706`, `E0707`. |
| Trusted mode verify-only approval | 0.6.4 | Implemented | Trusted mode reads and verifies an existing approval; a missing approval fails with `E0706` and no file is written. | `E0706`. |
| Enforcement key rotation | 0.6.5 | Implemented | `FI_ENFORCE_PREV_KEYS` lists comma-separated previous keys; approval verification accepts a MAC from the current key or any previous key. | `E0706`, `E0707`. |
| Enforcement audit ledger | 0.6.6 | Implemented | `.fi/enforce/<stem>.history` stores append-only hash-chained events; a broken chain fails closed. | `E0708`. |
| Mutable locals | 0.6.7 | Implemented | `let mut` and assignment (`name = expr;`) work in VM, JIT, and LLVM AOT via slot store. Immutable assignment fails with `E0313`. | `E0313`. |
| Human-first enforcement surface | 0.5.0 | Implemented on main | Readable `.problem.txt`/`.proof.txt`, hidden `.approval`, `--proof`, removed old attest/receipt CLI. | fail-closed; E07xx retained. |
| Enforcement baseline test integrity | 0.6.0 | Implemented | Baseline test definitions are SHA-256 hashed in the problem and in the problem id; removed or edited baseline tests fail proof verification. | `E0704`. |
| Enforcement evidence quality | 0.6.1 | Implemented | A new regression-test evidence entry must contain at least one `assert` statement (including inside blocks); tests with only `check` or no assertion fail proof verification. | `E0704`. |
| Enforcement evidence copy check | 0.6.2 | Implemented | Baseline test bodies are SHA-256 hashed and bound into the problem id; a new evidence test whose body matches a baseline test fails proof verification. Old problems without body hashes still verify by name. | `E0704`. |
| Enforcement approval suite binding | 0.6.3 | Implemented | The approval records a SHA-256 suite hash of all current test hashes, and the HMAC covers the suite line. A mismatched suite fails approval verification. | `E0707`. |
| Native backend | 0.6.0+ | Planned | LLVM/Cranelift/machine code target. | new diagnostics range TBD. |
| Ownership/borrow model | 0.7.0+ | In progress | First slice on main (0.6.7): `let mut`, assignment, immutable-assignment rejection (`E0313`). References, raw pointers, and borrow checking are planned. | `E0313`. |
| C ABI first interop | 0.7.0+ | Planned | Call/export C ABI; C++ via wrappers later. | FFI diagnostics TBD. |
| Rust interop without upstream modification | 0.7.0+ | In progress | Phase B MVP on main: `extern "C"` declarations, scalar `dlopen/dlsym` calls, `ffi` effect, `--allow-ffi` capability gate, CI cdylib e2e. No upstream source modification. | `E0801`,`E0802`,`R0101`,`R0102`,`R0103`. |
| Python interop without upstream modification | 0.8.0+ | Prototype on main | `extern "Python"` scalar module calls (incl. `str`) via persistent subprocess bridge; `py` effect, `--allow-py`, `--allow-py-module` (parent modules cover submodules); no upstream source changes. | `E0801`,`E0802`,`R0101`,`R0102`,`R0103`. |
| JIT string support | 0.5.1 | Implemented | `fi-jit` compiles string literals, `+` concat, `==`/`!=` on Unix; VM fallback elsewhere. | none new. |
| JIT record equality | 0.5.2 | Implemented | `fi-jit` compiles record `==`/`!=` field-by-field on Unix (Int/Float/Str), including nested record fields since 0.5.6. | none new. |
| Nested record fields | 0.5.6 | Implemented | Record fields may have another declared record as their type (declaration order does not matter); recursive record types fail with `E0309`. | `E0308`, `E0309`. |
| JIT print | 0.5.7 | Implemented | `fi-jit` compiles `print` on Unix for int/float/bool/str/bytes; output formatting matches the VM. | none new. |
| LLVM AOT records | 0.5.8 | Implemented | `fi-llvm` types record fields for every supported operation, compiles record equality (including nested records), and handles record parameters/returns and record `main`. | none new. |
| JIT bytes support | 0.5.3 | Implemented | `fi-jit` compiles bytes literals, `+` concat, `==`/`!=`, ordering, `bytes_len`, `str_to_bytes`, `bytes_to_str` on Unix. | none new. |
| JIT main returning record | 0.5.4 | Implemented | `fi-jit` compiles `main` returning a record natively on Unix (malloc-allocated pointer); since 0.5.9 `fi run/exec --jit` run it on the JIT and print nothing, like the VM and LLVM AOT. | none new. |
| JIT assert/check/bytes index/bytes slice | 0.5.5 | Implemented | `fi-jit` compiles `assert`, `check`, `b[i]`, and `b[start..end]` on Unix; `R0009` on failed assert, `R0016` on out-of-bounds index. | `R0009`/`R0016`. |

### 3.2 CLI Features

| Command / Flag | Since | Status | Behavior | Error handling |
|---|---:|---|---|---|
| `fi check <file>` | 0.1.0 | Implemented | Parse/type/effect/shape check. | diagnostics; exit 1 on any diagnostic. |
| `fi run <file>` | 0.1.0 | Implemented | Compile+run VM. `--allow-ffi`/`--allow-py` enable extern C/Python calls (default deny); `--allow-ffi-lib`/`--allow-py-module` allowlist targets. | diagnostics/runtime errors, `R0103`. |
| `fi test <file>` | 0.2.0 | Implemented | Run source `test` blocks. `--allow-ffi`/`--allow-py` and allowlists gate extern calls. | test/runtime diagnostics, `R0103`. |
| `fi build <file> -o out.fib` | 0.1.0 | Implemented | Emit FIBC bytecode. | encode/write errors. |
| `fi dis <file.fib>` | 0.1.0 | Implemented | Disassemble FIBC. | decode/read errors. |
| `fi explain <code>` | 0.1.0 | Implemented | Explain diagnostic code. | unknown code error. |
| `fi --version` | 0.2.0 | Implemented | Print version. | n/a. |
| `fi run --trace-jsonl` | 0.2.0 | Implemented | JSONL trace output. | flag validation. |
| `fi run --stream` | 0.2.0 | Implemented | Streaming events. | flag validation. |
| `fi run --seed N` | 0.2.0 | Implemented | Deterministic seed. | flag validation. |
| `fi optimize <file> [--write]` | 0.3.0 | Implemented | Score prompt candidates. | `E0311`/validation. |
| `fi enforce <file>` | 0.4.0 | Implemented | Fail-closed human-first gate. `--proof`, `--json`, `--allow-ffi`, `--allow-ffi-lib`, `--allow-py`, `--allow-py-module`. | `E0701`-`E0709`, `R0103`. |
| `fi enforce --json` | 0.4.0 | Implemented | Machine-readable problem/passed/failed/error output. | JSON error objects. |
| `fi enforce --proof <file>` | 0.5.0 | Implemented | Uses specified proof file; default `.fi/enforce/<stem>.proof.txt`. | `E0702`,`E0704`,`E0707`. |
| `fi sign-receipt` | 0.4.0 | Removed in 0.5.0 UX | Replaced by hidden approval in `fi enforce`. | n/a. |
| `fi verify-attestation` | 0.4.0 | Removed in 0.5.0 UX | Replaced by hidden approval in `fi enforce`. | n/a. |
| `FI_ENFORCE_TRUSTED` | 0.4.x/0.5.0 main | Implemented | Trusted enforcement env mode. | `E0706`,`E0707`. |
| `FI_ENFORCE_PREV_KEYS` | 0.6.5 | Implemented | Comma-separated previous HMAC keys accepted during approval verification. | `E0706`,`E0707`. |
| Old attestation/receipt commands | 0.5.0 | Removed | Clean break; see CHANGELOG. | migration by CLI update. |


## 4. Diagnostic Version Matrix

The table below is the canonical per-code version map. "Introduced" is based on
release evidence in `CHANGELOG.md`, docs, and current code; where a pre-existing
code is not explicitly called out in changelog, it is marked `0.1.0*` (inferred
from initial compiler/VM release) or `0.2.0*` as noted.

### 4.1 Error Diagnostics (`E####`)

| Code | Introduced | Status | Category | Meaning | Handling |
|---|---:|---|---|---|---|
| E0101 | 0.1.0* | Active | Lexical | Unexpected character/token input | Fail-closed; fix source character/syntax. |
| E0102 | 0.1.0* | Active | Lexical | Unterminated string literal | Fail-closed; close/escape string. |
| E0103 | 0.1.0* | Active | Lexical | Invalid string escape | Fail-closed; use supported escapes. |
| E0201 | 0.1.0* | Active | Parse | Unexpected token | Fail-closed; fix syntax at span. |
| E0202 | 0.1.0* | Active | Parse | Expected token missing | Fail-closed; add required token. |
| E0203 | 0.1.0* | Active | Parse | Unterminated block | Fail-closed; add matching brace. |
| E0301 | 0.1.0* | Active | Type | Type mismatch / no implicit conversion | Fail-closed; explicit cast/fix type. |
| E0302 | 0.1.0* | Active | Name | Unknown variable | Fail-closed; declare/check spelling. |
| E0303 | 0.1.0* | Active | Name | Unknown function | Fail-closed; declare/import/check builtin. |
| E0304 | 0.1.0* | Active | Call | Wrong arg count | Fail-closed; match signature. |
| E0305 | 0.1.0* | Active | Call | Invalid call target | Fail-closed; call function/builtin. |
| E0306 | 0.1.0* | Active | Type | `if` branches type mismatch | Fail-closed; make branches same type. |
| E0307 | 0.1.0* | Active | Scope | Duplicate binding | Fail-closed; rename/remove duplicate. |
| E0308 | 0.2.0* | Active | Type/Record | Unknown type/record | Fail-closed; use builtin or declared record. |
| E0309 | 0.2.0* | Active | Record | Invalid record field | Fail-closed; declare/access existing field. |
| E0310 | 0.2.0* | Active | Schema | Invalid schema | Fail-closed; `schema("RecordName")` must exist. |
| E0311 | 0.3.0 | Active | Optimize | Invalid optimizer block | Fail-closed; valid prompt/candidates/tests. |
| E0312 | 0.4.0 | Active | Tool | Invalid tool declaration/call | Fail-closed; declared tools, same return type. |
| E0313 | 0.6.7 | Active | Scope/Mutability | Assignment to an immutable binding | Fail-closed; declare the binding with `let mut`. |
| E0401 | 0.1.0* | Active | Effect | Undeclared effect | Fail-closed; add `effects ...`. |
| E0402 | 0.1.0* | Active | Effect | Unknown effect | Fail-closed; only `io`, `agent`. |
| E0403 | 0.2.0* | Active | Effect/Agent | `ask/ask_as/ask_tool/emit` outside `agent` | Fail-closed; use inside agent block. |
| E0406 | 0.4.0 | Active | Purity | Impure prompt/tool body | Fail-closed; keep pure. |
| E0501 | 0.1.0* | Active | Tensor | Shape mismatch | Fail-closed; identical shapes required. |
| E0502 | 0.1.0* | Active | Tensor | Dims must be integer literals | Fail-closed; literal dims. |
| E0503 | 0.1.0* | Active | Tensor | Tensor elements must be float-compatible | Fail-closed; fix elements. |
| E0601 | 0.2.0* | Active | Test | Duplicate test name | Fail-closed; unique test names. |
| E0701 | 0.4.0 | Active | Enforcement | Open problem / problem write | Fail-closed; provide receipt or remove explicitly. |
| E0702 | 0.4.0 | Active | Enforcement | Invalid/incomplete proof/receipt | Fail-closed; fix receipt format/evidence. |
| E0703 | 0.4.0 | Active | Enforcement | Toolchain mismatch | Fail-closed; rebuild receipt on same toolchain. |
| E0704 | 0.4.0 | Active | Enforcement | Evidence failed | Fail-closed; clean diagnostics, tests pass, evidence valid. |
| E0705 | 0.4.0 | Active | Enforcement | Missing problem/challenge | Fail-closed; run `fi enforce <file>` first. |
| E0706 | 0.4.0 | Active | Enforcement/Auth | Invalid attestation key/key id/MAC | Fail-closed in attestation/signing paths. |
| E0707 | 0.4.0 | Active | Enforcement/Auth | Approval/proof mismatch | Fail-closed; recreate attestation. |
| E0708 | 0.4.0 | Reserved/compat | Enforcement/Auth | Legacy challenge MAC (removed in 0.5.0 UX) | Keep code stable. |
| E0709 | 0.4.0 | Reserved/compat | Enforcement/Auth | Legacy receipt MAC code (not used by 0.5.0 UX) | Keep code stable. |
| E0801 | 0.4.x main | Active prototype | FFI | Unsupported extern ABI/declaration form | Fail-closed. |
| E0802 | 0.4.x main | Active prototype | FFI | Unsupported extern ABI type mapping | Fail-closed. |

`*` inferred introduction version; confirm when archeology is needed.

### 4.2 Runtime / Validation Diagnostics (`R####`)

| Code | Introduced | Status | Category | Meaning | Handling |
|---|---:|---|---|---|---|
| R0001 | 0.1.0* | Active | VM/Internal | Stack underflow | Runtime fail; indicates compiler/VM bug. |
| R0002 | 0.1.0* | Active | VM/Type | Invalid runtime operand | Runtime fail; rebuild/check compiler. |
| R0003 | 0.1.0* | Active | VM/Link | Unknown function in bytecode | Runtime fail; rebuild from source. |
| R0004 | 0.1.0* | Active | VM/Call | Runtime arg count mismatch | Runtime fail; rebuild from source. |
| R0005 | 0.1.0* | Active | Arithmetic | Division by zero | Runtime fail; fix input/program. |
| R0006 | 0.1.0* | Active | Tensor | Runtime tensor shape mismatch | Runtime fail; should be static; rebuild/check. |
| R0007 | 0.1.0* | Active | Entrypoint | No `main` | Runtime fail; add `main`. |
| R0008 | 0.1.0* | Active | VM/Limit | Instruction limit exceeded | Runtime fail; fix non-terminating loop. |
| R0009 | 0.2.0 | Active | Validation | Assertion failed | Fatal test/assert failure. |
| R0010 | 0.2.0 | Active | Validation | Generation constraint failed/invalid | Runtime fail for ask constraint violation. |
| R0011 | 0.2.0* | Active | Test | Test function missing from bytecode | Runtime/test fail; rebuild. |
| R0012 | 0.2.0* | Active | Schema/Record | Invalid schema/field access | Runtime fail; use declared record/field. |
| R0013 | 0.4.0 | Active | Tool | Invalid tool call/toolset | Runtime fail; valid compiled tools required. |
| R0014 | 0.4.0 | Active | Arithmetic | Integer overflow in div/rem | Runtime fail; no wrapping. |
| R0015 | 0.4.0 | Active | Bytes | Invalid UTF-8 in bytes_to_str | Runtime fail; decode must be valid UTF-8. |
| R0016 | 0.4.0 | Active | Bytes | Index out of bounds | Runtime fail; bounds check `0..len`. |
| R0101 | 0.4.x main | Active prototype | FFI | Extern library load/symbol lookup failed | Runtime fail. |
| R0102 | 0.4.x main | Active prototype | FFI | Extern call/signature/type mismatch | Runtime fail. |
| R0103 | 0.4.x main | Active prototype | FFI | FFI call blocked by capability/policy | Runtime fail; use `--allow-ffi`. |

## 5. Artifact / Format Versions

| Artifact | Current version | Since | Status | Compatibility rule |
|---|---:|---:|---|---|
| FIBC bytecode magic | `FIBC` | 0.1.0 | Active | Must match exactly. |
| FIBC format version | `3` | 0.4.x main | Active | Reader rejects unsupported versions; v3 adds `CallPy` (opcode 34) and extern decode. |
| Problem format | `fi-problem-v1` | 0.4.0 | Active | Bump on breaking field/semantics. |
| Proof format | `fi-proof-v1` | 0.4.0 | Active | Bump on breaking field/semantics. |
| Approval format | `fi-approval-v1` | 0.4.0 | Active | Bump on breaking field/semantics. Since 0.6.3 includes a MAC-protected optional `suite` field; old files without it verify only in local no-key mode. |
| Audit ledger format | `fi-audit-v1` | 0.6.6 | Active | Hash-chained lines; bump on breaking field/semantics. Missing ledger is accepted; a broken chain fails with `E0708`. |
| Challenge MAC format | `(removed)` | 0.4.0 | Active | Bump on breaking field/semantics. |
| Receipt MAC format | `(removed)` | 0.4.0 | Active | Bump on breaking field/semantics. |
| Toolchain fingerprint | `fi-<version>-<rustc16>-<catalog16>` | 0.4.0 | Active | Any component change invalidates old receipts. |

## 6. Enforcement Version Detail

| Capability | Since | Status | Error handling | Notes |
|---|---:|---:|---|---|
| Challenge issuance | 0.4.0 | Active | E0701 | Written on diagnostics; blocks existing open challenge. |
| Proof verification | 0.4.0 | Active | E0702-E0705/E0707 | Re-checks source, tests, toolchain, source hash, evidence, approval. |
| Toolchain binding | 0.4.0 | Active | E0703 | Uses `toolchain_fingerprint()`. |
| Source hash binding | 0.4.0 | Active | E0702/E0704 path | Receipt source must match current hash. |
| Approval HMAC | 0.4.0/0.5.0 | Active | E0706-E0707 | `FI_ENFORCE_KEY`, `FI_ENFORCE_KEY_ID`, `FI_ENFORCE_TRUSTED`. |
| Approval suite binding | 0.6.3 | Active | E0707 | Approval stores and MAC-protects a SHA-256 hash of all test definition hashes; reject suite mismatch. |
| Trusted mode | 0.5.0 main | Active | E0706/E0707 | `FI_ENFORCE_TRUSTED` or key-present approval verification. Since 0.6.4 trusted mode never creates an approval. |
| Key rotation | 0.6.5 | Active | E0706/E0707 | `FI_ENFORCE_PREV_KEYS` previous keys accepted while verifying approvals; signing uses `FI_ENFORCE_KEY`. |
| Audit ledger | 0.6.6 | Active | E0708 | `.fi/enforce/<stem>.history` hash-chained events; reject a broken chain. |
| Human-first proof UX | 0.5.0 | Active on main | E0701-E0707 | Readable problem/proof, hidden approval. |
| Baseline test integrity | 0.6.0 | Active | E0704 | SHA-256 hashes of baseline test definitions; reject removed or edited tests. |
| Evidence quality | 0.6.1 | Active | E0704 | New regression-test evidence must contain at least one `assert` statement. |
| Evidence copy check | 0.6.2 | Active | E0704 | Regression evidence that copies a baseline test body is rejected. |

## 7. Planned Roadmap (Versioned)

This roadmap aligns with `docs/VISION.md` and `docs/ENFORCEMENT_PLAN.md`. Dates
are TBD; versions are planning targets.

| Target | Scope | Feature/versioning deliverables | Error handling deliverables |
|---:|---|---|---|
| 0.4.x | Patch/hardening | doc alignment, bugfixes, CI stability, no contract breaks; legacy sign-receipt restricted then removed in 0.5.0 UX; E07xx mapping tightened | clarify existing E07xx messages/mapping |
| 0.5.0 | Human-first enforcement | `--proof` UX, readable problem/proof files, hidden CI approval, migration policy | stable error-code mapping/aliases; no silent downgrade |
| 0.6.0 | Evidence/ledger | baseline test hashes shipped; stronger evidence binding, audit ledger, verifier extensibility design | new/extended enforcement diagnostics, versioned schemas |
| 0.6.1 | Evidence quality | regression-test evidence must contain `assert`; assert-free evidence rejected | `E0704` |
| 0.6.2 | Evidence binding | baseline test body hashes; reject regression evidence that copies a baseline body | `E0704` |
| 0.6.3 | Keyed suite signature | approval MAC binds SHA-256 of all current test hashes | `E0707` |
| 0.6.4 | Trusted verification | trusted mode verifies an existing approval and never creates one | `E0706` |
| 0.6.5 | Key rotation | `FI_ENFORCE_PREV_KEYS` previous keys accepted during verification | `E0706`/`E0707` |
| 0.6.6 | Audit ledger | hash-chained `.history` events; reject tampering | `E0708` |
| 0.6.7 | M4 mutable locals | `let mut` and assignment; reject assignment to immutable bindings | `E0313` |
| 0.7.0 | Agent containment/crypto ops | deny/allow protocol, key rotation/multi-key, policy hooks | explicit auth/policy failure codes |
| 0.8.0 | Systems compiler expansion | broaden native backend coverage and toolchain support | new native/codegen/runtime diagnostic classes |
| 0.9.0 | Systems model MVP | ownership/borrow, C ABI MVP, systems stdlib core | memory/FFI safety diagnostics |
| 1.0.0 | Stable contract | stable syntax/spec/diagnostic/format contracts for v1 scope | compatibility/deprecation policy enforced |

## 8. Change Control Checklist

Any PR that changes behavior must:

1. Update code and tests.
2. Update `CHANGELOG.md`.
3. Update this `VERSIONING.md` (feature row, diagnostic row, format row, or roadmap).
4. Update `docs/spec.md` / `docs/ai-features.md` / `docs/ENFORCEMENT_PLAN.md` / `docs/VISION.md` when affected.
5. Keep CI green (`cargo fmt/clippy/test`, e2e, enforcement gates).
6. If breaking: bump MINOR/MAJOR per policy and document migration.

## 9. Known Gaps

- Some `0.1.0*`/`0.2.0*` diagnostic introduction versions are inferred from
  release grouping, not per-commit archaeology.
- `0.4.x` trusted mode is implemented on `main` but not yet in a tagged release.
- Planned redesign versions (native/ownership/C ABI) are targets, not commitments.
