# 03 — Fi implementation anatomy

**Class:** architecture description and constraints  
**Status:** current-state baseline  
**Baseline:** `IamFILINT/fi@9b787ff916860bdec5c8cbe72953e9c98e69adc1` (0.6.7)

## 1. Workspace and dependency direction

Fi is a Rust Cargo workspace, edition 2021, minimum Rust 1.75. Workspace crates are versioned 0.6.7. The documented dependency direction is approximately:

```text
fi-diagnostics
    ↑
fi-syntax ← fi-lexer
    ↑         ↑
fi-parser ────┘
    ↑
fi-typeck
    ↑
fi-codegen → fi-ir
    ↑          ↑
fi-vm ─────────┘
fi-jit ────────┘
fi-llvm ───────┘
fi-cli (orchestrates all)
```

The exact Cargo manifests are authoritative. The CLI depends on every major crate. JIT and LLVM both consume FIBC IR. The VM consumes FIBC and diagnostics. Codegen consumes syntax and IR.

## 2. Front end

### 2.1 `fi-lexer`

The lexer defines `TokenKind`, `Token`, and a byte-position lexer. It recognizes ASCII identifiers and keywords, numbers, strings, bytes, comments, punctuation and operators. It emits `DiagnosticBag` rather than aborting at the first lexical error.

Current implementation detail: token spans use byte offsets. Lexical identifier recognition is ASCII-only.

### 2.2 `fi-syntax`

The AST is a set of Rust structs/enums: Program, Function, RecordDecl, PromptDecl, ToolDecl, ExternBlock, OptimizeDecl, TestDecl, Block, Stmt, Expr, TypeRef, TypeKind and Effect.

Program owns separate vectors for declaration categories. This representation is the shared parser/typechecker/codegen contract. Changing it affects multiple crates. In 0.6.7, Stmt::Let carries a mutable flag and Stmt::Assign represents simple identifier assignment.

### 2.3 `fi-parser`

The parser is recursive descent over a token vector. It parses top-level declarations and nested expressions/blocks, tracks test context, emits stable parse diagnostics and recovers at top-level boundaries. It is not an indentation parser.

### 2.4 `fi-typeck`

The checker collects record declarations and function/tool signatures, checks prompts/functions/tools/tests/optimizations, tracks declared and used effects, and uses internal type variables/substitution for inference in selected contexts. It is currently a large single crate source module.

Do not infer that this is a complete Hindley–Milner or Rust-like type system. Its actual types and rules are limited to the current language.

## 3. IR and lowering

### 3.1 FIBC

`fi-ir` defines:
- runtime `Value` variants for int, float, bool, str, bytes, unit, tensor and record;
- stack-machine `Op` variants;
- function name, slot count and instruction vector;
- a binary codec with magic `FIBC` and `FORMAT_VERSION = 3`.

The codec sorts function names when encoding. Decode validates magic, version, duplicate function names, truncation and trailing bytes. The bytecode is a flat instruction stream with explicit jump targets and function calls.

### 3.2 Code generation

`fi-codegen` lowers AST to stack bytecode. It manages lexical slot scopes, emits instructions, patches jump targets, creates synthetic test/tool function names, expands prompt calls by substituting expressions, and lowers mutable-local assignment to the existing Store opcode. This is not a typed SSA IR and does not currently model ownership, borrow regions, drop elaboration or generic monomorphization.

## 4. Execution paths

### 4.1 VM

`fi-vm` interprets FIBC and owns current runtime behavior. It also hosts deterministic agent stubs, tracing, Python worker calls and C extern invocation. It is the broadest reference path.

### 4.2 Cranelift JIT

`fi-jit` compiles a subset of bytecode to machine code. Current docs state automatic VM fallback for unsupported operations or JIT compilation failures. Some string/bytes and extern behavior is platform-dependent (notably Unix paths). Fallback must be explicit in tests and diagnostics; it must not conceal a semantic mismatch.

### 4.3 LLVM AOT

`fi-llvm` compiles a supported FIBC subset to LLVM IR/object code and links a native executable. Unsupported programs fail to build rather than silently executing on the VM. It is a partial backend, not full language parity.

### 4.4 Standalone

`fi build --standalone` embeds an FIBC payload in the Fi executable. It packages the VM execution path; it is not a fourth native code generator.

## 5. CLI and enforcement

`fi-cli` owns command parsing/orchestration and exposes check, test, run, exec, build, disassembly, explain, optimize and enforce flows. Enforcement implementation is in a separate source module but shares the CLI crate.

Enforcement currently writes problem/proof artifacts, validates source/toolchain/test hashes, supports HMAC approvals and previous keys, trusted mode, and a hash-chained local audit history. It is a local fail-closed workflow, not an unbypassable sandbox or remote authority boundary.

## 6. Current structural risks to measure

These are audit observations and questions, not automatically defects:

1. **Large central modules:** typeck (~79.5 KB), VM (~99.7 KB), JIT (~133.4 KB), LLVM (~124.4 KB), CLI (~57.9 KB), enforcement (~43.8 KB), codegen (~29.3 KB). Measure change coupling and review cost before splitting.
2. **Stack bytecode as shared contract:** all backends depend on one evolving opcode model. Define compatibility, verification and backend support rules before adding many systems features.
3. **Backend divergence:** semantics are distributed among VM/JIT/LLVM. Differential testing must be systematic.
4. **Type checking and codegen share AST:** future typed lowering may require a checked intermediate representation, but that is a design decision, not an automatic refactor.
5. **Host operations inside VM:** deterministic AI stubs, FFI and Python bridge need explicit capability and effect boundaries.
6. **No complete ownership model:** current records and heap-backed values do not constitute a Rust/Blood-style static ownership system.
7. **No package/module system in current parser:** future project structure and dependency semantics remain open.

## 7. CI contract observed

The Fi CI workflow runs:
- `cargo fmt --all -- --check`;
- `cargo clippy --workspace --all-targets -- -D warnings`;
- `cargo test --workspace`;
- `cargo build --workspace --release`;
- version check;
- example execution;
- typed tool trace checks;
- C ABI and Python bridge positive/negative/allowlist tests;
- source-level tests;
- standalone build/run;
- LLVM AOT build/run and targeted record/extern cases;
- further JIT/VM equivalence and enforcement checks in the workflow.

This is a description of CI configuration, not a claim that CI was executed during this audit.

## 8. Mandatory pre-change inspection

Before changing a crate:
1. read its Cargo manifest and full source;
2. map every public type/function and callers;
3. read tests in that crate and cross-crate e2e tests;
4. trace all consumers of affected AST/IR/opcode types;
5. identify backend support and fallback behavior;
6. inspect diagnostic catalog and versioning;
7. state allowed files and compatibility impact in the package.

No implementation package may assume this chapter is a substitute for line-level review of the target code.
