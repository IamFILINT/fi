# Fi Master Roadmap
## Systems language, compiler, runtime, ecosystem, and multi-agent execution plan

> Status: initial master plan — 2027-01-01  
> Current Fi baseline recorded in repository docs: 0.6.6  
> Fi repository: https://github.com/IamFILINT/fi  
> Blood reference: https://github.com/anomalyco/blood  
> This document is a planning and orchestration contract. Planned work is not implemented work.

---

# 1. Mission

Fi is intended to become a serious native systems programming language. Its long-term ambition is to compete with Rust and C++ in safety, performance, expressiveness, interoperability, tooling, and the ability to build real software.

Blood is a reference project because it demonstrates a broad systems-language effort: a self-hosted compiler, native and WebAssembly targets, compile-time ownership analysis, effects and service substitution, structured concurrency, a standard library, package ecosystem, developer tools, verification tools, and a disciplined repository workflow.

Fi must reach comparable capability where that capability serves Fi's goals. It must not mechanically copy Blood's syntax, semantics, architecture, or implementation decisions. Every adopted capability needs a Fi-specific design, implementation plan, tests, documentation, and measurable acceptance criteria.

The objective is not a large checklist. The objective is one coherent language whose features work together.

## 1.1 Primary identity

Fi is a systems programming language first.

Primary requirements:

1. Predictable native performance.
2. Memory safety by default.
3. Explicit resource and effect behavior.
4. Strong static typing.
5. High-quality diagnostics.
6. Practical native interoperability.
7. Useful tooling and package distribution.
8. A compiler architecture that can evolve without repeated rewrites.

Agent-oriented capabilities remain a differentiator, but are secondary to the systems-language identity. Existing agent, prompt, chain, typed-tool, tensor, and enforcement functionality must be preserved while the core language matures.

## 1.2 Initial non-goals

Do not make these prerequisites for a credible first stable release:

- Full C++ source or ABI compatibility.
- Reimplementing every operating-system facility.
- A huge GUI framework inside the compiler.
- Built-in live LLM-provider access.
- A custom linker or assembler when mature toolchains suffice.
- A new keyword for every library abstraction.
- A central package registry before package identity and lockfiles are stable.

## 1.3 Non-negotiable engineering principles

- Evidence over claims: code and tests determine implementation status.
- One semantic definition: VM, JIT, and AOT must not invent different language rules.
- No silent fallback surprises.
- No duplicate parser, type checker, runtime, cache, or alternate subsystem to bypass an architectural gap.
- No unbounded tasks or endless retries.
- No destructive cleanup without proof and approval.
- No benchmark claim without reproducible measurements and correctness parity.
- No premature breadth: a small reliable core beats many shallow stubs.
- Security boundaries must be explicit.
- Every milestone leaves the default branch buildable and testable.
- Owner decisions remain owner decisions; agents may recommend but may not silently settle open design questions.

## 1.4 Status vocabulary

Use these labels consistently:

- **Implemented:** behavior exists in code, is tested, and belongs to the current public contract.
- **Partial:** some operations or targets work, but coverage is incomplete.
- **Prototype:** experimental implementation exists but is not a stable contract.
- **Planned:** not implemented.
- **Research:** alternatives are being evaluated; no implementation commitment.
- **Blocked:** a named dependency or owner decision is missing.
- **Deprecated:** still exists but has an explicit removal/migration plan.

Never turn Planned, Prototype, or Research into Implemented because a README describes an aspiration.

---

# 2. Source-of-truth hierarchy

When documents disagree, use this hierarchy:

1. Executable behavior and tests on the target commit.
2. docs/spec.md for current language semantics.
3. docs/VERSIONING.md for public contract and release mapping.
4. docs/ENFORCEMENT_PLAN.md for enforcement behavior.
5. docs/VISION.md for long-term direction and owner decisions.
6. docs/ROADMAP_NATIVE.md for native backend status.
7. This document for cross-subsystem sequencing and orchestration.
8. README and informal descriptions.

This master roadmap does not silently rewrite the current language specification. A proposal that changes semantics must have a decision record and owner approval before implementation.

---

# 3. Baseline audit: Fi

The current workspace is a Rust Cargo workspace. The checked Cargo manifest lists:

- fi-diagnostics
- fi-syntax
- fi-lexer
- fi-parser
- fi-typeck
- fi-ir
- fi-codegen
- fi-vm
- fi-jit
- fi-llvm
- fi-cli

The checked workspace version is 0.6.6, edition 2021, with Rust 1.75 declared as the minimum. The JIT uses Cranelift. LLVM AOT uses Inkwell configured for LLVM 14.

The existence of these crates does not prove production readiness. Each subsystem must be audited independently.

## 3.1 Current execution architecture

The documented current architecture is:

    Fi source
       |
    Lexer -> Parser -> Type checker -> Code generation
                                         |
                                         v
                                     FIBC bytecode
                                         |
                      +------------------+------------------+
                      |                  |                  |
                      v                  v                  v
                     VM            Cranelift JIT         LLVM AOT

Current documented facts:

- The VM is the default reference path and has the broadest feature coverage.
- Cranelift JIT compiles a supported subset and can fall back to the VM when unsupported operations or JIT compilation errors occur.
- LLVM AOT compiles its supported subset ahead of time. Unsupported programs fail to build; they do not transparently execute through the VM.
- Standalone executables embed FIBC bytecode and execute it through the VM. They are not an independent native machine-code backend.
- Agent/prompt operations and tensor execution are not part of the documented full LLVM AOT slice.
- Backend feature parity is incomplete and must be a first-class roadmap item.

Do not describe the three backends as feature-equivalent.

## 3.2 Current Fi feature families

### Core language

The current public documentation describes functions, typed parameters, int, float, bool, str, bytes, unit, nominal records, nested record fields, arithmetic, comparisons, boolean operators, calls, conditionals, loops, blocks, explicit effects, no implicit numeric conversions, no null type, machine-readable diagnostics, and expression-oriented blocks.

### Agent-oriented features

Current documented features include agent scopes, deterministic host implementations of ask/ask_as/ask_tool, typed record schemas, choice/token/stop/regex-subset/decoder constraints, prompt declarations, chain blocks, typed tool declarations, event emission, traces, source-level tests, and prompt candidate optimization driven by local tests.

Important: current ask, ask_as, and ask_tool implementations are deterministic host stubs. They do not contact an external LLM provider. Never claim live inference.

### Enforcement and validation

Fi documents a fail-closed fi enforce workflow, problem/proof artifacts, regression-test evidence, hidden CI approval, keyed verification, and audit behavior. These capabilities must not be broken by systems-language work.

### Native execution and interoperability

Fi documents a Cranelift JIT subset, an LLVM AOT subset, standalone bytecode executables, a C ABI prototype with capability/allowlist gating, and a Python bridge prototype.

### CI baseline

The current CI workflow includes formatting, Clippy with warnings denied, workspace tests, release build, CLI/version checks, end-to-end examples, prompt and typed-tool workflows, C FFI checks, Python bridge checks, source tests, standalone executable checks, LLVM AOT checks, records, example checks, and enforcement tests.

Preserve these gates. Add new gates incrementally; do not replace meaningful tests with weaker smoke tests.

---

# 4. Blood reference audit

Reference repository: https://github.com/anomalyco/blood

The checked Blood README explicitly labels Blood early pre-alpha and warns that backward compatibility is not guaranteed before 1.0. Blood is a broad and technically ambitious reference, not a finished stable language whose every decision should be copied.

The checked compiler README states that the compiler is written in Blood. Its compiler map identifies:

- Front end: syntax, ingest, resolve, rewrite.
- Types and compile-time work: check, derive, eval, comptime.
- Ownership, CFG and BIR verification: cfg, own, prove, bir, ir.
- Code generation and linking: codegen, emit, llvm, asm, link, native development backends.
- Store, query engine and serialization.
- Driver, diagnostics, printing, lint, find, LSP, and runner.

