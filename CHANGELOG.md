# Changelog

All notable changes to Fi are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
Semantic Versioning.

## [Unreleased]

## [0.6.7] - 2027-01-01

### Added

- M4 ownership model, first slice: mutable locals. `let mut x: int = 0;` declares a mutable binding, and `x = expr;` assigns to it. Bindings stay immutable by default; assignment to a binding without `mut` fails with `E0313`. Parameters are immutable.
- Assignment compiles to the existing slot `Store` op, so `fi run`, `fi run --jit`, and `fi build --backend llvm` all run mutable locals.
- New example `examples/ownership.fi` and CI step "Ownership mutable locals" check VM, JIT, and LLVM AOT output, plus rejection of immutable assignment.

## [0.6.6] - 2027-01-01

### Added

- Enforcement audit ledger: `fi enforce` appends hash-chained events to `.fi/enforce/<stem>.history` (`fi-audit-v1`). Events are `problem` when a problem is written, `rejected` when proof verification fails, and `verified` when the problem closes. Each entry stores sequence number, event, problem id, source hash, suite hash, previous hash, and its own SHA-256 hash. A broken chain fails closed with `E0708`.
- CI checks that the ledger is written, that `verified` is recorded, and that tampering with an entry fails with `E0708`.

## [0.6.5] - 2027-01-01

### Added

- Enforcement key rotation: `FI_ENFORCE_PREV_KEYS` takes a comma-separated list of previous keys (each at least 16 bytes). Approval verification accepts a MAC made with the current `FI_ENFORCE_KEY` or any previous key. New approvals are still signed with `FI_ENFORCE_KEY`.
- CI checks that a rotated key verifies an old approval only when the old key is in `FI_ENFORCE_PREV_KEYS`.

## [0.6.4] - 2027-01-01

### Changed

- Trusted enforcement mode (`FI_ENFORCE_TRUSTED`) now verifies an existing hidden approval and never creates one. If the approval file is missing, `fi enforce` fails closed with `E0706`. Use `FI_ENFORCE_KEY` first to create the approval.
- CI checks that trusted mode without an approval fails closed and writes no approval file.

## [0.6.3] - 2027-01-01

### Added

- Enforcement approvals now bind the current test suite: the hidden approval includes a `suite` field with the SHA-256 of all current test definition hashes, and the HMAC covers that field. `fi enforce` rejects an approval whose suite does not match the current tests (`E0707`). Old approval files without a `suite` field still verify in local no-key mode, and fail closed when a key is configured.

## [0.6.2] - 2027-01-01

### Added

- Enforcement now records a SHA-256 hash of each baseline test body (`baseline-body-hash` lines in `fi-problem-v1`) and binds those hashes into the problem id. A proof is rejected with `E0704` when a new regression-test evidence entry copies the body of a baseline test.
- CI checks that copied baseline evidence fails closed.

## [0.6.1] - 2027-01-01

### Added

- Enforcement evidence quality: a new regression-test evidence entry must contain at least one `assert` statement. A test that only uses `check` or has no assertion is rejected with `E0704`.
- CI checks that trivial regression evidence fails closed.

## [0.6.0] - 2027-01-01

### Added

- Enforcement now records a SHA-256 hash of each baseline test definition in `fi-problem-v1` (`baseline-hash` lines) and binds those hashes into the problem id. `fi enforce` rejects a proof when a baseline test was removed or edited (`E0704`). Old problem files without hashes still verify by test name.
- CI checks that a proof with an edited baseline test fails closed.

## [0.5.9] - 2027-01-01

### Changed

- `fi run --jit` and `fi exec --jit` now run a record-returning `main` on the JIT and print nothing, matching the VM and LLVM AOT. The 0.5.5 VM fallback for this case is removed.

## [0.5.8] - 2026-12-31

### Added

- LLVM AOT (`fi-llvm`) now tracks record schemas and field types. Record field access returns the real field type, so string/float/bool fields work in `print`, arithmetic, and comparisons.
- LLVM AOT now compiles structural record equality (`==`/`!=`) field-by-field, including nested record fields and string/float/bool/int fields.
- LLVM AOT now passes and returns records as `i64` bits consistently (previously record parameters used a pointer signature).

### Fixed

- A native LLVM executable whose `main` returns a record no longer prints the raw pointer value. It runs `main` and prints nothing, like the VM.

## [0.5.7] - 2026-12-31

### Added

