# 05 — Fi/Blood comparative gap analysis

**Class:** research and design queue  
**Status:** analysis; no future Fi semantic choice is accepted by this chapter.

## 1. Product identity

Fi 0.6.7 begins the M4 ownership roadmap with mutable local bindings and simple assignment. This is a small language feature, not an ownership or memory-safety system. Chapter 16 contains the source-level audit.

Fi 0.6.7 is a compact experimental language with a VM-centered execution model, deterministic agent/prompt/tool operations, tensor support, typed effects, source tests and enforcement. Blood is a broad general-purpose systems language with a self-hosting compiler, ownership, services, concurrency, native/WASM targets, packages and extensive tooling.

The target is not to clone Blood's codebase. The target is to decide which systems-language capabilities Fi needs, then design them consistently with Fi's identity and preserve the existing agent/enforcement work.

## 2. Capability matrix

| Capability | Fi 0.6.7 evidence | Blood evidence | Fi status |
|---|---|---|---|
| Lexer/parser/AST | present, Rust crates | canonical self-hosted syntax subsystem | implemented, small surface |
| Static typing | primitives, records, tensors, effects, selected inference | generics, traits, richer type checking | partial |
| Ownership/borrowing | mutable local bindings only (0.6.7); no references/borrow checker | inferred-origin place/loan analysis | first binding-mutability slice implemented; ownership/borrowing not implemented |
| CFG | no canonical semantic CFG documented | explicit CFG used by own/lower | not implemented as equivalent subsystem |
| Typed SSA/BIR | FIBC stack bytecode | typed BIR with CFG/SSA/proof metadata | not implemented |
| Proof verification | no general IR prover | layered structural/domain/ownership verifier | not implemented |
| Effects | flat named effects | services/layers and failure rows | implemented but different model |
| Error model | diagnostics and runtime failures; no public Result type | typed failures, propagation, try/catch | partial/different |
| Generics/traits | not in current public spec | extensive generics/traits | not implemented |
| Enums/pattern matching | not in current public spec | enums and patterns | not implemented |
| Closures | no general closure surface | closures with capture restrictions | not implemented |
| Concurrency | no language task model | structured concurrency and synchronization | not implemented |
| Runtime memory model | Rust-hosted VM values and native backend allocations | no GC, ownership, linear types, arenas, shared primitives | partial/prototype |
| VM | FIBC stack VM | BIR VM for compile-time/test execution | implemented, different role |
| JIT | Cranelift subset, fallback | native code generation paths | partial |
| LLVM AOT | subset, no silent fallback | extensive LLVM lowering | partial |
| Native backend | LLVM AOT subset | LLVM + assembly/dev backends | partial |
| WASM | not documented as current supported backend | wasm32 targets and tests | not implemented |
| C FFI | scalar prototype, Unix runtime loader | rich C ABI and capability policy | prototype |
| Python bridge | subprocess prototype | no equivalent central feature evidenced in selected docs | prototype/differentiator |
| Package manager | no current parser/manifest contract | package/workspace/lock/capability system | not implemented |
| LSP/tooling | CLI diagnostics only | LSP, lint, rewrite, profiler, package tools | not implemented |
| Incremental compilation | not documented | tracked query/store/cache architecture | not implemented |
| Property/model testing | source-level tests, CI | property testing, shrinking, model checking | partial |
| Enforcement | local fail-closed proof workflow and audit ledger | compile-time verifier + repo policy; different scope | Fi-specific prototype |

## 3. Priority principle

A capability is not high priority merely because Blood has it. Rank by:
- contribution to Fi's systems-language goals;
- semantic dependency order;
- safety/correctness impact;
- ability to preserve existing Fi features;
- implementation and maintenance cost;
- portability and backend cost;
- ability to validate objectively.

## 4. Proposed research order

1. **Compiler correctness foundation:** diagnostics, checked program representation, bytecode validation, deterministic semantics and backend differential tests.
2. **Intermediate representation:** determine whether FIBC remains the execution IR and whether Fi needs a typed CFG/SSA layer.
3. **Memory and ownership model:** design from first principles using Blood and Rust as references; do not implement syntax before semantics.
4. **Type-system expansion:** generics, enums, pattern matching, traits, closures and error types, in dependency order chosen by owner.
5. **Runtime and native lowering:** memory layout, allocation, drop, FFI, VM/JIT/LLVM parity.
6. **Concurrency:** only after ownership, cancellation, failure and runtime scheduling contracts are accepted.
7. **Ecosystem and tooling:** modules, package manager, LSP, debugger, profiler, target support.
8. **Self-hosting:** only after the language, standard library, build and bootstrap contracts are stable enough.

This is a research sequence, not an approved release schedule.

## 5. Architecture questions for owner decisions

### D-001 — Language syntax
Current parser is brace/semicolon-based. Vision/Syntax Draft include indentation-oriented syntax and unimplemented forms. Decide whether current syntax is retained, incrementally extended, or intentionally replaced. Must include migration and compatibility.

### D-002 — Ownership model
Candidates include explicit borrow syntax, inferred-origin views, or a hybrid. Decide the user-facing rules, not just checker algorithm. Must cover place projections, call modes, last-use, escapes, fields, containers, closures, concurrency, FFI and drop.

### D-003 — Canonical intermediate representation
Decide whether to evolve FIBC, add typed CFG/SSA before it, or use separate canonical IRs for VM and native backends. Define ownership and verification boundary.

### D-004 — Error semantics
Decide whether Fi gains typed `Result`/failure rows, exceptions, explicit error unions, or another model. Define interaction with effects, FFI, async/concurrency and tests.

### D-005 — Effects and capabilities
Decide whether flat effects remain, are extended, or evolve toward service/layer substitution. Define compile-time authority and runtime capability enforcement separately.

### D-006 — Generics and nominal types
Decide generic syntax, type inference limits, monomorphization/dictionary strategy, traits/interfaces, enum/pattern semantics and coherence rules.

### D-007 — Runtime memory
Decide allocator ownership, string/buffer layout, copy/move/drop semantics, arenas, shared values, linear resources and panic/trap behavior.

### D-008 — Backend architecture
Decide reference semantics, backend lowering contract, support matrix, fallback policy, target layout ownership and ABI model.

### D-009 — Modules and packages
Decide module graph, visibility, package manifest, lock format, dependency resolution, build reproducibility and capability grants.

### D-010 — Concurrency
Decide task model, structured scope, cancellation, error propagation, synchronization, Send/Share constraints and deterministic testing.

### D-011 — Agent subsystem
Decide whether agent/prompt/tool operations remain core syntax, how real provider adapters are represented, and how deterministic tests coexist with live hosts. Preserve the current stub semantics until changed explicitly.

## 6. Blood-specific ideas worth studying

- place-sensitive loan analysis rather than name-only borrow tracking;
- callee mutation/origin summaries;
- explicit CFG markers for scope/region ends;
- typed BIR with a single verifier;
- verifier-minted capability tokens for trusted codegen;
- centralized target layout and ABI;
- one canonical query/cache owner;
- deterministic property tests with replayable counterexamples;
- explicit capability grants for dependencies;
- measurable finish gates and agent evaluation.

Each item requires a Fi design record before implementation.
