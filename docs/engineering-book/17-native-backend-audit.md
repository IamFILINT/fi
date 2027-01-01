# 17 — Cranelift JIT and LLVM AOT backend audit

**Audit target:** Fi main commit 9b787ff916860bdec5c8cbe72953e9c98e69adc1 (0.6.7).
**Sources:** crates/fi-jit/src/lib.rs (3,635 lines; blob 23323c637618ca63e376e427fb56dd8a375c43aa) and crates/fi-llvm/src/lib.rs (3,433 lines; blob a78f35ce64467598746ca16b390af4effa9d6b04). Both complete source files were read, including embedded tests.
**Status:** full-file static source pass complete. No compilation, test execution, generated-code inspection or cross-backend runtime comparison was performed.

## 1. Backend contract

Fi has three execution paths:
- VM: broadest implementation and reference runtime;
- Cranelift JIT: supported subset, with CLI-level fallback to VM for unsupported operations or compilation failures;
- LLVM AOT: supported subset that fails to build unsupported programs rather than falling back to VM.

The JIT and AOT backends both consume Fi's stack-machine FIBC IR. Each backend performs its own type/stack analysis and lowers supported operations to native code. These analyses are useful compiler safeguards, but they are not a shared, formally specified bytecode verifier.

## 2. Opcode support matrix

This matrix is based on the explicit JIT support predicate and LLVM translation match in the audited source. It is not a claim that every supported opcode has identical semantics.

| Opcode family | VM | Cranelift JIT | LLVM AOT |
|---|---:|---:|---:|
| Push int/float/bool/str/bytes | yes | yes | yes |
| Push unit | yes | no | yes |
| Load/Store/Pop | yes | yes | yes |
| Arithmetic and negation | yes | yes | yes |
| Equality and ordering | yes | yes | yes |
| Not/And/Or | yes | yes | yes |
| Jump/JumpIfFalse/Call/Ret | yes | yes | yes |
| Records and field access | yes | yes | yes |
| Assert/Check | yes | yes | yes |
| Byte Index/Slice | yes | yes | yes |
| CallExtern | yes | partial/platform-gated | partial/platform/toolchain-gated |
| CallPy | yes | no | no |
| Tensor operations | yes | no | no |
| Trace opcode | yes | no | treated as no-op |
| Deterministic agent/tool builtins | yes | no | no |

The VM remains the only backend with the current tensor and deterministic agent/tool host implementation. JIT fallback must be visible to tests and users; a successful command that silently ran the VM is not proof of JIT coverage.

## 3. Confirmed cross-backend semantic defects

### FI-BE-001 — LLVM AOT does not preserve VM/JIT integer division failure behavior

**Severity:** P1.
**Evidence:** VM checks integer division/remainder by zero and returns R0005; it checks the i64::MIN / -1 overflow case and returns R0014. Cranelift JIT emits explicit zero and overflow traps before sdiv/srem. LLVM AOT's integer arithmetic lowering emits build_int_signed_div/build_int_signed_rem without equivalent explicit checks.

**Impact:** AOT behavior for division by zero and signed-division overflow is not the same as VM/JIT. LLVM IR division overflow can produce poison/undefined behavior; division by zero is not converted into Fi's R0005 diagnostic by this lowering.

**Required resolution:** define a shared runtime failure contract and add explicit guards in AOT lowering before the division instruction. Add differential tests for zero, i64::MIN / -1 and i64::MIN % -1.

### FI-BE-002 — LLVM AOT float division/remainder by zero diverges from VM/JIT

**Severity:** P1.
**Evidence:** VM checks float division/remainder when the divisor compares equal to 0.0 and returns R0005. Cranelift JIT emits a zero check and trap for float division/remainder. LLVM AOT lowers to floating fdiv/frem without an equivalent zero guard.

**Impact:** VM/JIT reject a zero divisor, while AOT follows LLVM floating-point behavior and can produce infinity or NaN. This is a user-visible semantic mismatch.

**Required resolution:** owner must decide whether Fi floating division by zero is an error or IEEE-754 result. Implement the same choice across VM/JIT/LLVM and test positive zero and negative zero.

### FI-BE-003 — All three backends make ordered <=/>= comparisons true for NaN

**Severity:** P1.
**Evidence:** VM maps unordered partial_cmp to Equal. JIT implements <=/>= as the negation of ordered greater-than/less-than comparisons. LLVM AOT does the same using ordered predicates and an integer inversion. For NaN, ordered comparisons are false, so the inverted <=/>= results become true.

**Impact:** The behavior is internally consistent across current backends but violates ordinary IEEE-754 ordered comparison expectations. This is the same defect recorded as FI-VM-001.

**Required resolution:** select the language-level NaN comparison contract and implement it directly rather than deriving <=/>= by negating an ordered predicate. Test every comparison operator with NaN on both sides.

### FI-BE-004 — Backend parity tests do not establish boundary parity

**Severity:** P1.
**Evidence:** JIT contains 85 embedded tests and LLVM AOT contains 35 embedded tests. They cover arithmetic, calls, records, strings, bytes, asserts, and selected extern behavior. The inspected suites do not establish the critical NaN and division failure matrix described above. No tests were run during this audit.