- Cranelift JIT (`fi-jit`) now compiles `print` on Unix for `int`, `float`, `bool`, `str`, and `bytes` arguments. Output formatting matches the VM (`bytes[2]{61 62}`, `4.0`, `true`/`false`). The JIT now tracks `bool` separately from `int` in its type inference so boolean arguments print as `true`/`false`.

## [0.5.6] - 2026-12-31

### Added

- Nested records: a record field may now use another declared record as its type (including forward references). Recursive record types (direct or mutual) are rejected with `E0309`. VM, Cranelift JIT, and record display support nested record values.
- Cranelift JIT (`fi-jit`) now compiles structural equality (`==`/`!=`) for records with nested record fields, comparing each nested record field-by-field.

## [0.5.5] - 2026-12-31

### Added

- Cranelift JIT (`fi-jit`) now compiles `assert`, `check`, bytes indexing (`b[i]`), and bytes slicing (`b[start..end]`) natively on Unix. `assert` failures report `R0009` and print the message; out-of-bounds indexing reports `R0016`, matching the VM.

### Changed

- `fi run --jit` and `fi exec --jit` fall back to the VM when `main` returns a record. Previously the JIT returned a malloc pointer and the CLI printed it as an integer. (0.5.4's "VM fallback removed" is reversed.)

## [0.5.4] - 2026-12-12

### Added

- Cranelift JIT (`fi-jit`) now compiles `main` returning a record natively on Unix: record is malloc-allocated and returned as a pointer, matching the VM's record representation. Previously fell back to VM.

## [0.5.3] - 2026-12-09

### Added

- Cranelift JIT (`fi-jit`) now compiles `bytes` operations natively on Unix: literals (`b"..."`), concatenation (`+`), equality (`==`/`!=`), lexicographic ordering (`<`, `<=`, `>`, `>=`), `bytes_len`, `str_to_bytes`, and `bytes_to_str`. Bytes share the same `{len, data}` struct layout as strings; concat/equality reuse the existing string helpers. 10 new tests covering concat, eq/ne, ordering, length, cross-function, and conversion round-trip.

## [0.5.2] - 2026-12-09

### Added

- Cranelift JIT (`fi-jit`) now compiles record structural equality (`==`/`!=`) natively on Unix: compares records field-by-field (Int/Float/Str) with no allocation, falling back to the VM only for nested records or unsupported field types. 6 new tests covering equality, inequality, mismatch, single-field-diff, mixed int/float, string fields, and cross-function record comparison.

## [0.5.1] - 2026-12-09

### Added

- Cranelift JIT (`fi-jit`) now compiles string literals, string concatenation (`+`), and string equality (`==`/`!=`) natively on Unix: strings are represented as `malloc`-allocated `{len, data}` structs matching the AOT backend's `fi_string` layout. String operations remain on the VM for non-Unix platforms.

## [0.5.0] - 2026-12-09

### Added

- Phase B Rust C ABI MVP hardening: `--allow-ffi-lib <path>` allowlist gate (`R0103`), generalized scalar extern dispatch (arity 0-4, int/float/bool combos), expanded extern CI e2e fixtures and deny-default/allowlist checks.
- Native FFI (`CallExtern`) support in both Cranelift JIT (`fi-jit`) and LLVM AOT (`fi-llvm`): extern functions with `int`/`float`/`bool`/`unit` results and `int`/`float`/`bool` parameters (no `unit` args), consistent ABI matching VM, full `--allow-ffi`/`--allow-ffi-lib` gating at run time (JIT/VM) and build time (AOT). CI validates VM, JIT, and AOT execution against a Rust cdylib fixture with deny-by-default and allowlist checks.
- FFI allowlist path matching hardened (exact/basename/canonicalized absolute path).
- Cranelift JIT (`fi-jit`) now compiles float remainder (`%`) natively via libm `fmod` (Unix), matching VM semantics (trap on zero divisor, sign of dividend); VM fallback remains for non-Unix platforms or if libm is unavailable.
- Cranelift JIT (`fi-jit`) now compiles record literals (`MakeRecord`) and field access (`GetField`) natively on Unix: records are represented as malloc'd i64 arrays (float fields stored as bit patterns). Record comparison (`==`/`!=`) and `main` returning a record intentionally fall back to the VM (structural equality).
- Python bridge prototype: `extern "Python"` scalar module calls (incl. `str`) via persistent subprocess bridge, `py` effect, `--allow-py`/`--allow-py-module` gating (`R0101`-`R0103`), and `examples/py_bridge.fi` CI e2e.
- Interop calls emit `ffi_call`/`py_call` trace events with target, arguments, and result.
- Python module allowlist entries now cover dotted submodules (`--allow-py-module os` allows `os.path`).
- Source-level `test` blocks may call extern C/Python functions, gated by `fi test`/`fi enforce` `--allow-ffi`/`--allow-py` (and allowlists).
- `docs/INTEROP.md` updated with no-upstream-modification Rust/Python interop model and Phase B status.
- First-class `bytes` type: `b"..."` literals with `\xNN` escapes, `bytes + bytes` concatenation, lexicographic byte comparison (`<`, `<=`, `>`, `>=`), indexing (`b[i]`), slicing (`b[start..end]`, clamped), Python bridge interop, explicit hex print representation (`bytes[3]{61 62 63}`), and `str_to_bytes`/`bytes_to_str`/`bytes_len` builtins (`R0015` invalid UTF-8, `R0016` index out of bounds).
- M1 standalone executable compiler: `fi build --standalone` produces an executable with an embedded FIBC payload (trailer format: payload bytes + `u64 length` + 8-byte magic). Zero-argument invocation on the standalone binary decodes and runs its payload, validated in CI on Linux.
- M2 Cranelift JIT backend (`fi-jit` crate): `fi run --jit` and `fi exec --jit` compile integer/bool/float functions (including Div, Mod, float arithmetic, direct calls) to native machine code via Cranelift. Automatic VM fallback for unsupported operations (agents, prompts, tensors, strings) and for compilation errors. CI validates JIT/VM equivalence on arithmetic, if/else, bool and/or, neg/mul, Div/Mod, float arithmetic, calls, and bytecode exec round-trip.
- `fi-jit` benchmark example (`cargo run --release -p fi-jit --example bench`) compares VM and JIT on recursive integer and float `fib`; CI smoke-run validates that both engines compute the same results.
- M3 LLVM AOT first slice (`fi-llvm` crate, Inkwell on LLVM 14): `fi build --backend llvm` emits a native executable for integer/bool/float/string/bytes/unit programs (arithmetic, string/bytes concatenation and equality, bytes ordering, comparisons, control flow, direct calls, `print`, `str_to_bytes`, `bytes_to_str`, `bytes_len`, and unit returns/`print` results, including float remainder and true/false bool printing and boolean `main` output; AOT support for `assert`, bytes index/slice, `check` trace output, and record literals with field access). CI builds and runs `examples/hello.fi` natively.
- Record literals: `Name { field: expr, ... }` construct values for a declared record; fields may be listed in any order and each declared field must appear exactly once. Record field access (`record.field`) is unchanged. Supported across the VM, JIT, and LLVM AOT backends.

### Changed

- Enforcement UX (0.5.0 main): human-first `fi enforce <file.fi> [--proof] [--json] [--allow-ffi] [--allow-ffi-lib]`; readable `.fi/enforce/*.problem.txt` + `*.proof.txt`; hidden `.approval` (HMAC when key/trusted). Removed old receipt/attestation/sign/verify CLI.
- Docs refreshed: `README.md`, `docs/spec.md`, `docs/ai-features.md`, `docs/ENFORCEMENT_PLAN.md`, `docs/VERSIONING.md`, `docs/VISION.md`, `docs/INTEROP.md` aligned to current main behavior.
- FIBC format version bumped to `3` for the new `CallPy` opcode (`34`); extern `CallExtern` decoding added.

### Legacy notes (0.4.x enforcement, retained in history)

- `docs/ENFORCEMENT_PLAN.md` as source-of-truth enforcement plan (As-Is architecture, threat model, gaps, phased roadmap).
- `FI_ENFORCE_TRUSTED` trusted mode; old sign-receipt/verify-attestation CLI removed in 0.5.0 UX.
- `fi enforce` fail-closed repair gate: any diagnostic issues a sealed challenge
  beside the source under `.fi/enforce/`, and a sealed `--proof` is accepted only after the
  compiler revalidates a diagnostic-free source, all tests pass, and every
  challenge diagnostic names a new passing regression test.
- `E0701` through `E0709` diagnostics for open challenges, invalid receipts,
  toolchain mismatches, failed evidence, missing challenges, attestation key/MAC
  failures, attestation/receipt mismatches, and missing or invalid receipt MACs.
- SHA-256 challenge and receipt seals, plus source-hash binding so a receipt
  cannot be reused with a different repaired source.
- `fi enforce --json` for machine-readable challenge, pass, and failure results.
- Enforcement challenges now live beside the source file, avoiding collisions
  between files with the same stem in different directories.
- Toolchain fingerprints now include the Rust compiler version, Fi version, and
  diagnostic-catalog hash.
- `fi enforce (removed) <file>` and `(removed) <file>`, plus
  `fi verify-attestation` (legacy, removed in 0.5.0 UX), add HMAC-SHA256 CI-authority attestations keyed by
  `FI_ENFORCE_KEY`, binding the toolchain, challenge, source hash, and exact
  receipt hash. `FI_ENFORCE_KEY_ID` supports key rotation, and
  `fi verify-attestation --source <file>` (legacy, removed in 0.5.0 UX) also binds the current source. CI uses
  the `FI_ENFORCE_KEY` secret when configured and falls back to a non-secret
  round-trip key for fork pull requests.
- Enforcement challenges are now signed with HMAC-SHA256 via a
  `<challenge>.mac` sidecar (`(removed)`) under the `FI_ENFORCE_KEY`,
  and receipts verify the challenge MAC before accepting the sealed challenge.
  The MAC binds the key id from `FI_ENFORCE_KEY_ID` (default `default`). Successful
  verification removes both the challenge and its MAC sidecar.
- Enforcement receipts are now signed with HMAC-SHA256 via a
  `<receipt>.mac` sidecar (`(removed)`) under the `FI_ENFORCE_KEY`, and
  `fi enforce --proof` verifies the receipt MAC before accepting the sealed
  receipt. The MAC binds the key id from `FI_ENFORCE_KEY_ID` (default `default`).
- New `fi sign-receipt <file>` command (legacy; removed in 0.5.0 UX) signed a receipt with the enforcement key.

### Changed

- `fi check`, `fi test`, `fi optimize`, `fi run`, and `fi build` now treat every
  diagnostic, including warnings, as blocking.

## [0.4.0] - 2026-11-30

### Added

- Typed tool declarations with `tool`, `tools(...)`, and `ask_tool(...)`.
  Tool sets must name declared tools with a common return type and execute
  deterministic pure tool bodies.
- `E0312` diagnostics for invalid tool declarations and tool calls.
- `R0013` diagnostics for invalid toolsets or missing compiled tool functions.

### Changed

- `fi check` also reports tool declarations.

### Fixed

- `if` without `else` no longer unbalances the VM stack on the false path.
- Local bindings can no longer silently shadow callable function or builtin names.
- Declarations can no longer shadow builtins, and duplicate record/function/prompt names are rejected.
- `chain` calls and calls to functions declaring the `agent` effect no longer require an enclosing `agent` block.
- Returns nested in `if` branches are recognized when checking function return types.
- Tensor equality, integer division overflow, and prompt callee substitution now behave consistently.
- Parser errors for missing types or malformed tensor dimensions no longer swallow the next declaration.
- Streaming events now require `--stream`, and CLI flags are validated instead of silently ignored.

## [0.3.0] - 2026-11-29

### Added

- `fi run --stream` emits deterministic chunk events for `ask` responses.
- `optimize` blocks and `fi optimize` score prompt candidates against source-level
  test metrics, with optional `--write` source patching.
- `E0311` diagnostics for invalid optimizer declarations.

### Changed

- `fi check` also reports optimize blocks.

## [0.2.0] - 2026-11-29

### Added

- Typed structured outputs with `record`, `schema("Name")`, `ask_as`, nominal
  record values, and field access.
- Validation statements `assert` and `check`.
- Generation constraints `choices`, `max_tokens`, `stop_at`, `regex`, and
  `decoder`, with deterministic `R0010` failures.
- Source-level `test` blocks and the `fi test` command.
- Hardened FIBC decoding, explicit format versioning, stable traces,
  `--trace-jsonl`, and `--seed N`.
- Composable `prompt` declarations and trace-visible `chain` workflow blocks.
- String concatenation with `+`, including prompt bodies.
- `fi --version` for release identification.

### Changed

- `Value::Record` and `Op::GetField` are part of the bytecode format;
  `FORMAT_VERSION` is now `2`.
- `fi check` reports functions, records, prompts, and tests.

## [0.1.0] - 2026-11-29

### Added

- Initial compiler pipeline: source, lexer, parser, AST, type/effect/shape
  checking, IR, FIBC bytecode, and stack VM.
- CLI commands `check`, `run`, `build`, `dis`, and `explain`.
- Typed effects, tensor shapes, stable diagnostics, and deterministic `ask`.
