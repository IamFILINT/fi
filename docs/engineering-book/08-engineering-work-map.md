# 08 — Engineering work map

**Class:** planning and dependency map  
**Status:** proposed order; not a release promise.

This map orders specification and audit work. It does not authorize implementation of features whose design decisions remain open.

## 1. Workstreams

| ID | Workstream | Main outcome | Must precede |
|---|---|---|---|
| AUD-01 | Fi baseline deep audit | source/API/test/backend inventory | all code packages |
| AUD-02 | Blood systems audit | validated reference patterns and limits | design proposals |
| SPEC-01 | Syntax decision | accepted grammar and compatibility path | parser work |
| SPEC-02 | Type system decision | accepted type rules and inference limits | type checker expansion |
| SPEC-03 | IR decision | canonical CFG/IR/backend contract | compiler architecture work |
| SPEC-04 | Ownership decision | complete memory and borrow semantics | ownership implementation |
| SPEC-05 | Error/effect decision | failure/effect/capability semantics | runtime/FFI/concurrency |
| SPEC-06 | Runtime memory decision | allocation, drop, string/buffer and region rules | native memory work |
| SPEC-07 | Backend decision | target layout and support/fallback policy | backend expansion |
| SPEC-08 | Module/package decision | module graph and package resolution | ecosystem work |
| SPEC-09 | Concurrency decision | tasks, cancellation, sharing and failure | concurrency implementation |
| IMPL-01 | Compiler correctness | diagnostics, IR validation and deterministic behavior | systems feature waves |
| IMPL-02 | IR/CFG foundation | accepted canonical intermediate representation | ownership/prover |
| IMPL-03 | Ownership foundation | place/loan/dataflow implementation | safe native runtime |
| IMPL-04 | Type-system expansion | generics/enums/traits/patterns as accepted | language completeness |
| IMPL-05 | Runtime and backends | memory model and backend parity | portability |
| IMPL-06 | Standard library | tiered core library | ecosystem |
| IMPL-07 | Modules and packages | reproducible project builds | third-party ecosystem |
| IMPL-08 | Tooling | LSP/debugger/profiler/formatter | developer adoption |
| IMPL-09 | Concurrency | structured concurrency and sync | parallel workloads |
| IMPL-10 | Self-hosting | compiler built with Fi | bootstrap/release maturity |

## 2. Immediate audit packages

These are research-only and do not change compiler behavior:

- **AUD-FI-001:** inventory all Fi crates, public symbols, cross-crate dependencies and tests.
- **AUD-FI-002:** trace lexer → parser → AST → type checker → codegen with source spans and diagnostic ownership. **In progress:** source-level pass documented in [chapter 13](13-front-end-audit.md); parser non-progress defect and numeric-boundary issues are recorded. Full test and semantic-correspondence review remains open.
- **AUD-FI-003:** enumerate every FIBC opcode, encoding, decoder validation, VM semantics and test. **In progress:** codec and selected VM boundary review documented in [chapter 12](12-fibc-format-audit.md); verifier and full consumer coverage remain open.
- **AUD-FI-004:** build opcode-by-backend coverage matrix and identify silent JIT fallback cases.
- **AUD-FI-005:** audit CLI, enforcement, C ABI and Python bridge trust boundaries.
- **AUD-FI-006:** complete static VM source audit, record runtime semantic gaps and bytecode-verifier requirements. **Static pass complete:** see [chapter 15](15-vm-runtime-audit.md); test execution, fuzzing and dynamic backend comparisons remain open.
- **AUD-FI-007:** audit the Fi 0.6.7 mutable-local M4 slice across AST/parser/type checker/codegen/CI. **Static slice pass complete:** see [chapter 16](16-fi-067-mutable-locals.md); runtime verification remains open.
- **AUD-FI-008:** read the complete JIT and LLVM source files, compare opcode coverage and identify semantic drift. **Static source pass complete:** see [chapter 17](17-native-backend-audit.md); test execution and dynamic differential verification remain open.
- **AUD-FI-009:** audit codegen slot/arity boundaries, CLI backend selection, diagnostics, SHA/HMAC and enforcement trust boundaries. **Static source pass complete:** see [chapter 18](18-codegen-cli-enforcement-audit.md); tests and independent security verification remain open.
- **AUD-BLOOD-001:** inspect full compiler stage dependency graph and canonical owners.
- **AUD-BLOOD-002:** inspect ownership flow/plan/live/check algorithms and all relevant tests.
- **AUD-BLOOD-003:** inspect BIR/prover structural, domain and ownership verification.
- **AUD-BLOOD-004:** inspect codegen layout, ABI, LLVM/native/WASM lowering and targets.
- **AUD-BLOOD-005:** inspect query/store, package capability policy, runtime memory and concurrency.
- **AUD-BLOOD-006:** inspect tools, diagnostics, LSP, lint/rewrite and release/CI governance.

Each audit package must return path-level evidence and unknowns. These packages may run in parallel only where read-only.

## 3. Current milestone state (Fi 0.6.7)

The first M4 slice (mutable local bindings and simple identifier assignment) is implemented in 0.6.7. It is not a completion of the ownership workstream. References, raw pointers, move/borrow semantics, drop behavior and aliasing rules remain unimplemented and require an owner-approved semantics chapter. The VM audit also identified decisions required for float NaN ordering, integer overflow and boolean evaluation order before broad backend parity claims.

## 4. Design dependency graph

```text
Current baseline audit
       |
       +--> Syntax decision ----------------------> Parser/formatter
       |
       +--> Type system decision -----------------> Type checker
       |
       +--> IR decision --> CFG/typed IR ----------> Verifier
       |                         |                    |
       |                         +--> Ownership ------+
       |                         |                    |
       |                         +--> Optimization ---+
       |
       +--> Memory model --> Runtime/layout/drop --> VM/JIT/LLVM/WASM
       |
       +--> Effects/errors --> FFI/host/concurrency
       |
       +--> Module/package --> build graph/lockfile
       |
       +--> Standard library/tooling/self-hosting
```

The graph is conceptual. Exact dependencies must be refined in each accepted chapter.

## 5. Implementation wave gates

### Gate A — baseline truth
No undocumented assumption about current code, tests or backend support remains.

### Gate B — semantic decisions
All language-visible decisions are accepted and versioned.

### Gate C — architecture contract
IR, module owners, data structures, APIs and trust boundaries are fixed.

### Gate D — implementation packages
Each package has algorithm, exact files, test matrix, resource budget and stop conditions.

### Gate E — parallel implementation
File ownership is disjoint; shared interfaces are already merged.

### Gate F — integration
Focused tests, full relevant tests, lint/format, differential tests and scope review pass.

### Gate G — release
Compatibility, migration, docs, changelog, target matrix and release notes are complete.

## 6. Do not start these yet

Until their respective decisions are accepted, agents must not:
- replace brace syntax with indentation syntax;
- add raw pointers or borrow syntax;
- add generics/traits/enums by copying Blood syntax;
- replace FIBC or introduce a second IR;
- add an ownership checker;
- change the VM/JIT fallback policy;
- implement real model providers inside core language/runtime;
- introduce package manager or self-hosting architecture;
- claim full backend parity or production-grade memory safety.
