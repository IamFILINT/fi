# 03 — Fi compiler architecture: current state and constraints

> **Class:** architecture description and implementation constraints  
> **Status:** current-state baseline; target architecture not yet approved  
> **Baseline:** Fi `main`, tree commit `cb1d5e8d010918f84f51b16d7706d92bf71840c5`

This chapter describes the architecture documented by the current Fi repository. It does not approve a future replacement architecture.

## 1. Current pipeline

The documented path is:

```text
source (.fi)
    |
    v
lexer
    |
    v
parser
    |
    v
type checker
    |
    v
code generator
    |
    v
FIBC bytecode
    |------------------|------------------|
    v                  v                  v
fi-vm              fi-jit             fi-llvm
reference VM       Cranelift JIT      LLVM AOT
```

The VM is documented as the reference backend with the broadest feature coverage. Cranelift JIT compiles a supported subset and may fall back to VM for unsupported operations or JIT compilation failures. LLVM AOT compiles its supported subset and rejects unsupported programs rather than silently switching execution models.

## 2. Current crate responsibilities

| Crate | Current documented responsibility | Architectural boundary to preserve |
|---|---|---|
| `fi-lexer` | Source text to tokens | Must not perform semantic type checking |
| `fi-parser` | Tokens to AST; recursive descent and recovery | Must not duplicate lexer rules |
| `fi-syntax` | AST and source spans | Shared syntax representation |
| `fi-typeck` | Types, effects, tensor shapes | Canonical static semantic authority |
| `fi-codegen` | AST to bytecode | Must consume checked program representation |
| `fi-ir` | FIBC instruction model and binary codec | Canonical bytecode contract |
| `fi-vm` | Bytecode interpreter and host builtins | Reference execution semantics |
| `fi-jit` | Cranelift compilation | Must preserve VM semantics for supported subset |
| `fi-llvm` | LLVM AOT compilation | Must preserve VM semantics for supported subset |
| `fi-diagnostics` | Stable diagnostic catalogue and rendering | Central diagnostic identity |
| `fi-cli` | User-facing commands and orchestration | Must not fork compiler semantics |

These are documented roles, not a complete internal call graph. Before implementation, inspect the exact source modules, visibility, public types, and test owners at the package baseline.

## 3. FIBC and backend contract

The current version map documents FIBC magic `FIBC` and format version 3. The format contains a function table and a flat stack-machine instruction stream.

A backend package MUST identify:
- which FIBC opcodes it accepts;
- how each opcode maps to its target representation;
- how runtime errors are represented;
- how calls and returns preserve Fi behavior;
- how strings, bytes, records and aggregates are represented;
- what happens for unsupported operations;
- whether fallback is permitted and under which explicit conditions.

A backend MUST NOT silently reinterpret a language feature. The canonical semantic contract belongs to the language specification and reference runtime behavior, not to backend-specific implementation convenience.

Any FIBC format change requires a versioning decision and tests for valid, invalid, truncated, unsupported-version, duplicate-function, and trailing-byte inputs.

## 4. Current backend asymmetry

The repository documentation identifies:
- VM as broadest current feature path;
- Cranelift JIT as a partial native fast path, with some Unix-only functionality and automatic VM fallback;
- LLVM AOT as a partial ahead-of-time path, with unsupported programs rejected.

Therefore, feature completion cannot be measured by "works on VM" alone. Each feature's chapter must define backend support state and tests.

## 5. Architectural invariants for future work

Until replaced by accepted decisions:

1. There is one canonical lexer, parser, AST, type checker, diagnostic catalogue and FIBC definition.
2. No second parser or semantic checker may be introduced to serve one backend.
3. Backends consume a documented checked/lowered representation; they do not invent type rules.
4. The VM remains the reference for current behavior until an owner decision changes this.
5. Unsupported backend behavior is explicit and testable.
6. No backend claims parity without a feature-by-feature parity ledger and differential tests.
7. Existing agent/prompt/tool/tensor/enforcement functionality remains protected.
8. Public syntax changes require owner approval and migration/version analysis.

## 6. Architecture questions not yet decided

The following are open design topics, not implementation instructions:

- Whether FIBC remains a long-term central IR or becomes a VM-specific artifact.
- Whether Fi introduces a typed SSA IR before backend lowering.
- Whether Cranelift and LLVM share one target-independent lowering layer.
- Whether the VM remains a permanent reference interpreter or a development/testing backend.
- How ownership, regions, borrow checking and drop elaboration enter the pipeline.
- Whether effect checking remains in the existing type checker or becomes a separate pass.
- How generics and monomorphization are represented.
- How compile-time evaluation and derive/code generation are modeled.
- How incremental compilation and query invalidation should work.

Each question requires a dedicated decision record before implementation.

## 7. Required next architecture study

A research package must produce:
- current crate dependency graph;
- public and internal API map;
- AST and typed-AST inventory;
- FIBC opcode inventory and version history;
- VM opcode semantics;
- JIT and LLVM opcode coverage;
- diagnostic ownership map;
- test coverage map;
- compile-time and runtime data-flow diagrams;
- concrete hotspots and duplication risks.

No target architecture should be approved before this study is reviewed.
