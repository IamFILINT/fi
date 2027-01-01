# 07 — Verification, tests, and benchmarks

**Class:** normative engineering process  
**Status:** process foundation; feature chapters must supply concrete per-feature matrices.

## 1. Test hierarchy

Every feature uses the relevant levels:
1. unit tests for data structures and algorithms;
2. parser/semantic tests for accepted and rejected programs;
3. bytecode/IR serialization and malformed-input tests;
4. runtime tests for observable behavior and failures;
5. backend differential tests;
6. end-to-end CLI tests;
7. cross-platform tests where supported;
8. regression tests for every fixed defect.

A test must have an explicit expected result. "Does not crash" is insufficient for semantic features.

## 2. Required cases

For each language feature:
- ordinary valid case;
- ordinary invalid case;
- boundary values;
- nested and compositional cases;
- control-flow joins;
- recursion and cycles where applicable;
- interaction with effects and errors;
- interaction with existing agent/prompt/tool/tensor/record behavior;
- malformed source and malformed serialized input;
- diagnostic code and source-span checks;
- backend parity or explicit unsupported-backend checks.

## 3. Backend semantic oracle

Until an owner decision changes the role of the VM, the VM is Fi's current reference execution path.

For each program supported by multiple backends:
- compile and execute on VM;
- compile and execute on JIT;
- compile and execute on LLVM AOT;
- compare result, stdout, exit status and specified traces;
- test failure/trap behavior;
- record unsupported operations explicitly.

JIT fallback must be observable and tested. A test that silently falls back does not prove native JIT support. LLVM AOT must reject unsupported programs as documented; it must not secretly execute bytecode.

## 4. FIBC verification and compatibility

Before extending bytecode, specify:
- opcode numbering and version;
- operand widths and encoding;
- maximum lengths/counts;
- invalid enum/tag handling;
- function/slot/jump bounds;
- duplicate and trailing data behavior;
- compatibility policy;
- verifier location and trust boundary.

Malformed bytecode must fail deterministically without panic, out-of-bounds access or uncontrolled allocation.

## 5. Fuzzing and property tests

Candidate targets include lexer/parser, FIBC decoder, type unification, optimizer, VM arithmetic, record operations, extern marshalling, proof formats and future ownership/CFG passes.

Every fuzz target needs:
- bounded input size and execution budget;
- deterministic seed/replay;
- crash and timeout handling;
- minimization;
- regression corpus retention;
- a clear invariant or oracle.

Do not add fuzzing that cannot be run reliably in CI or locally.

## 6. Benchmark protocol

No performance claim without:
- exact commit SHA;
- hardware/OS;
- compiler/toolchain versions;
- build flags and target CPU;
- warmup and sample count;
- interleaved baseline/candidate runs;
- correctness checksum;
- median and dispersion (at minimum);
- allocation and memory measurements when relevant;
- full source/command and raw output.

Separate compile time, JIT compile time, execution time, startup time, binary size and memory. Never conflate them.

Fi's existing Fibonacci VM/JIT example is a smoke benchmark, not a representative language benchmark suite. Blood's benchmark framework is a methodology reference, not a directly comparable result.

## 7. Performance acceptance

A work package must define a baseline and threshold only when a meaningful measurement exists. Do not set arbitrary speed targets. Performance changes must not weaken correctness, safety, diagnostics or portability without an owner-approved trade-off.

## 8. CI contract

The existing Fi CI checks formatting, Clippy, workspace tests, release build, version, examples, FFI/Python gating, source tests, standalone and LLVM AOT paths, plus targeted behavior. New features must add tests to the appropriate CI layer, not merely to a local test module.

A package must record whether CI was actually run. Reading a workflow file is not evidence of a successful workflow run.