This is a self-hosted compiler with substantial internal tooling.

## 4.1 Blood capability inventory

| Area | Blood reference capability | Fi implication |
|---|---|---|
| Compiler | Self-hosted compiler written in Blood | Long-term self-hosting track |
| Native code | Native compilation and linking | Expand and harden AOT |
| WebAssembly | WebAssembly target and freestanding benchmark work | Define target and runtime strategy |
| Ownership | Compile-time ownership, no GC, no user lifetime parameters | Design and prove a Fi memory model |
| Effects | needs, fails, services and provide | Study effect/capability design |
| Types | Structs, enums, generics, traits, matching, closures | Expand Fi type system coherently |
| Compile-time | Derives and compile-time evaluation | Research staged metaprogramming |
| Concurrency | Structured tasks, race/all, scopes, cancellation | Build after ownership semantics |
| Testing | Unit tests, property tests, shrinking | Add property testing and regression corpus |
| Verification | Model checking and simulation | Add verification tools/libraries |
| Standard library | Broad systems, text, math, data and utility APIs | Build a layered library |
| Packages | Manifests, workspaces, lockfiles, package commands/catalog | Reproducible package workflow |
| Networking | HTTP, WebSocket, gRPC, QUIC packages | Prioritize useful networking |
| Databases | SQLite, PostgreSQL, Redis, SQL abstraction | Add after runtime and FFI foundations |
| Cryptography | Crypto/TLS abstractions and provider packages | Security review required |
| UI | Native UI, terminal UI, web host packages | Optional later ecosystem track |
| Tooling | CLI, LSP, lint, profiling, benchmarking, editor support | Professional developer experience |
| Benchmarks | Registry, parity checks, JSON reports, baselines | Reproducible Fi benchmarks |
| Verification tooling | Differential fuzzing, conformance, mutation and security tools | Continuous correctness stream |

## 4.2 Blood ownership model

Blood's documented model has one owner, shared read views, exclusive mutable access, move semantics, inferred view origins, last-use loan tracking, field-sensitive access, linear types, and no user-written lifetime parameters.

Fi should research at least three options:

1. Rust-like explicit lifetime parameters.
2. Inferred region/origin analysis with no user lifetime syntax.
3. Hybrid model: explicit ownership and borrowing in signatures, inferred local regions, explicit escape annotations only when needed.

Evaluate soundness, implementation complexity, diagnostics, compile time, FFI compatibility, agent readability, and systems-language usability. Do not choose based on aesthetics.

## 4.3 Blood effects and service model

Blood documents needs for required services/capabilities, fails for declared failure types, provide for service wiring, service interfaces, interchangeable layers, and test-time replacement.

Fi already has explicit effects, but its exact semantics are not equivalent. Research whether Fi should evolve toward capability rows, typed failure rows, service interfaces, or a smaller model. Do not copy syntax without defining semantics.

## 4.4 Blood concurrency

Blood documents structured concurrency, scoped tasks, cancellation, race/all semantics, bounded parallel work, channels, synchronization primitives, and deterministic task services for tests.

Fi must define ownership transfer, borrow restrictions across tasks, cancellation safety, resource cleanup, failure propagation, deadlock/blocking semantics, deterministic tests, and WebAssembly behavior before adding async syntax.

## 4.5 Blood ecosystem

The checked package catalog contains 139 first-party entries across data formats, compression, databases, networking, cryptography, text, collections, math, UI, terminal, monitoring, and other areas.

This is a long-term reference, not an immediate task list. Fi should prioritize stable foundational packages and capability tiers.

## 4.6 Benchmark evidence

Blood's benchmark documentation describes a registry, unified runner, active/planned suite states, correctness parity, JSON reports, repeated runs, baseline comparisons, and regression gates.

The checked WASM benchmark README explicitly says speed figures are omitted until remeasured. Do not claim a Blood-versus-Fi speed winner using missing or stale measurements.

---

# 5. Strategic architecture

Fi should evolve from its current bytecode-centered prototype into a compiler with a clearly defined semantic core and multiple execution backends.

The VM can remain the reference implementation during development. It must not become a permanent excuse for native backends to support only a small subset.

## 5.1 Target architecture

    Fi source
       |
    Lexer / Parser
       |
    AST and source spans
       |
    Name and module resolution
       |
    Type and effect checking
       |
    Ownership and borrow analysis
       |
    Typed and verified IR
       |
    Mid-level optimization
       |
    Backend-independent ABI
       |
       +-----------+------------+
       |           |            |
      LLVM      Cranelift       VM
       |           |            |
    Native AOT   Native JIT   Reference runtime
       |
    Linker / runtime support
       |
    Executable / library / WASM

This is a target architecture, not a description of the complete current implementation.

## 5.2 Architecture invariants

- The front end owns source semantics.
- Type and ownership checking are not reimplemented inside backends.
- IR expresses accepted language constructs or rejects unsupported lowering with stable diagnostics.
- Backend lowering must not silently alter observable semantics.
- Runtime layout and calling convention are specified.
- FFI checks apply consistently to VM, JIT, and AOT.
- Every backend has an explicit feature support matrix.
- Differential tests compare outputs, errors, exit codes, and relevant traces.
- Unsupported features fail clearly unless a documented fallback is explicitly enabled.
- Debug information and source spans survive lowering.

---

# 6. Language surface and syntax direction

Fi's current public syntax is brace-based and semicolon-oriented. docs/VISION.md proposes indentation-based syntax. This is potentially a breaking redesign.

Do not let an implementation agent silently migrate the parser to indentation syntax.

The language owner must decide whether to:

- Keep current syntax and improve it.
- Introduce a new syntax in a versioned edition.
- Support a temporary migration tool.
- Make a clean pre-1.0 breaking change.

Until a decision is made, preserve the current parser and public syntax. Research alternatives in parallel without changing the default grammar.

## 6.1 Design requirements

- Readable declarations.
- Explicit types where inference would be surprising.
- No implicit numeric conversions.
- No null in safe code.
- Explicit mutability.
- Explicit unsafe boundaries.
- Predictable control flow.
- Exhaustive enum handling.
- Useful generic constraints.
- Clear module and visibility rules.
- Stable diagnostics and source locations.
- No feature without a compelling systems-language use case.

## 6.2 Core language capabilities to evaluate

- Sized integer and floating-point types.
- Tuples and arrays.
- Slices and views.
- Structs/records and enums.
- Generic functions and types.
- Traits/interfaces and implementations.
- Associated types and constants where justified.
- Pattern matching and exhaustiveness.
- Closures and capture rules.
- Iterators and loop desugaring.
- Modules and imports.
- Constants and compile-time evaluation.
- Attributes and derive/code generation.
- Error and result types.
- Explicit unsafe blocks and unsafe operations.
- Function pointers and callable traits.
- Variadic and ABI support only where justified.

Every feature needs grammar, typing rules, runtime/ABI representation, diagnostics, tests, docs, and backend status.

---

# 7. Memory model and safety

## 7.1 Required outcome

Fi must provide a documented memory model for native systems software without requiring a garbage collector.

The design must cover:

- Ownership.
- Shared and exclusive borrowing.
- Move semantics.
- Copy semantics.
- Destruction and drop order.
- Partial moves.
- Field-sensitive borrowing.
- Borrowed slices and strings.
- Returned references and origin constraints.
- Heap and stack allocation.
- Arena/region allocation if justified.
- Pinning and self-referential values if needed.
- Interior mutability.
- Atomics and shared ownership.
- FFI pointers and lifetime obligations.
- Unsafe escape hatches.

## 7.2 Mandatory soundness tests

Test that safe code cannot cause:

