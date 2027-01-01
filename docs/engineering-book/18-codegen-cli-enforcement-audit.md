# 18 — Code generation, CLI, diagnostics and enforcement audit

**Audit target:** Fi main commit 9b787ff916860bdec5c8cbe72953e9c98e69adc1 (0.6.7).
**Sources fully read:** fi-codegen/src/lib.rs (826 lines; blob 9454ef344108adbcb0dae451b206b91d98c32794), fi-ir/src/lib.rs (798 lines; blob e5dca3d1c58660fe5291d974f3203a247cbd25d1), fi-diagnostics/src/lib.rs (352 lines; blob ce071dfc3cb35d397b913bd7404d77e15b75e1ec), fi-diagnostics/src/sha256.rs (243 lines; blob 22d3576a0e0db68c982f7fd731098be7402da2a5), fi-cli/src/lib.rs (1,607 lines; blob 459a8edb79f7a9c0ce30081a041f687582257322), fi-cli/src/enforce.rs (1,255 lines; blob b09eb6a6ca49ea89e99262f28b5d77f902c264c0).
**Status:** full-file static pass complete for these files. Embedded tests were read; no tests or commands were executed.

## 1. Code generation

The code generator lowers the parsed AST to FIBC stack bytecode. It owns lexical name-to-slot maps, allocates slots, emits and patches branches, emits synthetic test/tool functions, substitutes prompt arguments and emits C/Python interop instructions.

Block scopes restore the slot counter when leaving the block, so non-overlapping nested scopes can reuse slots. Mutable assignment added in 0.6.7 is lowered to the existing Store opcode. No new bytecode opcode was introduced for mutability.

### FI-CG-001 — Slot allocation saturates and can alias at the u16 boundary

**Severity:** P1.
**Evidence:** Compiler::allocate returns next_slot and advances it with saturating_add(1). Function slots and Load/Store operands are u16. No explicit parser/type-checker maximum for simultaneously allocated slots was found in the complete audited source.

**Impact:** after the counter reaches u16::MAX, later allocations return the same slot instead of reporting a limit error. A sufficiently large function or a prompt-heavy scope can therefore alias local/temporary storage.

**Required resolution:** impose a checked maximum before slot allocation, emit a source diagnostic, and test the largest valid count and first invalid count. Do not silently widen the IR without reviewing FIBC compatibility.

### FI-CG-002 — Call argument count narrows usize to u16

**Severity:** P1.
**Evidence:** direct call lowering stores args.len() as u16. No explicit source-level argument-count bound was found in the complete parser/type-checker source audit.

**Impact:** a call with more than 65,535 arguments can encode a truncated argc, causing the VM and backends to pop a different number of values than the code generator emitted.

**Required resolution:** enforce a checked argument limit during parsing/type checking or code generation and return a source diagnostic. Add boundary tests.

### FI-CG-003 — Codegen assumes successful prior type checking

**Severity:** OBS / API precondition.
**Evidence:** unresolved variables can lower to Unit, unknown assignment targets lower by popping the produced value, and unresolved direct calls still lower to Call. The CLI's normal pipeline type-checks before code generation, but the public compile function itself accepts a syntax Program and does not carry a checked-program type.

**Impact:** callers that invoke codegen directly on invalid AST can produce misleading or invalid FIBC instead of a type error.

**Required resolution:** document the precondition or introduce a checked-program boundary in a future architecture decision. Do not duplicate the type checker inside codegen.

## 2. FIBC and IR boundary

The current IR is a stack-machine Program with functions, slots and Op variants. FIBC format version is 3. The codec sorts function names, serializes opcode tags and values, and rejects bad magic, unsupported versions, duplicate function names, truncated reads and trailing bytes.

The codec's current implementation still contains unchecked narrowing conversions for function count, string lengths, code lengths, argument/field counts and tensor dimensions. Decoding also lacks a complete control-flow and stack verifier. The detailed wire audit is in chapter 12; this chapter treats it as an architectural dependency rather than duplicating the full opcode table.

**Required boundary:** only verified FIBC should be accepted by any future public bytecode-loading or execution API. Decode success is not verification success.

## 3. CLI orchestration

The CLI owns command parsing and orchestrates analyze/check/test/run/build/exec/disassembly/explain/optimize/enforce paths. The normal source pipeline analyzes and type-checks before code generation or execution. CLI flag validation rejects unknown flags for the command-specific allowlist. Source tests and backend operations are dispatched from this crate.

### FI-CLI-001 — JIT fallback diagnostics are unreachable in the run path

