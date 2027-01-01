# 01 — Repository baseline and comparative inventory

> **Class:** evidence register  
> **Status:** initial snapshot; must be refreshed before implementation packages are issued  
> **Inspection date:** 2027-01-01

## 1. Repositories and inspected refs

| Project | Repository | Ref inspected | Tree commit |
|---|---|---|---|
| Fi | `IamFILINT/fi` | `main` | `cb1d5e8d010918f84f51b16d7706d92bf71840c5` |
| Blood | `anomalyco/blood` | `dev` | `eb6172d8c61b88b8e3202e191e1686161c956d36` |

These are snapshot identifiers, not permanent branch guarantees. Re-check the default branch and commit before each work wave.

## 2. Fi: observed repository shape

Fi is a Rust Cargo workspace. The documented compiler pipeline is:

`source → lexer → parser → type checker → codegen → FIBC bytecode → VM / Cranelift JIT / LLVM AOT`.

The public documentation inspected identifies these workspace components:

| Crate | Documented responsibility |
|---|---|
| `fi-diagnostics` | diagnostic codes, rendering, explain catalogue |
| `fi-syntax` | spans and AST |
| `fi-lexer` | tokens |
| `fi-parser` | recursive-descent parser with recovery |
| `fi-typeck` | types, effects, tensor shapes |
| `fi-ir` | bytecode and binary codec |
| `fi-codegen` | AST-to-bytecode lowering |
| `fi-vm` | stack VM and host builtins |
| `fi-jit` | Cranelift JIT |
| `fi-llvm` | LLVM AOT |
| `fi-cli` | CLI, enforcement, standalone support |

This table is a documentation-level map. Before assigning implementation work, inspect current crate manifests, module trees, public APIs, tests, and call sites at the new baseline commit.

### 2.1 Existing language contract

The current `docs/spec.md` describes:
- expression-oriented blocks with brace-delimited syntax and semicolon-terminated statements;
- `int`, `float`, `bool`, `str`, `bytes`, `unit`, fixed-shape float tensors, and nominal records;
- functions and declared effects;
- conditionals, loops, calls, records, agent blocks;
- `ask`, `ask_as`, `ask_tool`, prompt/chain/tool declarations;
- validation statements, source-level tests, prompt optimization;
- stable lexical, parse, type, effect, tensor, test, enforcement and runtime diagnostics.

The README documents no implicit numeric conversion and no `null`. The VM is the broadest reference execution path. JIT support is partial and some paths are Unix-only. LLVM AOT supports a subset and does not silently run unsupported programs through the VM.

### 2.2 Existing AI and enforcement boundary

The current AI feature documentation explicitly says `ask`, `ask_as`, and `ask_tool` are deterministic local host stubs, not live provider calls. They must not be described as real model inference.

The enforcement documentation describes a local fail-closed validation workflow, proof artifacts, HMAC-backed approvals, suite binding, and a hash-chained audit ledger. It also explicitly warns that local enforcement is not an unbypassable sandbox or external authority boundary.

These behaviors are part of the current baseline and must be preserved unless a separate accepted decision changes them.

### 2.3 Fi documentation set located

The Fi tree contained 13 Markdown documentation/readme files in the inspected paths:
- root: `README.md`, `README.fa.md`, `README.ru.md`, `README.zh.md`, `README.ar.md`;
- docs: `ENFORCEMENT_PLAN.md`, `INTEROP.md`, `ROADMAP_NATIVE.md`, `SYNTAX_DRAFT.md`, `VERSIONING.md`, `VISION.md`, `ai-features.md`, `spec.md`.

This book's baseline is not a replacement for a source-level audit of all Rust modules and tests.

## 3. Blood: observed project shape

Blood is a separate systems-language project with a self-hosting compiler written in Blood, native and WebAssembly targets, a large standard library and first-party package collection, compiler tooling, and a detailed agent workflow.

The inspected Blood README explicitly labels Blood early pre-alpha and says backward compatibility is not promised before 1.0. Blood is therefore a valuable design and implementation reference, not a mature stable standard to copy uncritically.

### 3.1 Documented capability areas

The inspected docs describe:
- ownership and inferred view origins without user-written lifetime parameters;
- effect/service requirements and layer substitution;
- structured concurrency, cancellation, channels, mutexes, atomics;
- generics, traits, enums, pattern matching, closures and derive-based generation;
- native code generation, C ABI, WebAssembly, multiple target profiles;
- package manifests, locks, capability grants and toolchain pinning;
- compiler query/cache architecture;
- property testing, shrinking, model checking, differential tests and benchmarks;
- profiling, linting, rewriting, LSP/editor integration and release engineering.

