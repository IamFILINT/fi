# 15 — VM runtime audit and execution semantics

**Audit target:** Fi source at main commit 9b787ff916860bdec5c8cbe72953e9c98e69adc1 (0.6.7); VM source blob 3cc0fd1ee03e83116f3851913d1dacee9b36bec8.
**Primary source:** crates/fi-vm/src/lib.rs (2,721 lines; full file read, including embedded tests), cross-checked against fi-ir, fi-codegen, and docs/spec.md.
**Status:** full-file static audit completed; runtime tests and dynamic validation were not executed.

## 1. Runtime architecture

The VM receives a fi_ir::Program and VmOptions. A program maps function names to Function { name, slots, code }. Each invocation creates a VM with a value stack, a vector of call frames, a global instruction counter, and an optional persistent Python worker.

A frame stores a function name, base index into the shared value stack, and instruction pointer. The interpreter fetches and clones the current opcode, executes it, and advances the current frame. Direct calls allocate the callee's declared slot range on the shared stack and push a new frame. Return pops the result, truncates the stack to the callee's base, pushes the result for the caller, and removes the frame.

The VM has a fixed instruction budget of 10,000,000 instructions per top-level invocation. This limits executed instructions, not memory consumption, recursion depth, tensor allocation, string growth, or external-call duration.

## 2. Opcode coverage and runtime behavior

The VM match handles the current Op variants:
- constants and slots: Push, Load, Store, Pop;
- scalar operations: arithmetic, negation, boolean not, equality and ordering;
- control flow: Jump, JumpIfFalse, Call, Ret;
- observability: Trace, Assert, Check;
- records: MakeRecord, GetField;
- tensors: TensorFill, TensorNew, TensorAdd, TensorSum, TensorShape;
- bytes: Index, Slice, byte concatenation and conversion builtins;
- interop: CallExtern, CallPy.

This is the VM's current opcode implementation inventory, not proof that all bytecode is valid. There is no independent, complete bytecode verifier before execution. Runtime checks catch many invalid operations, but they are not a substitute for validating jump targets, stack-height consistency, slot bounds, call signatures, tensor invariants and all opcode operands before execution.

## 3. Confirmed semantic and robustness findings

### FI-VM-001 — NaN ordering is collapsed to equality

**Severity:** P1 semantic correctness.
**Evidence:** float ordering uses partial_cmp(b).unwrap_or(Ordering::Equal). For NaN, partial_cmp returns None, which is converted to Equal. The subsequent mapping makes NaN < x and NaN > x false, but also makes NaN <= x and NaN >= x true. IEEE-754 unordered comparisons should make all four ordered comparisons false.

**Required action:** define Fi's float comparison contract and replace the fallback with explicit unordered handling. Add tests for NaN on both sides of all four comparisons, infinities, signed zero, and cross-backend parity. Do not silently change behavior without a versioned semantic decision if the behavior is already considered public.

### FI-VM-002 — Integer arithmetic overflow semantics are only partially explicit

**Severity:** P1 contract gap.
**Evidence:** integer addition, subtraction, multiplication and unary negation use wrapping operations. Integer division and remainder use checked operations and report R0014 for the i64::MIN / -1 and remainder-overflow cases. Division by zero reports R0005.

**Impact:** The implementation mixes wrapping and trapping behavior. The public specification describes signed 64-bit integers and reports integer overflow but does not fully specify which operators wrap and which trap.

**Required action:** owner must approve a single arithmetic model (wrapping, checked, saturating, or explicit variants), document it, and test the same boundaries in VM/JIT/LLVM. Until then, no backend may independently choose overflow behavior.

### FI-VM-003 — Logical && and || are eager in the current lowering

**Severity:** P1 semantic contract gap.
**Evidence:** fi-codegen emits both operands followed by Op::And or Op::Or; VM pops both values and combines them. No jump-based short-circuit lowering is used for these operators.

**Impact:** Both operands are evaluated. Calls or other permitted effects in the right operand can run even when the left operand already determines the result. The public spec lists && and || but does not state whether they short-circuit.

**Required action:** owner decision required. If eager semantics are intentional, specify and test them. If short-circuit semantics are intended, implement branch-based lowering consistently across every backend and add side-effect-sensitive tests. Do not infer the desired behavior from Rust.

### FI-VM-004 — Resource limits are incomplete

**Severity:** P1 for untrusted programs; P2 otherwise.
**Evidence:** the VM enforces an instruction limit, and tensor element-count multiplication uses checked usize multiplication. However, tensor allocation, string/bytes concatenation, stack growth and recursive frame growth have no explicit Fi-level quotas. Large valid dimensions can still cause allocator failure or process termination. The Python bridge has a 64 MiB response-frame limit, but the worker call has no wall-clock timeout.

**Required action:** define per-execution memory, stack/frame, tensor and interop time budgets. Decide whether allocation failure becomes a diagnostic or is process-fatal. Add stress tests under controlled resource limits.

### FI-VM-005 — Python bridge request lengths are narrowed to u32