- Use after move.
- Use after free.
- Dangling reference.
- Returning a reference to a local.
- Invalid mutable aliasing.
- Mutation while an incompatible shared borrow is live.
- Invalid partial initialization.
- Double destruction.
- Data races.
- Invalid cross-thread ownership transfer.
- Resource leaks for linear resources where statically preventable.

For every rejected program, test diagnostic code, source span, and explanation.

## 7.3 Ownership research gate

Before committing to a design, produce:

- Written semantic model.
- At least 50 accepted/refused minimal programs.
- Comparison with Rust and Blood.
- Prototype checker or formal model.
- Known soundness risks.
- Diagnostic UX review.
- Implementation estimate and dependency map.

No production ownership checker should be merged from a one-shot generated implementation without adversarial tests.

---

# 8. Type system

## 8.1 Roadmap

1. Audit current type representation and checking logic.
2. Define primitive and aggregate semantics.
3. Define generic parameter representation.
4. Define trait bounds and method resolution.
5. Define monomorphization or dictionary passing.
6. Define recursive type and layout rules.
7. Define type aliases and newtypes.
8. Define associated types/constants if required.
9. Define variance and origin interaction.
10. Define error reporting and inference boundaries.

## 8.2 Acceptance criteria

- Type checking is deterministic.
- No backend repairs type errors.
- Generic diagnostics point to declaration and use sites.
- Trait resolution is bounded and explainable.
- Recursive type errors terminate.
- Type inference has explicit complexity limits.
- Normal code does not trigger accidental exponential compile-time behavior.
- Public type behavior is specified and tested.

---

# 9. Compiler front end

## 9.1 Lexer

- Complete token inventory.
- Unicode policy.
- Escape and raw-string rules.
- Numeric literal validation.
- Comment behavior.
- Source-map and offset policy.
- Error recovery.
- Fuzzing and property tests.

## 9.2 Parser

- Grammar specification.
- AST invariants.
- Error recovery and multiple diagnostics.
- No panic on malformed input.
- Stable parse diagnostics.
- Parser fuzzing.
- Snapshot and golden tests.
- Incremental parsing research only after grammar stability.

## 9.3 Name and module resolution

- Module identity.
- Visibility.
- Imports and re-exports.
- Cyclic dependency rules.
- Symbol identity and stable IDs.
- Generic scope handling.
- Deterministic resolution.
- Ambiguous and missing symbol diagnostics.

## 9.4 Semantic analysis

- Type checking.
- Effect checking.
- Ownership checking.
- Constant evaluation.
- Exhaustiveness checking.
- Unsafe validation.
- ABI validation.
- Stable internal facts for linting and tooling.

---

# 10. Intermediate representation

IR is a critical architectural investment.

Required properties:

- Typed operations.
- Explicit control flow.
- Explicit function signatures.
- Explicit effects or effect metadata.
- Source-span mapping.
- Explicit memory operations.
- Explicit ownership/move operations.
- Explicit calls and ABI boundaries.
- Verifiable invariants.
- Stable serialization only if needed.
- Deterministic canonical representation.

## 10.1 IR passes

- Verification.
- Control-flow simplification.
- Constant folding.
- Dead-code elimination.
- Common subexpression elimination where safe.
- Inlining.
- Scalar replacement.
- Escape analysis.
- Bounds-check elimination only with proof.
- Loop transformations.
- Vectorization.
- Register allocation where owned by Fi.
- Debug metadata preservation.

Every pass declares preconditions, postconditions, invalidated analyses, and tests.

---

# 11. Native code generation

## 11.1 LLVM AOT

- Expand type and operation coverage.
- Specify calling convention and ABI layout.
- Implement calls and recursion.
- Implement aggregate passing and returns.
- Implement allocation and destruction.
- Implement ownership-compatible runtime helpers.
- Implement panic/trap and failure semantics.
- Implement debug information.
- Implement optimization levels.
- Implement target triples and target features.
- Implement static and shared library outputs.
- Implement cross-compilation.
- Implement deterministic linking where practical.

## 11.2 Cranelift JIT

- Match LLVM and VM semantics for supported features.
- Expand coverage from a declared matrix.
- Make fallback behavior observable.
- Distinguish unsupported feature from compiler bug.
- Add cache invalidation and code lifetime rules.
- Test JIT memory ownership.
- Test JIT FFI safety.
- Test repeated and concurrent calls.
- Measure compilation latency separately from execution speed.

## 11.3 VM

- Keep it correct and deterministic.
- Do not let VM-only behavior become undocumented language semantics.
- Add conformance tests for every shared feature.
- Track VM-only operations.
- Define whether the VM remains, is minimized, or is eventually removed.
- Keep deterministic agent and test workflows independent of network services.

## 11.4 Backend parity policy

Every language feature has a matrix entry for VM, Cranelift, LLVM, and WASM.

| Feature | VM | Cranelift | LLVM | WASM |
|---|---|---|---|---|
| Integer arithmetic | Audit | Audit | Audit | Planned/audit |
| Float arithmetic | Audit | Audit | Audit | Planned/audit |
| Records | Audit | Audit | Audit | Planned/audit |
| Strings | Audit | Audit | Audit | Planned/audit |
| Bytes | Audit | Audit | Audit | Planned/audit |
| Generics | Audit | Audit | Audit | Planned/audit |
| Ownership | Planned | Planned | Planned | Planned |
| FFI | Audit | Audit | Audit | Planned |
| Agent operations | Current VM | Partial/fallback | Limited | Research |
| Tensors | Current VM | Audit | Limited | Research |

Replace audit/planned values only after checking code and tests on the target branch.

---

# 12. Runtime and memory allocation

The runtime must be minimal, specified, and portable.

Required areas:

- Allocation and deallocation.
- String and byte buffer representation.
- Collection storage.
- Destruction and drop glue.
- Panic/trap handling.
- Thread-local state where required.
- Atomics.
- Task runtime integration.
- FFI entry and exit.
- Platform startup and shutdown.
- Stack and heap limits.
- Runtime diagnostics.
- Optional allocator selection.
- Sanitizer compatibility.

Do not create incompatible string or vector layouts across backends.

## 12.1 Allocation work

- Define allocator API and alignment.
- Define allocation failure behavior.
- Define zero-sized type behavior.
- Define realloc behavior.
- Define ownership of returned buffers.
- Add a default allocator.
- Add optional custom allocator support.
- Add arena allocator only after region rules are clear.
- Add allocator instrumentation.
- Test over-alignment, overflow, zero-size, and failure paths.

---

# 13. Standard library strategy

Do not copy Blood's package catalog in one development cycle. Establish a stable core and grow packages according to real use cases.

## 13.1 Tier 0 — language/runtime essentials

- Option and Result.
- Strings and bytes.
- Arrays, slices and vectors.
- Maps and sets.
- Iteration.
- Formatting.
- Numeric utilities.
- Error and diagnostic helpers.
- Memory and allocator interfaces.
- Synchronization primitives when concurrency is ready.

## 13.2 Tier 1 — operating-system interface

- Filesystem.
- Paths.
- Environment.
- Process execution.
- Standard input/output.
- Time and clocks.
- Randomness.
- Sockets.
- Dynamic library loading.
- Platform information.
- Signals and system errors where portable.

## 13.3 Tier 2 — practical application libraries

- JSON.
- TOML.
- CSV.
- URL parsing.
- Regex.
- Compression and archives.
- Hashing.
- Logging and telemetry.
- HTTP client and server.
- TLS integration.
- SQL interface and SQLite.
- Serialization and schema tools.

## 13.4 Tier 3 — advanced ecosystem

- PostgreSQL and Redis clients.
- gRPC and protocol buffers.
- WebSockets and QUIC.
- Cryptographic provider interfaces.
- Image and audio processing.
- Math and linear algebra.
- Terminal UI.
- Native UI.
- Model/agent integrations as optional libraries.