Each capability requires source and test inspection before it can be called an implementation pattern suitable for Fi.

### 3.2 Blood architecture and workflow lessons

Blood's documentation repeatedly emphasizes canonical ownership of compiler subsystems, avoiding duplicate analyses and caches, explicit trust boundaries, measurement before optimization, bounded review loops, and testing the full affected area.

Its agent instructions require reading the skill and architecture invariants before editing, running focused tests during iteration, and running a finish gate. Fi should adopt the discipline where useful, but its own toolchain and code structure remain authoritative.

### 3.3 Blood documentation set located

The inspected tree contained **302 Markdown-family files across the entire Blood repository**. The core root/docs subset examined for this first pass contains 31 files, including:
- root: `README.md`, `AGENTS.md`, `CONTRIBUTING.md`;
- core docs: `docs/README.md`, `blood-defaults.md`, `compiler-workflow.md`, `invariants.md`, `releasing.md`, `style.md`, `targets.md`, `windows-bootstrap.md`;
- ownership spec: `docs/features/ownership-spec.md`;
- guide index and topic guides for language, ownership, effects, concurrency, bytes, packages, performance, resilience, HTTP, telemetry, testing, FFI, naming, style, traps, TUI, UI, and upgrading.

The tree also contains further documentation outside the selected root/docs Markdown paths (for example compiler, package, app, skill and benchmark READMEs). Those must be inventoried separately before declaring the Blood documentation audit exhaustive.

## 4. Important incompatibilities and design hazards

### 4.1 Syntax is not settled

Fi's current parser/spec use brace-based syntax. Fi's Vision and Syntax Draft propose indentation-based syntax and include unresolved questions. These documents do not constitute one consistent accepted syntax contract.

**Status:** owner decision required.  
**Rule:** no parser rewrite or syntax migration may begin from the draft alone.

### 4.2 Memory model is not implemented as a full systems model

Fi's current documented primitive/record language and FIBC backends do not establish a complete ownership/borrowing model. Blood's inferred-origin model is one possible reference, but it differs from Rust-style explicit lifetime parameters and has its own semantics and limitations.

**Status:** research and owner design required.  
**Rule:** do not add `&T`, `&mut T`, raw pointers, or a borrow checker by analogy alone.

### 4.3 Backend parity is incomplete

VM, JIT and LLVM AOT do not have identical feature coverage. A new language feature must specify:
- its canonical semantics;
- VM behavior;
- JIT lowering/support policy;
- LLVM lowering/support policy;
- explicit unsupported behavior;
- differential tests.

No backend may invent a different semantic rule.

### 4.4 Interop proposals exceed current implementation

Fi's interop documentation distinguishes a scalar C ABI prototype and Python worker bridge from proposed manifests, richer types, opaque handles, and other future work. A proposal must not be treated as implemented.

### 4.5 Blood's claims require qualification

Blood docs contain both shipped behavior and explicitly marked target work. Some features are early/pre-alpha or unaudited. Benchmark numbers are specific to Blood's own environment and cannot be compared to Fi without a controlled benchmark suite and matching correctness constraints.

## 5. Comparative study template

Every Blood feature selected for Fi must have a record:

| Field | Required content |
|---|---|
| Blood feature | Exact feature name and docs |
| Blood status | Shipped / partial / target / experimental |
| Blood implementation owner | Exact path and key symbols |
| Blood tests | Exact test paths and cases |
| Fi equivalent | Current files, APIs and tests |
| Semantic delta | Differences, not just naming |
| Candidate Fi design | At least one explicit design |
| Alternatives | At least one credible alternative |
| Risks | Soundness, complexity, portability, performance |
| Owner decision | Pending / accepted / rejected |
| Fi work packages | IDs after design acceptance |

## 6. Baseline refresh requirements

Before any code work:
1. Record current Fi default branch HEAD.
2. Record all active branches and identify protected/agent-owned work.
3. Inspect current CI status and relevant test commands.
4. Re-run repository tree inventory.
5. Revalidate every path and symbol cited by a work package.
6. Record exact baseline commit in the package.
7. Never target a branch that another agent is actively changing without coordination.

## 7. References

- Fi repository: https://github.com/IamFILINT/fi
- Blood repository: https://github.com/anomalyco/blood
- Fi current spec: `docs/spec.md`
- Fi current version map: `docs/VERSIONING.md`
- Fi vision draft: `docs/VISION.md`
- Blood architecture invariants: `docs/invariants.md`
- Blood ownership rules: `docs/features/ownership-spec.md`
- Blood compiler workflow: `docs/compiler-workflow.md`
