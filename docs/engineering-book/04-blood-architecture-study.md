# 04 — Blood architecture study

**Class:** comparative technical reference  
**Refreshed tree baseline:** `anomalyco/blood@c36ec4587dc838f9a89a657fc2cf1d967a7ba63e` (dev). Detailed source observations were initially gathered against the earlier baseline and remain subject to revalidation where Blood files changed.  
**Status:** deep study of compiler architecture, ownership, BIR verification, build workflow and selected runtime/ecosystem contracts; not a claim that all 312 docs and 8,403 selected source/config files have been individually reviewed.

## 1. Project status and scope

The recursive tree was refreshed at c36ec4587dc838f9a89a657fc2cf1d967a7ba63e: 9,481 blobs, 312 documentation/text files and 8,403 files matching the selected source/config suffix filter. This is a refreshed inventory, not evidence that every file was read. The architecture study remains selective; the open areas are listed in the audit coverage ledger.

Blood describes itself as a general-purpose systems language compiling to native code and WebAssembly. Its README explicitly says it is early pre-alpha and will change substantially, with no backward compatibility before 1.0.

Blood's stated capabilities include compile-time ownership checking without user-written lifetime parameters, service/effect substitution, structured concurrency, compile-time code generation, incremental checks/tests, property testing, model checking, a broad standard library and a large first-party package ecosystem.

Do not use Blood's performance or maturity claims as a Fi guarantee. Its own documentation qualifies several components (for example Windows targets and cryptography/TLS) as experimental or unaudited.

## 2. Compiler pipeline

The compiler README gives this map:

| Stage | Canonical directories |
|---|---|
| Front end | `syntax/`, `ingest/`, `resolve/`, `rewrite/` |
| Types and compile-time | `check/`, `derive/`, `eval/`, `comptime/` |
| CFG, ownership and verification | `cfg/`, `own/`, `prove/`, `bir/`, `ir/` |
| Code generation and linking | `codegen/`, `emit/`, `llvm/`, `asm/`, `link/`, development backends |
| Query, store and serialization | `query/`, `store_v2/`, `codec/` |
| Driver and tooling | `drive/`, `drive_core/`, `diag/`, `print/`, `lint/`, `find/`, `lsp/`, `runner/` |

The key lesson is explicit ownership of compiler responsibilities. Blood's invariants document tells contributors to extend the canonical owner rather than creating a local mirror, duplicate cache, or alternate analysis.

## 3. Syntax and front end

Blood has one canonical AST and parser owner under `compiler/syntax/`. The syntax README distinguishes:
- AST types in `ast.blood`;
- hand-written leaf types;
- canonical surface declarations in `surface.blood`;
- lexer/token tables and recursive-descent parsing in `parse.blood` and `parse/**`;
- one canonical wire deriver in `canon.blood`.

The syntax wire format is order-sensitive: variant tag order and field order can affect definition hashes. This is a strong example of why serialization layout and semantic AST evolution must be versioned and tested.

## 4. Type checking, resolution and services

Blood separates name/privacy resolution from type checking and sealing. The checker handles a significantly broader language surface than Fi 0.6.6: generics, traits, structs/enums, pattern matching, closures, contracts/refinement, services, failure rows and compile-time behavior.

Effects are expressed as service requirements (`needs`) and failures (`fails`). Services are open interfaces; implementations are layers supplied at roots or tests using `provide`. This is not the same model as Fi's current flat effect names. Copying the syntax without copying the semantics would be incorrect.

Blood's docs emphasize that service authority, closure forwarding, failure propagation and layer composition are statically checked. Traits and impls have distinct purity constraints from service layers.

## 5. Ownership architecture

Blood's ownership specification describes one writer or many readers, inferred view origins and no user-written lifetime parameters. A place is a local or a path into a local; a view has origins; a holder keeps a view; a loan ends at the holder's last use.

### 5.1 Surface rules documented

The ownership spec enumerates rules including:
- parameter binder modes: read borrow, mutable borrow, move;
- use-after-move detection;
- non-lexical loan end at last use;
- field-sensitive disjointness;
- callee mutation summaries;
- element places and indexed-place restrictions;
- argument evaluation and alias checking;
- temporary empty mutable places with required refill on exits;
- partial moves and aggregate state;
- returned views tied to source origins;
- arena-region escape prevention;
- view-bearing fields and containers;
- closure capture restrictions;
- lexical scope escape checks.

The documentation itself marks one closure rule as design/not built, while most other listed rules are stated as built. The feature is not equivalent to "Rust borrow checker with syntax removed"; its place model, inferred origin summaries, call mutation summaries and restrictions are distinct.

### 5.2 Internal pipeline evidence

The inspected source shows a layered ownership subsystem under `compiler/own/`:
- CFG/place/use representation under `compiler/cfg/`;
- ownership planning and loan/borrow representation under `compiler/own/plan/`;
- loan-flow propagation under `compiler/own/flow/`;
- liveness analysis under `compiler/own/live/`;
- authority and body-rule checking under `compiler/own/check/`;
- diagnostics and rendering under `compiler/own/diag.blood`;
- cross-body/callee summaries and closure handling.

The CFG representation includes roots (local/temp/arena), projected places (field/variant/element/deref), use modes (view/mut/move/value/copy), explicit operations and control-flow terminators. It is a semantic analysis graph, not merely an AST walk.

The flow model distinguishes external, frame-local, reborrow, lent-heap, moved-parameter, copied-string-parameter, arena, scoped-cell, split-half and static loan sources. The data model is substantially richer than a simple set of borrowed variable names.