## 13.5 Package quality gates

- No package without tests.
- No public API without docs.
- No hidden host access.
- Explicit capability requirements.
- Reviewed unsafe FFI.
- No unjustified copy-paste implementations.
- Stable error behavior.
- Honest platform support.
- Benchmarked hot paths.
- Dependency and license review.

---

# 14. Effects, errors, and capabilities

Fi's current effect system must be audited before expansion.

Potential dimensions:

- I/O.
- Filesystem/network/process capabilities.
- Unsafe effect.
- FFI effect.
- Allocation effect if useful.
- Concurrency/task effects.
- Failure/error rows.
- Host-provided services.
- Test substitution.

Do not add a large taxonomy just because Blood has needs and fails. Each effect must prevent a real bug class or improve composability.

Error model tasks:

- Decide canonical Result and Option representation.
- Define propagation semantics.
- Define error type constraints.
- Define panic versus recoverable failure.
- Define FFI error translation.
- Define error source chaining.
- Define error formatting.
- Preserve stable compiler/runtime diagnostic identifiers.
- Test errors across backends.

---

# 15. Concurrency and parallelism

Concurrency is a major milestone, not a syntax-only feature.

## 15.1 Required design

- Task ownership and transfer.
- Structured task scopes.
- Join semantics.
- Cancellation semantics.
- Error propagation.
- Race and all combinators.
- Bounded concurrency.
- Channels.
- Mutex and read/write locks.
- Atomics and memory ordering.
- Thread-safe service/capability rules.
- Deterministic scheduler for tests.
- Deadlock and starvation diagnostics where practical.
- Target differences, especially WebAssembly.

## 15.2 Implementation sequence

1. Specify ownership interaction.
2. Implement a minimal task API behind a runtime abstraction.
3. Add deterministic test scheduler.
4. Add join and cancellation.
5. Add scoped tasks.
6. Add bounded parallel map/for.
7. Add channels and synchronization.
8. Add performance tests.
9. Add target-specific behavior and limitations.
10. Add async I/O only after the task model is proven.

Do not add async/await syntax before the runtime model is validated.

---

# 16. FFI and interoperability

## 16.1 C ABI

- Specify scalar and aggregate ABI behavior.
- Specify symbol naming.
- Specify calling conventions.
- Specify ownership of pointers and buffers.
- Specify string and slice transfer.
- Specify error translation.
- Specify callbacks and reentrancy.
- Specify thread safety.
- Specify dynamic and static linking.
- Keep deny-by-default or allowlist policy.
- Test consuming and exporting C ABI.

## 16.2 Rust interoperability

Consume Rust libraries through a documented C ABI route first. Do not promise direct Rust source or crate compatibility.

## 16.3 Python bridge

Keep the existing prototype isolated from the core compiler. Define process lifetime, data marshaling, errors, permissions, and reproducibility before considering embedded CPython.

## 16.4 C++ interoperability

Treat C ABI wrappers as the first practical path. A dedicated C++ ABI layer is research work, not a v1 requirement.

---

# 17. Package manager and build system

A professional language needs reproducible dependency management.

Required design:

- Package manifest.
- Workspace manifest.
- Semantic version constraints.
- Lockfile.
- Content hashes.
- Git and local path dependencies.
- Offline mode.
- Cache layout and pruning.
- Dependency graph validation.
- Capability grants.
- License and source metadata.
- Build scripts or declarative build descriptions.
- Cross-target build configuration.
- Reproducible build metadata.
- Registry only after the format is stable.

Security requirements:

- No dependency executes arbitrary code without a declared trust boundary.
- Lockfile integrity is verified.
- Hashes cover canonical content.
- Dependency source identity is unambiguous.
- FFI permissions are explicit.
- Build output is isolated.
- Malicious package metadata cannot escape the workspace.
- Toolchain pinning is verifiable.

---

# 18. Developer tools

## 18.1 CLI

Candidate commands, subject to naming decisions:

- fi check
- fi build
- fi run
- fi test
- fi fmt
- fi lint
- fi doc
- fi pkg
- fi clean
- fi version
- fi doctor
- fi bench
- fi profile

Do not add commands that only wrap another command without coherent UX.

## 18.2 Formatter and linter

- Canonical formatting.
- Stable output.
- Idempotence.
- Machine-readable diagnostics.
- Configurable lint levels.
- Safe autofixes only.
- No style rules duplicated across scripts and compiler code.

## 18.3 Language server

- Diagnostics.
- Go to definition.
- Find references.
- Hover/type information.
- Completion.
- Rename.
- Document symbols.
- Workspace symbols.
- Formatting.
- Code actions.
- Semantic tokens.
- Incremental document updates.

The LSP must reuse compiler front-end services, not create a second parser/type checker.

## 18.4 Debugger and profiler

- Source-level breakpoints.
- Stack traces.
- Local variables.
- Native debug symbols.
- CPU profiling.
- Allocation profiling.
- Flamegraph-compatible output.
- Benchmark integration.
- Clear platform support matrix.

---

# 19. WebAssembly and cross-platform targets

Research and define:

- WASI versus freestanding target.
- System interface.
- Memory model.
- Stack sizing.
- Imports and exports.
- Linear memory and allocator.
- Threading limitations.
- SIMD support.
- Error and trap behavior.
- Host ABI.
- Browser and server runtimes.
- Package compatibility.

Native target matrix to evaluate:

- Linux x86-64.
- Linux ARM64.
- macOS ARM64.
- macOS x86-64 if practical.
- Windows x86-64.
- Android ARM64 as a later target if feasible.

Every target needs build, run, FFI, and test evidence. Cross-compilation must not be claimed from a host-only build.

---

# 20. Testing and verification

## 20.1 Testing pyramid

- Unit tests for lexer, parser, type checker, IR, runtime, and backends.
- Accepted/rejected language conformance corpus.
- Differential backend tests.
- Property-based tests with shrinking.
- Fuzzing.
- Mutation testing.
- Model checking for finite-state subsystems.

## 20.2 Conformance corpus

Each test records:

- Source.
- Expected result.
- Expected diagnostic code if rejected.
- Expected output or value if accepted.
- Backend support expectations.
- Feature identifier.

## 20.3 Differential backend tests

For programs supported by multiple backends:

- Run identical inputs.
- Compare stdout bytes.
- Compare exit status.
- Compare return values.
- Compare errors and traps.
- Compare trace events where required.
- Record backend-specific exclusions explicitly.

## 20.4 Fuzzing targets

- Lexer.
- Parser.
- Type checker.
- Bytecode decoder.
- IR verifier.
- JIT/AOT inputs.
- FFI boundaries.
- Package manifests and lockfiles.

Fuzz targets must be seeded, bounded, and reproducible.

## 20.5 Verification targets

Prioritize:

- Ownership checker invariants.
- Task/cancellation state machines.
- Package resolver behavior.
- Cache correctness.
- Enforcement transitions.
- Runtime resource lifecycle.

---

# 21. Benchmark system

## 21.1 Benchmark categories

- Compile latency.
- Incremental compile latency.
- Full clean compile.
- VM throughput.
- JIT compile latency.
- JIT steady-state throughput.
- LLVM AOT compile latency.
- Native runtime throughput.
- Allocation and peak RSS.
- Binary size.
- WASM module size.
- Startup latency.
- FFI overhead.
- Concurrency throughput and tail latency.
- Standard-library workloads.

## 21.2 Fairness rules

- Pin compiler versions and flags.
- Record CPU, OS, memory, and toolchain.
- Use equivalent algorithms and data.
- Verify outputs before timing.
- Separate warm-up from measured runs.
- Use repeated samples and robust statistics.
- Interleave candidate order when practical.
- Report median and dispersion.
- Preserve raw machine-readable results.
- Compare against baselines with noise floors.
- Never hide failed workloads.
- Never publish a speedup from one run.