**Severity:** P1 observability and backend-verification.
**Evidence:** the run command enters its JIT attempt only when jit_flag is true and trace, trace_jsonl and stream are all false. If JIT compilation fails, the error is printed only under if trace, a condition that is false for this path. If is_jittable returns false, the CLI skips JIT and runs the VM without a fallback notice.

**Impact:** fi run --jit can silently execute on the VM. A user or benchmark harness may believe it measured JIT when the command actually used the VM. The same issue undermines evidence that JIT supports a program.

**Required resolution:** expose the actual selected backend in a machine-readable result or explicit stderr notice, with a quiet-mode policy that does not conceal fallback from benchmark/test harnesses. Add tests for unsupported opcode, JIT compilation failure and successful JIT execution. Keep return values and stdout compatibility stable.

### FI-CLI-002 — CLI unit tests are not a substitute for end-to-end backend execution

**Evidence:** the CLI source includes 14 embedded tests for examples, optimization, standalone payload round trips, source tests, positional parsing and flag rejection. The JIT and AOT integration paths are covered elsewhere by crate tests and CI configuration. No command was executed in this audit.

**Required resolution:** keep CLI routing tests separate from runtime semantic tests; record which backend actually ran.

## 4. Diagnostics and hashing

The diagnostics crate defines source spans, diagnostics, labels, help text, a diagnostic bag, rendering, location mapping, a diagnostic explanation catalogue and toolchain fingerprints. The SHA-256/HMAC implementation is local code with test vectors for empty input, abc, long input, multiple blocks and RFC 4231 HMAC cases.

Observed boundaries:
- spans and offsets are byte-based;
- line/column rendering is derived from source offsets;
- diagnostic catalogue completeness has a test;
- the custom SHA-256/HMAC implementation has known-answer tests but has not received an independent cryptographic audit.

**Required resolution:** retain stable diagnostic codes and test catalog-to-source consistency. Before using custom cryptography as a security primitive, obtain independent review or use a maintained implementation. Tests against standard vectors are necessary but do not constitute a security audit.

## 5. Enforcement audit

The enforcement module:
- hashes source and test definitions/bodies;
- builds a problem record and proof template;
- serializes and parses problem/proof/approval formats;
- verifies regression evidence;
- creates HMAC approvals and supports previous-key rotation;
- records a hash-chained local audit ledger;
- emits JSON results for CLI consumers.

The design is a local fail-closed workflow for generated code. It is not a security sandbox, does not prevent local file editing or bypassing the CLI, and does not make the local ledger tamper-proof against an actor who can rewrite the file. The ledger chain is not a digital signature. Native C and Python interop remain trusted-code execution paths.

**Required resolution:** preserve the separation between source validation, approval authenticity, audit history and OS isolation. Do not describe the enforcement workflow as an agent sandbox or hostile-code containment system.

## 6. Standalone payload and workspace/toolchain boundary

The standalone helper appends an FIBC payload followed by an eight-byte little-endian payload length and a fixed FISTDv1 magic trailer. Loading checks the trailer and that the payload length fits within the file before reading the payload. The trailer does not authenticate the payload; bytecode decoding and any future verifier remain separate responsibilities. The helper narrows file metadata length and trailer payload length from u64 to usize without checked conversion, which should be addressed if 32-bit targets are supported. The workspace pins Rust 1.75 as its minimum and uses Cranelift plus Inkwell/LLVM 14 in the native backends; the actual host toolchain must be recorded for reproducible AOT/JIT validation.

## 7. Required verification

Before changes to these modules:
1. run all tests in fi-codegen, fi-ir, fi-diagnostics and fi-cli;
2. run the full workspace test suite;
3. run FIBC encode/decode round-trip and malformed-bytecode tests;
4. run source-level tests and all CI-configured backend examples;
5. add slot and argc boundary tests;
6. add CLI tests that prove the actual backend selected;
7. test enforcement artifact tampering, key rotation and audit-chain failures;
8. review cryptographic changes independently.

No test, CLI command, build or benchmark was executed during this audit.

## 8. Work packages

- **FI-CG-LIMITS-001:** checked limits for slots, call arguments and every narrowed FIBC count/length.
- **FI-CLI-BACKEND-002:** observable JIT selection/fallback and backend-specific CLI tests.
- **FI-IR-VERIFY-003:** separate verified-bytecode boundary, coordinated with chapter 12 and chapter 15.
- **FI-DIAG-SEC-004:** diagnostic catalogue consistency and independent cryptographic review policy.
- **FI-ENFORCE-TRUST-005:** preserve accurate local enforcement trust boundaries and test artifact tampering.

Each package must be isolated, bounded and based on an owner-approved contract.