**Required resolution:** create a shared semantic corpus executed through VM, direct JIT and LLVM AOT. The test harness must record which backend actually executed and compare both return values and failure codes/exit behavior.

## 4. JIT-specific findings

### FI-JIT-001 — JIT native string storage has process-lifetime retention

**Severity:** P2 resource concern.
**Evidence:** string and byte constant registries store Box::leak allocations. JIT runtime string construction allocates through the runtime allocator; no corresponding per-value free/drop path is visible in the audited source.

**Impact:** repeated compilation or execution in a long-lived host can retain constant and runtime string storage. The exact lifetime and allocator ownership need to be documented; this is not automatically a leak if the intended JIT contract is process-lifetime allocation.

**Required resolution:** document allocator lifetime, expose a JIT instance/runtime teardown model if bounded reclamation is required, and add repeated compile/run memory tests.

### FI-JIT-002 — JIT support is intentionally narrower than FIBC

**Evidence:** the explicit support predicate excludes unit constants, tensor operations, Python calls and Trace. These operations cause JIT ineligibility or compile failure and rely on the documented VM fallback path.

**Required resolution:** maintain the support predicate, translator match, stack/type simulation and CI matrix together. A newly added opcode is not JIT-supported until all four are updated and tested.

### FI-JIT-003 — JIT C interop has an explicitly partial ABI

**Evidence:** the lowering handles scalar int/float/bool/unit returns and a bounded argument set; unit arguments are rejected. FFI symbol resolution and dynamic loading are platform-gated. The allowlist is a trust gate, not a sandbox.

**Required resolution:** keep unsupported signatures explicit, test argument/return ABI on each supported platform, and do not widen the public FFI promise based on one host's successful build.

## 5. LLVM AOT-specific findings

### FI-LLVM-001 — LLVM AOT is a compile-time subset, not a VM fallback backend

**Evidence:** compile_object performs type/stack simulation and translation. Unsupported operations return AotError::UnsupportedOp; compile_executable does not substitute VM execution. Tensor and Python operations are not lowered in the audited translator.

**Required resolution:** keep unsupported operations as explicit build failures and maintain a generated or test-checked support matrix.

### FI-LLVM-002 — Native linking depends on an external C compiler and linker environment

**Evidence:** compile_executable reads CC (default cc), writes a temporary C runtime stub, links the generated object and requested C libraries, and adds rpaths for file-based libraries.

**Impact:** AOT reproducibility depends on the selected compiler/linker, platform toolchain, library resolution and environment. The build is not fully hermetic.

**Required resolution:** record toolchain identity in build metadata, make linker selection observable, and add reproducibility tests across supported targets.

### FI-LLVM-003 — Temporary build directory and cleanup need hardening review

**Severity:** P2 pending threat-model review.
**Evidence:** temporary paths are generated from the OS temp directory, process ID and an atomic counter. The compile path removes the directory on several paths, but a failure writing the runtime C stub returns before the common cleanup point.

**Required resolution:** use a securely created unique temporary directory with RAII cleanup on every exit path. Test concurrent builds and injected filesystem failures.

## 6. Shared architecture observations

- Both backends infer operation types from FIBC stack behavior rather than consuming a canonical typed IR.
- Both have stack-depth analysis and control-flow target checks; LLVM additionally performs iterative type simulation and validates stack-depth joins in the simulation path.
- Both use per-instruction type sets/maps to distinguish int/float, string/bytes and record operations.
- JIT has runtime helpers for string/byte operations and record storage; LLVM emits its own runtime C support and LLVM IR.
- JIT's native function and constant registries are process-global. Concurrency and lifetime guarantees should be explicit before embedding JIT in a long-lived multithreaded host.
- AOT's generated runtime and native linker behavior need target-specific tests, not only host-Linux tests.
- Neither backend implements the full VM feature set. Backend support is a capability subset, not a language-level semantic fork.

## 7. Required verification

Before claiming backend parity:
1. run all 85 JIT tests and all 35 LLVM AOT tests;
2. run the full workspace suite;
3. run the current 0.6.7 mutable-local CI example on VM/JIT/LLVM;
4. run shared VM/JIT/AOT differential tests for arithmetic, NaN, division failures, booleans, records, strings, bytes, control flow and FFI;
5. verify unsupported opcode behavior and actual VM fallback;
6. test supported targets and external toolchain versions;
7. inspect generated LLVM IR and native output for the division/NaN cases;
8. run repeated compile/run memory tests for JIT and filesystem-failure tests for AOT temp directories.

No test, compiler, linker or benchmark command was executed during this source audit.

## 8. Work packages

- **FI-BE-SEMANTICS-001:** unify NaN and integer/float division semantics across VM/JIT/LLVM.
- **FI-BE-TEST-002:** build a shared backend differential corpus and prove actual backend execution.
- **FI-JIT-LIFETIME-003:** document and test JIT constant/runtime allocation lifetime.
- **FI-LLVM-TEMP-004:** harden AOT temporary-directory creation and cleanup.
- **FI-BE-SUPPORT-005:** maintain an opcode support manifest tied to tests and documentation.

No package may expand opcode support until its semantic behavior is defined and the shared tests are green.