## 21.3 Competitors

Use Rust and C/C++ baselines for relevant workloads. Include Blood only when the workload is semantically comparable and the toolchains can be built reproducibly.

## 21.4 Performance acceptance

An optimization is accepted only when correctness tests pass, safety is not weakened, before/after data exists, the environment is recorded, and regressions are reviewed.

---

# 22. Security and supply chain

- FFI threat model.
- Unsafe code inventory.
- Dependency provenance.
- Lockfile integrity.
- Reproducible builds.
- Compiler input hardening.
- Malformed binary handling.
- Runtime bounds checks.
- Package permission model.
- Secrets redaction.
- No telemetry by default unless approved.
- Release signing and artifact verification.
- Security disclosure process.
- Fuzzing of trust boundaries.

Do not describe Fi as memory-safe until the ownership model and unsafe boundary have been implemented and reviewed.

---

# 23. Workstreams

| ID | Workstream | Main output | Dependency |
|---|---|---|---|
| W00 | Baseline audit | Verified current-state inventory | None |
| W01 | Language specification | Coherent versioned semantics | W00 |
| W02 | Type system | Generics, traits, type guarantees | W01 |
| W03 | Ownership and memory | Safe resource semantics | W01, W02 |
| W04 | IR and verification | Backend-independent typed IR | W00-W03 |
| W05 | Runtime and allocation | Stable runtime ABI | W03, W04 |
| W06 | LLVM AOT | Broad native compilation | W04, W05 |
| W07 | Cranelift JIT | Broad JIT parity | W04, W05 |
| W08 | VM conformance | Reference semantics | W01-W05 |
| W09 | FFI and ABI | C integration and exports | W03-W06 |
| W10 | Standard library | Practical foundational APIs | W05, W09 |
| W11 | Package/build system | Reproducible packages | W01, W09 |
| W12 | Concurrency | Safe structured concurrency | W03, W05 |
| W13 | Tooling | Formatter, linter, LSP, debugger | W01, W04 |
| W14 | WASM and portability | Cross-target support | W04-W07 |
| W15 | Verification/testing | Fuzzing and conformance | All |
| W16 | Performance | Benchmarks and optimization | W04-W15 |
| W17 | Agent capabilities | Preserve Fi differentiators | W08, W13 |
| W18 | Release engineering | Stable releases and migration | All |

---

# 24. Milestone roadmap

## M0 — Trustworthy baseline

Tasks:

- Record exact default-branch commit.
- Inventory crates and public APIs.
- Map CLI commands and flags.
- Map language syntax and semantics.
- Map FIBC format and version.
- Map VM/JIT/LLVM operations.
- Record tests and CI jobs.
- Identify incomplete paths and TODOs.
- Run CI and preserve logs.
- Create capability matrix with evidence.
- Identify active work that must not be disrupted.

Exit criteria: verified inventory, baseline CI state, feature owners, and no tasks assigned from guesses.

## M1 — Freeze semantic contracts

Tasks:

- Review spec, vision, versioning, native roadmap, enforcement plan.
- Create syntax decision record.
- Create ownership decision record.
- Define type-system expansion sequence.
- Define IR contract.
- Define backend fallback policy.
- Define ABI and memory-layout policy.
- Define status labels.

Exit criteria: current behavior separated from future behavior; breaking decisions owner-approved.

## M2 — Compiler correctness foundation

Tasks:

- Lexer/parser malformed-input hardening.
- Source-span consistency.
- Multi-error diagnostics.
- Stable diagnostic codes.
- IR verifier.
- Bytecode decoder validation.
- Differential backend harness.
- Front-end and bytecode fuzzing.
- Regression corpus.

Exit criteria: malformed input does not panic; invalid IR and bytecode are rejected safely; shared backend tests compare equivalent behavior.

## M3 — Type-system expansion

Candidate sequence:

1. Exact-width numeric types.
2. Tuples and arrays.
3. Slices and views.
4. Enums and exhaustive matching.
5. Generic functions.
6. Generic records.
7. Traits and implementations.
8. Trait bounds and method resolution.
9. Associated types/constants if justified.
10. Closures and capture rules.
11. Module visibility and imports.

Each feature requires grammar, type rules, diagnostics, runtime representation, accepted/refused tests, backend status, and docs.

Exit criteria: deterministic generic and trait behavior; no backend silently misinterprets a feature.

## M4 — Ownership and memory safety

Tasks:

- Complete ownership research.
- Specify ownership and borrowing.
- Implement move tracking.
- Implement borrow/origin tracking.
- Implement mutable exclusivity.
- Implement field-sensitive access if selected.
- Implement partial move and reinitialization.
- Implement destructor/drop semantics.
- Implement linear resource checks.
- Define unsafe blocks and pointer rules.
- Define FFI ownership transfer.
- Add soundness suite and negative tests.

Exit criteria: no known safe-code use-after-free or dangling-reference path in the supported model; runtime drop behavior matches static rules.

## M5 — IR and runtime stabilization

Tasks:

- Define typed IR and control flow.
- Define ownership operations.
- Define aggregate layout and calling convention.
- Define runtime helper ABI.
- Implement IR verifier.
- Implement deterministic lowering.
- Add debug/source metadata.
- Implement allocator contract and drop glue.
- Implement panic/trap and failure behavior.

Exit criteria: all backends consume the same verified semantic IR or documented derivative; layouts and source locations are tested.

## M6 — Native compiler parity

Tasks:

- Expand LLVM operation coverage.
- Expand Cranelift operation coverage.
- Support generics after type decisions.
- Support ownership and destruction.
- Support aggregate ABI.
- Support FFI consistently.
- Support static/shared libraries.
- Add debug symbols and optimization levels.
- Add cross-target builds.
- Add backend conformance and benchmarks.

Exit criteria: documented core suite builds on LLVM; JIT suite matches VM; unsupported operations fail explicitly; FFI policy is consistent.

## M7 — Standard library foundation

Priority:

1. Strings, bytes, vectors, maps, sets.
2. Formatting and errors.
3. Filesystem and paths.
4. Process and environment.
5. Time and clocks.
6. Logging.
7. Networking primitives.
8. JSON and common formats.
9. Compression.
10. Hashing and crypto provider interfaces.

Exit criteria: documented tested APIs, explicit capabilities, stated platform limits, offline tests where possible.

## M8 — Package manager and build workflow

Tasks: manifest, workspace, resolver, lockfile, hashes, Git/local dependencies, offline mode, cache, toolchain pinning, build graph, capability grants, dependency review.

Exit criteria: clean checkout builds from lockfile; offline mode works for cached dependencies; integrity failures fail closed.

## M9 — Concurrency

Tasks: task model, ownership transfer, structured scopes, join/cancel, error propagation, deterministic scheduler, bounded parallelism, channels, mutexes, atomics, thread-safe services, stress tests.

Exit criteria: scope and cancellation rules are tested; shared-state safety is specified; deterministic tests cover scheduler behavior.

## M10 — Professional tooling

Tasks: formatter, linter, LSP, editor support, diagnostics/code actions, docs generator, debug info, debugger, profiler, dependency inspection, doctor command.

Exit criteria: core LSP works on a real workspace; formatter is idempotent; diagnostics are machine-readable; source-level native debugging works on supported targets.

## M11 — WASM and platform coverage

Tasks: choose WASI/freestanding targets, define host ABI, implement target runtime, linker integration, standard-library support, target CI, size and speed benchmarks, examples.

Exit criteria: at least one WASM target has reproducible build/run tests and documented limitations.

## M12 — Self-hosting

Self-hosting follows a stable core, package system, runtime, and diagnostics.

Tasks: identify minimum compiler subset, prototype parser/compiler in Fi, define bootstrap stages, verify stage-to-stage output, compare behavior, establish reproducible bootstrap, keep Rust as oracle until trusted.