### 5.3 Design lesson for Fi

A Fi borrow checker cannot be specified as a single pass over AST variable names. Before coding, Fi must decide:
- place/projection semantics;
- value categories and copy/move rules;
- call binder modes and alias rules;
- field-sensitive and index-sensitive overlap;
- loan origins and holder propagation;
- branch/loop dataflow;
- partial initialization and drop rules;
- return/escape/region semantics;
- closure and task capture semantics;
- callee summaries and incremental invalidation;
- diagnostic precedence and causal evidence.

Blood's algorithms are research input. Fi must choose its own semantics and representations.

## 6. CFG, BIR and verification

Blood's CFG is built from resolved Core and is shared by ownership planning and lowering. Operations explicitly record use sites, places, calls, construction, closures, region entry/exit, scope ends and mutation markers.

Blood's BIR is a typed lower-level representation with explicit types, references, functions, structures, enums, constants and wire framing. The inspected BIR wire source uses a versioned envelope and validates table indices, bounds, uniqueness and references before use.

The prover is described as a certificate-checking verifier, not a proof assistant. Its layered verification includes:
1. structural / SSA / type checks;
2. numeric abstract interpretation for bounds, overflow, division and related proof sites;
3. ownership checks.

A private capability token (`VerifiedUnit`) is minted only by the verifier before certain direct-emission paths. This is an important trust-boundary pattern: code generation consumes a value that can only be created after validation.

Blood explicitly rejects unproved proof claims in check mode and has no `assume` operation or bypass flag. Its prover is pure Blood, deterministic and designed without an SMT solver on the production path.

## 7. Layout, ABI and backend architecture

Blood centralizes target layout in `compiler/codegen/layout.blood`, shared by backends rather than letting each emitter invent offsets. The file describes sizes, alignments, pointer widths, aggregate layouts and enum niche encodings.

The compiler includes LLVM and native assembly/development backend paths, target profiles, linker planning, C ABI classification and runtime support. The supported target table includes Linux, macOS, Windows experimental targets, Android, Apple platform static libraries, WebAssembly and WASI variants with different status levels.

This demonstrates a mature architectural separation between:
- language-level types;
- target-independent BIR;
- target layout/ABI;
- backend-specific lowering/emission;
- link and runtime support.

It does not prove every backend has identical feature coverage. Target status must be read from the target table and CI, not inferred from the presence of code.

## 8. Query engine, incremental build and cache

Blood has a large query/store architecture. Its invariants require pure tracked queries over declared reads, canonical cache keys, one owner for digest/key encoding, full-width digests, tagged/framed inputs, versioned domains and no ad-hoc persistent caches.

The compiler workflow describes an external per-user cache and a warm-store workflow. Tests and checks can reuse earlier results. The documented goal is very fast feedback on large changes.

Fi should not copy Blood's storage engine wholesale. It should first decide whether Fi needs incremental compilation, which artifacts are cacheable, what correctness guarantees are required, and how cache keys bind source, options, target, toolchain and dependencies.

## 9. Testing and performance culture

Blood's test guide describes:
- ordinary tests and test-only service providers;
- deterministic service layers;
- seeded tests and replay tokens;
- fuzzing and shrinking;
- sanitizer modes;
- property testing and differential comparison;
- model checking and reachability tracking;
- crash-cut sweeps for storage behavior.

Performance guidance says measure first, use same-machine interleaved comparisons, validate output checksums, and compare allocations/copies/instructions as well as wall time. Blood's benchmark tools support saved baselines and rival commands.

This is a strong process reference. Fi's current Fibonacci benchmark is far narrower and should not be used to claim overall performance.

## 10. Package and ecosystem model

Blood uses `package.blood`, `workspace.blood`, a lockfile, direct and transitive capability grants, pinned toolchains and a package cache. Fetched packages receive no capabilities or C-call permission by default. `allow_ffi: true` is explicitly trusted native code, not a sandbox.

Blood has hundreds of package/app/documentation paths. The repository is both compiler and ecosystem. This creates a large maintenance and security surface. Fi should define its intended standard-library and package scope before committing to a similarly broad in-tree ecosystem.

## 11. Security and trust boundaries

Important documented Blood boundaries:
- fetched package capabilities are explicit;
- C FFI is trusted native code and not sandboxed;
- package contents are lock-pinned and verified;
- untrusted keys use secure maps rather than fixed-seed maps;
- cryptography/TLS implementations are explicitly marked unaudited;
- proof checking rejects unproved claims;
- caches and build artifacts have integrity/ownership rules.

Fi's enforcement gate is a different mechanism. It must not be conflated with Blood's compile-time ownership/proof system or described as sandboxing.

## 12. What not to copy

Do not copy:
- syntax forms without their exact semantics;
- inferred origins without the place/loan/callee-summary model;
- backend details without target-layout contracts;
- incremental caches without sound key invalidation;
- broad package scope without maintenance/security budget;
- claims of maturity, speed or safety based only on repository prose.

## 13. Deep-audit follow-up

The following Blood areas remain to be read source-and-tests in depth before borrowing implementation details:
- complete `compiler/check/` and `compiler/resolve/` algorithms;
- all `compiler/own/` flow/plan/live/check passes and their 83 test files;
- full BIR and prover soundness suite;
- LLVM and native emitter lowering for each target;
- runtime allocator, string/buffer and concurrency internals;
- query/store persistence and crash-safety tests;
- package manager and dependency capability enforcement;
- LSP, lint, rewrite, CLI and release automation;
- cryptography/TLS and package-specific threat models.

The tree is inventoried; these areas are not yet marked deeply audited.