**Severity:** P2 robustness.
**Evidence:** push_bytes writes bytes.len() as u32 without checked conversion. The response reader does enforce a 64 MiB frame ceiling. The request path has no matching explicit length validation.

**Required action:** use checked length conversion and return a structured runtime error before writing a truncated frame. Add protocol boundary tests and document the maximum request size.

### FI-VM-006 — FFI is explicitly unsafe and not sandboxed

**Severity:** P0 if misrepresented as a security boundary; otherwise OBS.
**Evidence:** Unix FFI uses dlopen/dlsym and transmutes raw symbol pointers into C function pointers for scalar signatures. The VM requires allow_ffi and a library allowlist, but loading and executing an allowed library runs native code in-process. No sandbox or signature proof exists. The inspected path does not close the dynamic library handle after each call.

**Required action:** retain explicit trust language; treat allowed native libraries as fully trusted code. Audit handle lifetime and ABI declaration validation. Do not call the allowlist a sandbox.

### FI-VM-007 — Python module allowlisting is capability gating, not isolation

**Severity:** P0 if misrepresented as a security boundary; otherwise OBS.
**Evidence:** the VM starts a persistent python3/python subprocess, imports the selected module, and communicates over a framed pipe. The child is not shown to run under an OS sandbox, resource jail, restricted filesystem, or network policy. Module code executes with the child process's OS permissions.

**Required action:** describe the boundary accurately. A real sandbox requires OS-level isolation, explicit environment/working-directory policy, resource limits and a threat model.

### FI-VM-008 — Stack-machine safety relies on trusted code generation

**Severity:** P1 for externally supplied FIBC.
**Evidence:** VM stack operations perform local underflow and slot checks, but the bytecode decoder does not perform a full control-flow/stack verifier. Branch targets and stack effects are trusted to be well-formed enough to reach runtime checks. Function slots and call arities are not comprehensively verified before execution.

**Required action:** design a verifier between decode and execution. It must validate all function references, jump targets, slot indices, stack-height joins, call arities, return shape, tensor dimensions and operand invariants. Fuzz the decoder and verifier separately from the VM.

## 4. Additional implementation observations

- The interpreter clones each opcode before dispatch. This simplifies borrowing but may contribute overhead; profile before changing it.
- A single instruction counter is shared across nested calls, which gives a whole-invocation budget rather than a per-frame budget.
- Integer division explicitly checks zero and overflow; integer add/sub/mul/neg wrap.
- Float division and remainder reject a zero divisor, including negative zero; the public float contract should state this behavior.
- Tensor dimension product is checked for integer overflow, but allocation size and memory budget are not checked at the language level.
- Byte indexing rejects negative and out-of-range indices with R0016. Byte slicing clamps endpoints to the byte length and returns empty bytes when the clamped start exceeds the end.
- Record field lookup is name-based at runtime. The type checker is expected to reject invalid field access before normal code generation.
- ask, ask_as and ask_tool remain deterministic local stubs; they are not provider requests.
- Trace JSONL is formatted by the VM and trace/stream output is written to stdout. Output-channel separation is a CLI/runtime contract that needs explicit tests.
- The Python worker is killed and waited for on drop; an indefinitely blocked worker call can still block before drop is reached.

## 5. Required verification matrix

Before changing VM semantics, run:
1. all fi-vm unit tests;
2. all fi-ir, fi-codegen, fi-typeck, lexer and parser tests;
3. full workspace tests;
4. source-level test suite;
5. VM/JIT/LLVM differential tests for every supported shared opcode;
6. malformed FIBC corpus and fuzz tests;
7. resource stress tests for deep recursion, large tensors, large byte strings and blocked interop.

Required new cases:
- float NaN/infinity/signed-zero ordering;
- each integer operation at i64::MIN and i64::MAX;
- eager/short-circuit side-effect behavior for both boolean operators;
- branch target equal to code length, beyond code length, and integer-conversion boundaries;
- stack underflow and inconsistent stack heights at control-flow joins;
- recursive calls near the chosen frame limit;
- Python request size, response size, timeout and worker crash;
- FFI missing library/symbol, unsupported ABI signatures and library lifetime.

No command or test was executed during this static audit. Test source presence is not a pass.

## 6. Work-package boundaries

**FI-VM-SEMANTICS-001:** owner decision and tests for float ordering, integer overflow and boolean evaluation order. No implementation before decisions are accepted.

**FI-FIBC-VERIFY-002:** independent bytecode verifier design, then implementation in a separate package. Do not bury verifier logic inside VM dispatch.

**FI-VM-RESOURCE-003:** resource budgets and interop timeout policy. Must include CLI options/defaults and threat-model implications.

**FI-VM-INTEROP-004:** audit FFI/Python trust boundary, ABI correctness, dynamic-library lifetime and worker lifecycle.

Each package must pin the current Fi commit, list exact files, include negative tests, and report exact commands/results. This chapter is a runtime audit, not permission to implement all four packages in one patch.