Exit criteria: a defined compiler subset builds from Fi source and bootstrap stages are reproducible and tested.

## M13 — Release readiness

Tasks: freeze syntax and semantics, freeze ABI/format contracts, audit unsafe code, audit stdlib/package manager, complete target matrix, migration docs, signed artifacts, fuzz campaigns, publish benchmark methodology.

Exit criteria: 1.0 readiness review passes with no undocumented breaking behavior.

---

# 25. Blood parity ledger

Blood is a reference inventory, not an unconditional specification. Each capability needs a record of Blood behavior/source, Fi current status, desired Fi behavior, semantic differences, dependencies, risk, owner, tests, and acceptance criteria.

## 25.1 Compiler and language

- [ ] Self-hosting compiler.
- [ ] Complete front end.
- [ ] Generic types and functions.
- [ ] Traits/interfaces.
- [ ] Exhaustive pattern matching.
- [ ] Closures and capture rules.
- [ ] Compile-time evaluation.
- [ ] Derive/code generation.
- [ ] Ownership and borrowing.
- [ ] Linear resource semantics.
- [ ] Native code generation.
- [ ] WebAssembly output.
- [ ] Stable ABI and FFI.
- [ ] Source diagnostics and debug information.

## 25.2 Runtime

- [ ] Allocation and collection APIs.
- [ ] Resource destruction.
- [ ] Structured concurrency.
- [ ] Cancellation.
- [ ] Channels and synchronization.
- [ ] Deterministic task testing.
- [ ] Cross-target runtime.

## 25.3 Testing and verification

- [ ] Unit tests.
- [ ] Property-based tests.
- [ ] Shrinking.
- [ ] Model checking.
- [ ] Differential testing.
- [ ] Fuzzing.
- [ ] Mutation testing.
- [ ] Benchmark registry.
- [ ] Baseline regression gates.

## 25.4 Tooling

- [ ] Package manager.
- [ ] Workspace and lockfile.
- [ ] Formatter.
- [ ] Linter.
- [ ] LSP.
- [ ] Editor support.
- [ ] Debugger.
- [ ] Profiler.
- [ ] Build and release tooling.

## 25.5 Ecosystem

- [ ] Filesystem and OS APIs.
- [ ] Networking.
- [ ] HTTP.
- [ ] Database interfaces and clients.
- [ ] Data formats.
- [ ] Compression.
- [ ] Logging and telemetry.
- [ ] Crypto/TLS provider abstraction.
- [ ] Terminal UI.
- [ ] Native UI.
- [ ] Math and data-processing libraries.

---

# 26. Where Fi should aim to be better

## 26.1 Backend consistency

One language definition, one conformance suite, explicit backend capability matrices. Avoid undocumented semantic drift.

## 26.2 Diagnostics

Every diagnostic should explain what failed, why, relevant source locations, the violated rule, a safe correction when possible, and whether the problem is a language error or backend limitation.

## 26.3 Agent-readable architecture

- Small explicit language surface.
- Machine-readable compiler output.
- Stable subsystem boundaries.
- Structured task metadata.
- Reproducible tests.
- Deterministic build/test commands.
- Clear agent task contracts.
- No hidden repository conventions.

## 26.4 Safe FFI

Powerful native interoperability without invisibility. Permissions, ownership, ABI, and trust boundaries must be explicit.

## 26.5 Build experience

Fast incremental builds, useful diagnostics, deterministic package resolution, clear caching, and reproducible CI.

## 26.6 Verification-first development

Property tests, differential tests, fuzzing, and model checking are normal engineering tools, not emergency add-ons.

## 26.7 Avoid feature-count competition

Fi is not better merely because it has more keywords or packages. It is better when features are easier to use correctly, have stronger guarantees, and perform well under reproducible tests.

---

# 27. Multi-agent engineering system

## 27.1 Objective

Development must not depend on one agent sequentially implementing every subsystem.

Use a lead/orchestrator to coordinate specialized sub-agents. Each sub-agent owns a bounded work package, produces a reviewable patch, and reports evidence. The orchestrator maintains architectural coherence and integrates work.

Parallelism must increase throughput without increasing corruption, duplication, or integration failures.

## 27.2 Roles

### Lead / Orchestrator

- Read roadmap and repository instructions before assigning work.
- Maintain global task graph.
- Identify dependencies and critical paths.
- Assign bounded work packages.
- Reserve shared files and interfaces.
- Prevent conflicting edits.
- Review design consistency.
- Require tests and evidence.
- Integrate compatible work.
- Run final verification.
- Update roadmap status.
- Stop work when a task becomes unsafe or ambiguous.

The orchestrator must not delegate everything and merge blindly.

### Language design agent

Owns research and proposals for syntax, type semantics, ownership, effects, and specification. Must not independently change parser or public syntax without an approved decision.

### Lexer/parser agent

Owns lexer/parser implementation, grammar tests, malformed-input handling, and source spans. Must not invent semantic rules to simplify parsing.

### Type-system agent

Owns type representation, checking, generic constraints, trait resolution, and semantic diagnostics. Coordinates interfaces with parser and IR owners.

### IR agent

Owns IR definitions, verifier, transformations, and source mapping. Publishes stable interfaces before backend agents implement against them.

### Runtime/memory agent

Owns runtime layout, allocation, drop glue, memory semantics implementation, and runtime tests. Must not bypass static ownership checks.

### LLVM agent

Owns LLVM lowering, object emission, target handling, and AOT conformance. Consumes shared verified IR.

### Cranelift agent

Owns JIT lowering, code lifetime, JIT tests, and VM parity. Must not create a private language semantics layer.

### Standard-library agent

Owns one clearly scoped library package at a time. Must not expand compiler syntax for library convenience.

### Tooling agent

Owns CLI, formatter, linter, LSP, debugger, profiler, and developer UX according to assigned scope. Reuses compiler services.

### Verification agent

Owns conformance, property testing, fuzzing, mutation testing, differential testing, and benchmark validity. May block integration when correctness evidence is missing.

### Research agent

Studies Blood, Rust, C++, LLVM, Cranelift, and standards. Produces evidence-based design notes and separates verified facts from recommendations.

### Documentation agent

Keeps specs, roadmap, changelog, examples, and user docs synchronized with accepted behavior. Must not document unimplemented features as available.

## 27.3 Work-package contract

Every sub-agent task includes:

1. Unique task ID.
2. Milestone and workstream.
3. Objective.
4. Current behavior and evidence.
5. Exact allowed file scope.
6. Forbidden files.
7. Public interfaces that must remain stable.
8. Dependencies and prerequisites.
9. Expected implementation.
10. Required tests.
11. Required documentation.
12. Performance/security constraints.
13. Acceptance criteria.
14. Time/iteration budget.
15. Stop conditions.
16. Handoff format.

An agent must not expand scope because it notices unrelated problems. Adjacent findings are reported separately.

## 27.4 Parallel work policy

Safe parallel work requires disjoint files, stable interfaces, no competing semantic decisions, independent tests, and no shared generated files.

Do not parallelize without coordination when tasks edit the same parser/type/IR interface, change a public syntax decision, alter bytecode format, change runtime layout, rewrite shared fixtures, depend on unmerged interfaces, or modify the same lockfile/manifest/generated catalog.

For large features:

1. Research agent writes proposal.
2. Orchestrator and owner approve interface.
3. Interface agent creates contract or skeleton.
4. Implementation agents work behind that contract.
5. Verification agent creates independent tests.
6. Integration agent merges in dependency order.
7. Documentation agent records actual behavior.

Start with 3–5 parallel agents for independent tasks. Increase only when boundaries are proven, tool capacity is sufficient, conflicts are manageable, CI can validate work, and the orchestrator can review outputs. Maximum simultaneous agents is not the goal; maximum verified throughput is.

## 27.5 Branch isolation

Preferred model:

- One branch or worktree per sub-agent.
- One task per branch where practical.
- No two agents push to the same branch.
- No force-push to shared branches.
- No direct edits to default branch.
- Integration through reviewed commits or pull requests.

Branch naming: agent/<task-id>-<short-topic>  
Integration branch: integration/<milestone>

The default branch remains the stable source of truth.

## 27.6 File ownership and collision prevention

Maintain a task ledger with task ID, agent, branch, reserved paths, shared interfaces, status, test status, handoff status, and integration status.

Before assigning work, check the ledger for path collisions.

If a task needs a reserved file, wait, split around the file, request an interface from its owner, or coordinate a joint plan. Never solve a collision by overwriting another agent's work.

## 27.7 Agent execution protocol

Every sub-agent follows this sequence:

1. Read repository AGENTS.md and relevant local instructions.
2. Read relevant roadmap and canonical specification sections.
3. Inspect current code and tests.
4. State intended change.
5. Confirm allowed file scope.
6. Implement the smallest coherent slice.
7. Add or update tests.
8. Run focused tests.
9. Run formatting and relevant lint.
10. Run broader tests when feasible.
11. Inspect final diff.
12. Report changed files, behavior, tests, risks, and follow-up work.
13. Stop. Do not start unrelated work automatically.

## 27.8 Orchestrator integration protocol

For every task:

1. Verify branch and commit.
2. Inspect diff independently.
3. Check scope boundaries.
4. Check public API and semantic compatibility.
5. Check test quality.
6. Check docs and version map.
7. Check generated artifacts and accidental files.
8. Check dependencies and unsafe code.
9. Run integration tests.
10. Merge only if acceptance criteria pass.

If a task fails, do not merge. Record exact failure, request a bounded correction, or return to design. Never paper over failure with a weaker test.

---

# 28. Anti-hang and anti-detour protocol

This section is mandatory. It prevents agents from freezing, wandering away from the task, rebuilding the same thing repeatedly, or silently replacing the intended architecture.

## 28.1 Task lock

Every agent receives a task lock containing task ID, objective, allowed paths, forbidden paths, required output, maximum iteration budget, and stop conditions.

This is a scope contract enforced by orchestrator and review.

## 28.2 No silent task substitution

An agent may not:

- Replace implementation with research unless research was assigned.
- Replace tests with documentation.
- Replace a missing feature with a stub and call it done.
- Change target architecture to avoid a difficult task.
- Implement a duplicate subsystem.
- Remove an existing feature to make a test pass.
- Reformat unrelated files.
- Add unrelated dependencies.
- Expand into adjacent workstreams without permission.

## 28.3 Bounded execution

Every task has a time or iteration budget. If exhausted, return what was inspected, what changed, what remains, exact blocker, reproduction command, and best next action.

Do not continue looping indefinitely.

## 28.4 Build/test timeouts

All long-running commands need declared timeout and resource budget. If a command exceeds the budget:

1. Capture command and output.
2. Check whether it is making progress.
3. Inspect CPU, memory, disk, and child processes if available.
4. Stop only the task's own process tree.
5. Preserve logs and temporary evidence.
6. Report cause.
7. Do not silently skip the test.

## 28.5 Chunk large tasks

Bad: implement full ownership.

Good:
- Define ownership IR vocabulary.
- Add move analysis for locals.
- Add use-after-move diagnostics.
- Add simple shared borrow checking.
- Add mutable borrow checking.
- Add field-sensitive borrowing.
- Add returned-view origin checking.
- Add drop glue.
- Add FFI boundary rules.

Each slice leaves the compiler in a valid state.

## 28.6 Progress checkpoints

For tasks spanning sessions, record last known good commit, branch, task state, changed files, tests passed, tests not run, and next exact action.

## 28.7 No endless retries

After two failed attempts at the same command or approach, stop and diagnose. Do not rerun unchanged commands indefinitely.

## 28.8 No hidden network dependency

Default tests must not require live external services. Network-dependent tests must be explicitly marked integration tests.

## 28.9 Failure recovery

If an agent hangs, crashes, or loses context:

- Its branch remains isolated.
- Orchestrator inspects last commit and working diff.
- Another agent resumes only with a concise handoff.
- Uncommitted changes are not assumed complete.
- Task is not done until tests and review pass.

## 28.10 Required sub-agent report

Every handoff uses:

    TASK: <ID>
    STATUS: implemented | partial | blocked | research
    OBJECTIVE:
    CHANGES:
    FILES:
    INTERFACES:
    TESTS RUN:
    TESTS NOT RUN:
    RESULTS:
    RISKS:
    FOLLOW-UP:
    COMMIT:

A report saying only "done" is invalid.

## 28.11 Task dependency graph

The orchestrator maintains a directed acyclic task graph.

- A task starts only when prerequisites are complete.
- A blocked task does not block unrelated workstreams.
- Interface changes invalidate dependent tasks and require revalidation.
- A milestone cannot close while required child tasks remain open.
- Research may run in parallel with implementation only when it does not authorize unapproved code changes.

## 28.12 Agent quality score

Do not rank agents by lines changed or commit count.

Evaluate correctness, test quality, scope discipline, architecture compliance, diagnostics, documentation accuracy, reproducibility, integration cost, review findings, and regressions.

A small correct patch is better than a large unstable patch.

---

# 29. Repository governance

## 29.1 Protect current development

Before a large implementation wave:

- Identify active branches and open PRs.
- Identify in-progress work where visible.
- Do not reset, rebase, force-push, or overwrite active work.
- Create a dedicated roadmap branch.
- Keep roadmap work separate from compiler implementation.
- Never assume another agent's work is disposable.
- Ask before replacing a public design or removing a feature.

## 29.2 Default branch protection

Require CI success, review, no unresolved blocking comments, focused tests, relevant workspace checks, docs for public behavior, and version/changelog updates according to policy.

## 29.3 Change size

Prefer small reviewable commits. A commit represents one coherent behavior or documentation change. Avoid giant commits mixing parser, runtime, backend, and unrelated cleanup.

## 29.4 Generated files

Identify source-of-truth files. Never edit generated files manually when a generator owns them. Run the generator, check output, isolate generated diffs, and document the command.

## 29.5 Public contract changes

Any syntax, type, diagnostic, CLI, FIBC, ABI, or enforcement change must identify affected contracts, update spec/tests/versioning/changelog, include migration notes when required, and receive explicit review.

## 29.6 Dependencies

Before adding a dependency, confirm necessity, license, maintenance/security, platform support, compile-time and binary-size impact, existing alternatives, and version constraints.

## 29.7 Unsafe code

Every unsafe block must state why it is required, safety invariants, pointer validity, aliasing, thread safety, ownership/lifetime requirements, and relevant tests. Unsafe code must be localized and reviewed by an agent other than its author.

---

# 30. Release and measurement framework

## 30.1 Milestone status

Use:

- Not started.
- Researching.
- Design review.
- Ready.
- In progress.
- Blocked.
- Implemented pending verification.
- Verified.
- Released.

A milestone is not complete merely because code exists.

## 30.2 Definition of done

A feature is done only when design is approved, implementation exists, unit and negative tests pass, integration tests pass, backend matrix is updated, diagnostics are useful, docs and versioning are updated, risks are reviewed, and no unrelated regressions are introduced.

## 30.3 Release gates

### Experimental

Builds, basic tests pass, limitations documented, no known critical correctness issue.

### Beta

Language subset documented, supported backend conformance, usable package workflow, useful diagnostics, fuzz/regression suite, target support matrix.

### 1.0

Stable language and ABI, sound safe-memory model, reliable native toolchain, reproducible package/build workflow, professional tooling baseline, security review, migration policy, verified release artifacts, published benchmark methodology.

## 30.4 Scorecard

| Area | Metric |
|---|---|
| Correctness | Conformance pass rate |
| Safety | Known soundness bugs and unsafe audit findings |
| Compiler robustness | Fuzz crashes and minimized regressions |
| Backend parity | Supported feature intersection |
| Performance | Runtime, compile latency, memory, binary size |
| Developer experience | LSP coverage, diagnostic quality, setup friction |
| Ecosystem | Stable packages and test coverage |
| Reliability | CI pass rate and flaky test rate |
| Agent efficiency | Verified tasks per integration cycle |
| Integration quality | Conflicts, rework, regressions per milestone |

Do not use one aggregate score to hide a critical weakness.

---

# 31. Immediate execution plan

The first wave establishes evidence. It does not attempt to implement every Blood feature.

## FI-000 — Repository baseline audit

Owner: audit agent.

Deliver exact default-branch commit, crate inventory, CLI inventory, feature inventory, CI status, VM/JIT/LLVM operation matrix, incomplete features, roadmap conflicts, tests/gaps, and active work to protect.

No implementation changes.

## FI-001 — Blood capability extraction

Owner: research agent.

Deliver compiler architecture, language features, ownership model, effects/services, runtime/concurrency, package ecosystem, tooling/testing/benchmark map, source links, and Fi relevance/priority.

No code changes.

## FI-002 — Fi architecture decision register

Owner: language design agent.

Deliver syntax direction proposal, ownership alternatives, generic/trait strategy, IR direction, VM lifecycle recommendation, backend parity policy, and breaking-change inventory.

No parser/backend edits.

## FI-003 — Backend parity audit

Owner: backend audit agent.

Deliver per-operation VM/JIT/LLVM table, test references, unsupported operations, fallback behavior, platform limits, and benchmark gaps.

No code changes.

## FI-004 — Test and benchmark architecture

Owner: verification agent.

Deliver test inventory, differential test proposal, fuzz targets, property-test plan, benchmark schema, and CI integration plan.

No speed claims.

## FI-005 — Agent orchestration pilot

Owner: orchestrator.

Run a small pilot with independent audit tasks. Validate scope discipline, evidence-based handoffs, file isolation, bounded execution, and integration cost.

Do not start a large implementation wave until the pilot works.

## Second wave

After FI-000 through FI-005 are reviewed:

1. Build verified feature ledger.
2. Freeze first semantic decisions.
3. Prioritize compiler correctness and IR verification.
4. Add backend differential tests.
5. Select ownership prototype scope.
6. Define standard-library Tier 0 API.
7. Establish benchmark baselines.
8. Start independent implementation tasks only behind stable interfaces.

## First-wave prohibitions

- No full parser rewrite.
- No syntax migration.
- No replacing Rust with Fi.
- No wholesale VM removal.
- No large standard-library copy.
- No broad concurrency implementation.
- No unreviewed FFI expansion.
- No benchmark victory claims.
- No sweeping dependency upgrades.
- No deletion of agent/enforcement features.
- No rewriting all existing docs at once.
- No merging unverified sub-agent branches.

---

# 32. Research references

## Blood repository

- Repository: https://github.com/anomalyco/blood
- README: https://github.com/anomalyco/blood/blob/dev/README.md
- Compiler architecture: https://github.com/anomalyco/blood/blob/dev/compiler/README.md
- Agent instructions: https://github.com/anomalyco/blood/blob/dev/AGENTS.md
- Language guide: https://github.com/anomalyco/blood/blob/dev/docs/guide/language.md
- Ownership guide: https://github.com/anomalyco/blood/blob/dev/docs/guide/ownership.md
- Ownership specification: https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md
- Effects guide: https://github.com/anomalyco/blood/blob/dev/docs/guide/effects.md
- Concurrency guide: https://github.com/anomalyco/blood/blob/dev/docs/guide/concurrency.md
- Package guide: https://github.com/anomalyco/blood/blob/dev/docs/guide/packages.md
- Invariants: https://github.com/anomalyco/blood/blob/dev/docs/invariants.md
- Benchmark registry: https://github.com/anomalyco/blood/blob/dev/bench/README.md
- WASM benchmark: https://github.com/anomalyco/blood/blob/dev/bench/wasm/README.md
- Everyday apps: https://github.com/anomalyco/blood/blob/dev/bench/everyday/README.md
- Tools overview: https://github.com/anomalyco/blood/blob/dev/tools/README.md
- Package catalog: https://github.com/anomalyco/blood/blob/dev/skills/blood/references/packages.md

Recheck these paths against the current Blood default branch before relying on them for a future implementation task.

## Fi repository

- Repository: https://github.com/IamFILINT/fi
- README: https://github.com/IamFILINT/fi/blob/main/README.md
- Language specification: https://github.com/IamFILINT/fi/blob/main/docs/spec.md
- Vision: https://github.com/IamFILINT/fi/blob/main/docs/VISION.md
- Native roadmap: https://github.com/IamFILINT/fi/blob/main/docs/ROADMAP_NATIVE.md
- Version map: https://github.com/IamFILINT/fi/blob/main/docs/VERSIONING.md
- Enforcement plan: https://github.com/IamFILINT/fi/blob/main/docs/ENFORCEMENT_PLAN.md
- AI feature docs: https://github.com/IamFILINT/fi/blob/main/docs/ai-features.md
- CI workflow: https://github.com/IamFILINT/fi/blob/main/.github/workflows/ci.yml

## External technical references

Research LLVM, Cranelift, Rust Reference/Rustonomicon, platform C ABIs, WebAssembly/WASI, Language Server Protocol, DWARF/CodeView, SemVer, and reproducible-build guidance.

Do not copy a design without recording why it fits Fi.

---

# 33. Decision records

Use this template for major language or architecture decisions.

    # Decision FI-ADR-NNN: <title>
    Status: proposed | accepted | rejected | superseded
    Date:
    Owner:
    Related workstreams:

    ## Context
    ## Constraints
    ## Options
    ## Decision
    ## Rationale
    ## Consequences
    ## Migration
    ## Validation

Open decisions requiring owner approval:

- Syntax direction and migration strategy.
- Ownership and borrow model.
- Exact integer and float type surface.
- String and byte representation.
- Generic implementation strategy.
- Trait and method resolution.
- Effect-system evolution.
- FIBC long-term role.
- VM long-term role.
- LLVM versus Cranelift responsibilities.
- WASM target and host ABI.
- Package registry strategy.
- Concurrency model.
- Self-hosting priority.
- Agent feature placement.
- Stable ABI and 1.0 contract.

No sub-agent may close these decisions alone.

---

# 34. Final operating rules

Every future agent must:

1. Read AGENTS.md before changing code.
2. Read relevant canonical specifications.
3. Read relevant roadmap sections.
4. Inspect code and tests before proposing edits.
5. Never assume planned features exist.
6. Never change unrelated files.
7. Never create duplicate subsystems.
8. Never change public semantics without approval.
9. Never bypass tests.
10. Never claim a benchmark without raw evidence.
11. Never claim memory safety beyond proven scope.
12. Never claim backend parity without conformance tests.
13. Never remove agent/enforcement behavior without approval.
14. Never run unbounded commands.
15. Never retry a failed command indefinitely.
16. Report blockers early.
17. Keep changes small and reviewable.
18. Update docs with actual implementation.
19. Preserve a last-known-good commit.
20. Stop when the assigned task is complete.

Fi succeeds when its type system prevents meaningful classes of mistakes, its memory model is sound for safe code, its compiler emits efficient native code, its backends agree on semantics, its standard library supports real applications, its package manager makes builds reproducible, its tools make development productive, its tests catch regressions early, its FFI is powerful but explicit, and its agent capabilities remain useful without compromising its systems identity.

**Build Fi as one language, one semantic contract, and one coherent toolchain — not a pile of disconnected features.**
