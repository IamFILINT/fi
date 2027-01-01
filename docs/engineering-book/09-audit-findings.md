# 09 — Audit findings and contradictions

**Current audit baseline:** Fi main `9b787ff916860bdec5c8cbe72953e9c98e69adc1` (0.6.7); historical findings identify their 0.6.6 evidence explicitly. Blood dev `c36ec4587dc838f9a89a657fc2cf1d967a7ba63e`.  
**Status:** findings below are verified from inspected source/docs; uninspected subsystems remain open.

Severity:
- **P0:** blocks safe implementation or invalidates a core claim.
- **P1:** must be resolved before the affected subsystem is expanded.
- **P2:** documentation/quality issue with bounded impact.
- **OBS:** important architecture fact, not necessarily a defect.

## 1. Fi findings

### FI-DOC-001 — Current syntax sources disagree
**Severity:** P1  
**Evidence:** `docs/spec.md`, `crates/fi-lexer/src/lib.rs`, and `crates/fi-parser/src/lib.rs` describe/implement brace-delimited blocks and semicolon-terminated statements. `docs/SYNTAX_DRAFT.md` calls the current prototype indentation-based while its own examples still use braces, and proposes additional syntax not present in the parser. `docs/VISION.md` proposes indentation-based blocks as a direction.

**Impact:** An agent could implement an incompatible parser based on the draft.

**Required resolution:** Owner decision D-001; clearly label current grammar, target grammar and migration policy. No syntax implementation before acceptance.

### FI-DOC-002 — Error-as-value principle is not the current public type model
**Severity:** P1  
**Evidence:** README design principles say "No null, no partial functions. Every value is total; errors are values." Current `docs/spec.md` does not define public `Result`/Option/error-union types; runtime failures are reported as `R####` diagnostics. The version map describes runtime VM failures as diagnostics.

**Impact:** The slogan can be mistaken for an implemented guarantee. It also leaves the future error model undecided.

**Required resolution:** Rewrite the current README wording or explicitly classify it as a target principle; owner decision D-004 defines the future error semantics.

### FI-DOC-003 — Effect diagnostic text is stale relative to the effect enum and interop
**Severity:** P1  
**Evidence:** `fi-syntax::Effect` includes `Io`, `Agent`, `Ffi`, and `Py`. `docs/INTEROP.md` and current CLI behavior use `ffi` and `py`. The diagnostic catalogue text for `E0402` says the available effects are only `io` and `agent`.

**Impact:** Users and agents may receive incorrect guidance for a valid effect.

**Required resolution:** Audit all E0402 creation sites and diagnostic catalog/versioning docs; preserve released diagnostic code identity but correct its help text in a documented compatible patch or introduce a new diagnostic if meaning changes.

### FI-DOC-004 — Agent features are current core syntax but Vision proposes de-emphasizing them
**Severity:** P1  
**Evidence:** Current lexer/parser/AST/spec implement `agent`, `prompt`, `chain`, `tool`, and `ask*`. Vision says agent/model keywords should not be mandatory core syntax in the initial systems-language scope and suggests moving them toward tooling/libraries.

**Impact:** Core language identity and long-term compatibility are unresolved.

**Required resolution:** Owner decision D-011. Preserve current behavior until an approved compatibility plan exists.

### FI-DOC-005 — Interop roadmap status is not uniformly current
**Severity:** P2  
**Evidence:** `docs/INTEROP.md` contains both prototype-on-main descriptions and earlier phase-plan wording that says to add syntax/runtime work. `docs/VERSIONING.md` has planned/in-progress labels beside current implementation status.

**Impact:** Agents may repeat already-completed work or assume planned capabilities exist.

**Required resolution:** Convert the interop document into explicit Current / Partial / Planned sections and cross-check every item against code and CI.

### FI-ARCH-001 — FIBC is a central stack-machine contract
**Severity:** OBS  
**Evidence:** `fi-ir` defines `Value`, `Op`, `Function`, `Program`, magic `FIBC` and format version 3. `fi-codegen` lowers AST to this representation; VM/JIT/LLVM consume it.

**Impact:** Opcode changes can affect serialization, VM, JIT, LLVM, disassembly and standalone execution.

**Required work:** FI-AUD-003 must inventory every opcode and its semantics, encoding, verifier checks, backend support and tests before new systems-language instructions are added.

### FI-ARCH-002 — Backend support is not uniform
**Severity:** OBS  
**Evidence:** Native roadmap and AI docs describe VM as broadest, Cranelift as subset with fallback, LLVM AOT as subset that rejects unsupported programs. Some JIT operations are Unix-only.

**Impact:** VM success is not evidence of JIT/LLVM support. Silent fallback can make JIT tests misleading.

**Required work:** Build a machine-readable opcode-by-backend support matrix and test whether a given run actually used native code.

### FI-ARCH-003 — Large implementation modules need ownership and change-coupling study
**Severity:** P2  
**Evidence:** major Fi source modules include typeck (~79.5 KB), VM (~99.7 KB), JIT (~133.4 KB), LLVM (~124.4 KB), CLI (~57.9 KB), enforcement (~43.8 KB), codegen (~29.3 KB).

**Impact:** Large modules may increase review and integration cost, but size alone does not prove poor architecture.

**Required work:** map function ownership, call graph, duplicated logic and test locality before splitting files.

### FI-SEC-001 — Enforcement is not a sandbox
**Severity:** P1 if used as security boundary  
**Evidence:** `ENFORCEMENT_PLAN.md` explicitly says local enforcement does not prevent editing files, invoking other tools or bypassing the command; local no-key mode is not a cryptographic trust boundary; native/Python interop is not sandboxed. The audit ledger is hash-chained but not signed and can be deleted locally.

**Impact:** Do not claim that enforcement contains an agent or protects against a malicious local actor.

**Required resolution:** Keep local validation, CI authority and OS sandboxing as separate layers.

### FI-TEST-001 — Current benchmark is a narrow smoke benchmark
**Severity:** P2  
**Evidence:** `fi-jit/examples/bench.rs` uses recursive integer and float Fibonacci, checks VM/JIT result equality, and times VM run, JIT compile and JIT run. It does not establish representative systems-language performance.

**Impact:** No general C++/Rust/Blood performance claims can be derived from it.

**Required work:** benchmark suite with arithmetic, allocation, strings, collections, calls, FFI, compile time, code size and realistic programs.

### FI-FE-001 — Malformed function header can trap the parser in a non-progress loop
**Severity:** P1  
**Evidence:** In `crates/fi-parser/src/lib.rs`, `Parser::program` repeatedly dispatches on the current top-level token; `Parser::expect` emits a diagnostic without consuming a mismatched token; and `ident`, `params`, `type_ref`, and `block` can return without advancing. For token sequence `fn fn EOF`, the first `fn` is consumed, but the second remains current through the failed name/parameter/return-type/body productions. The top-level loop then dispatches on that same second `fn` indefinitely.

**Impact:** A malformed source file can hang the compiler instead of returning diagnostics. This is a parser availability defect and must be fixed before agents rely on robust error recovery.

**Required resolution:** Add a minimal regression test and parser progress invariant. Recovery must be production-aware and preserve the next valid top-level declaration. Do not blindly advance inside the generic `expect` helper.

### FI-FE-002 — Signed 64-bit minimum literal is rejected by positive-token lexing
**Severity:** P1  
**Evidence:** `lex_number` parses the digit sequence as `i64`; unary minus is a separate token handled later by `unary_expr`. Therefore the magnitude in `-9223372036854775808` is rejected as larger than `i64::MAX` before unary negation can form `i64::MIN`.

**Impact:** The declared signed 64-bit integer domain is not fully expressible in source code.

**Required resolution:** Define and test the minimum-literal rule without weakening overflow diagnostics for out-of-range positive literals.

### FI-FE-003 — Tensor dimension conversion is host-width-dependent
**Severity:** P1 for cross-platform language guarantees  
**Evidence:** `TypeKind::Tensor` stores dimensions as `Vec<usize>`; `Parser::type_ref` accepts positive `i64` dimensions and casts them to `usize` without `try_from` or an explicit language-level maximum.

**Impact:** A dimension accepted on a 64-bit host can truncate on a 32-bit host, so the accepted type syntax is not target-independent.

**Required resolution:** Define a target-independent dimension bound and use checked conversion; add tests for the maximum and one-past-maximum on supported target widths.

### FI-TC-001 — Duplicate declarations overwrite the first signature after emitting an error
**Severity:** P1  
**Evidence:** `crates/fi-typeck/src/lib.rs`: `collect_signatures` calls `report_declaration_conflict` and then unconditionally inserts into `self.signatures`. `collect_tools` similarly diagnoses duplicate tool names and then unconditionally inserts into `self.tool_signatures`.

**Impact:** Later duplicate declarations replace the first accepted signature, so calls and body checking can resolve against a declaration that has already been rejected diagnostically. This undermines deterministic name resolution and can create cascaded or misleading type errors.

**Required resolution:** Define the unified namespace rule and make registration atomic: preserve the first accepted symbol and do not overwrite it after a duplicate diagnostic. Regression tests must cover function/function, prompt/function, extern/function, tool/function and record/function conflicts in both declaration orders.

### FI-TC-002 — Definite-return analysis is syntactic and may over-approximate return paths
**Severity:** P1 pending semantic confirmation  
**Evidence:** `block_always_returns` uses `any` across statements; `expr_always_returns` propagates a return found in either binary operand, any call argument, or a tensor/record field as if the containing expression always returns.

**Impact:** A return nested in an expression that is not guaranteed to execute can be treated as proving that the enclosing block returns. Whether this becomes a wrong-code defect depends on accepted return semantics and codegen behavior.

**Required resolution:** Build a return-analysis test matrix and compare the checker result with generated control flow. Do not label this sound or unsound until the semantics and backend lowering are checked.

### FI-VM-001 — NaN comparisons incorrectly treat unordered as equal
**Severity:** P1  
**Evidence:** Current VM float ordering converts partial_cmp(None) to Ordering::Equal. Consequently <= and >= return true when either operand is NaN, unlike IEEE-754 ordered comparison semantics. Full source audit: chapter 15.

**Required resolution:** approve/document float comparison semantics; implement explicit unordered handling and cross-backend regression tests.

### FI-VM-002 — Integer overflow contract is inconsistent
**Severity:** P1  
**Evidence:** VM integer add/sub/mul/neg wrap, while division/remainder overflow returns R0014. The public specification does not fully define this split. Chapter 15.

**Required resolution:** owner-approved arithmetic semantics and VM/JIT/LLVM boundary tests.

### FI-VM-003 — Boolean operators are eager
**Severity:** P1  
**Evidence:** Codegen evaluates both operands and emits Op::And/Op::Or; VM combines already-evaluated values. The public spec does not state evaluation order or short-circuit behavior. Chapter 15.

**Required resolution:** owner decision plus side-effect-sensitive tests. Do not silently import Rust semantics.

### FI-VM-004 — FIBC is not independently verified before VM execution
**Severity:** P1 for untrusted bytecode  
**Evidence:** Decoder validates framing and selected structure but no complete control-flow/stack verifier was found. VM has local runtime checks, not a complete pre-execution verifier. Chapter 15.

**Required resolution:** define a verifier for jumps, stack joins, slots, calls, returns, tensor and opcode invariants; fuzz it independently.

### FI-VM-005 — VM resource budgets do not bound memory or external-call time
**Severity:** P1 for untrusted execution  
**Evidence:** A 10,000,000-instruction budget exists; tensor element multiplication is checked; explicit quotas for heap growth, tensor allocations, stack/frames and Python call duration were not found. Chapter 15.

**Required resolution:** define memory, recursion, tensor and interop time budgets.

### FI-VM-006 — FFI/Python gates are not process isolation
**Severity:** P0 if claimed as sandbox  
**Evidence:** FFI executes native code in-process after dlopen/dlsym. Python runs a subprocess with ordinary process permissions. Library/module allowlists are permission gates, not OS sandboxes. Chapter 15.

**Required resolution:** preserve the explicit trusted-code boundary and require OS-level isolation for hostile code.

### FI-CG-001 — Slot allocation can saturate and alias
**Severity:** P1  
**Evidence:** codegen uses a u16 slot counter and saturating_add. No explicit front-end limit for simultaneously allocated slots was found. After u16::MAX, further allocation returns the same slot. Chapter 18.

**Required resolution:** checked limit and source diagnostic.

### FI-CG-002 — Call argument count narrows to u16
**Severity:** P1  
**Evidence:** codegen casts args.len() to u16 for Op::Call without a checked bound. Chapter 18.

**Required resolution:** reject excess arguments before encoding.

### FI-CLI-001 — JIT fallback reporting is unreachable in the run path
**Severity:** P1  
**Evidence:** the JIT attempt is gated by !trace, but compilation failure is reported only if trace. Unsupported programs skip JIT and run VM without a notice. Chapter 18.

**Required resolution:** expose actual backend selection and test fallback paths.

### FI-BE-001 — LLVM AOT integer division lacks VM/JIT failure guards
**Severity:** P1  
**Evidence:** VM returns R0005 for division by zero and R0014 for i64::MIN / -1. JIT emits explicit guards. LLVM AOT lowers integer division/remainder directly to signed LLVM division/remainder without equivalent checks. Chapter 17.

**Required resolution:** align failure behavior and add boundary differential tests.

### FI-BE-002 — LLVM AOT float division/remainder by zero diverges
**Severity:** P1  
**Evidence:** VM and JIT reject a zero float divisor; LLVM AOT emits fdiv/frem without an equivalent zero guard. Chapter 17.

**Required resolution:** approve a float-zero contract and implement it identically across backends.

### FI-BE-003 — NaN <= and >= are true across current backends
**Severity:** P1  
**Evidence:** VM maps unordered partial_cmp to Equal; JIT and LLVM invert ordered >/< comparisons. This makes <= and >= true for NaN. Chapter 17.

**Required resolution:** approve IEEE-754 comparison behavior and add shared backend tests.

### FI-BE-004 — JIT and LLVM have intentionally different opcode subsets
**Severity:** OBS  
**Evidence:** JIT excludes unit constants, Trace, CallPy and tensors; LLVM supports unit constants and treats Trace as a no-op, but does not lower CallPy or tensors. Chapter 17.

**Required resolution:** keep an explicit support matrix and test actual backend execution/fallback.

### FI-M4-001 — 0.6.7 adds mutable locals only
**Severity:** OBS  
**Evidence:** main commit 9b787ff adds let mut, simple identifier assignment, a mutable flag in the AST/type-checker binding, Store-based codegen, an ownership example and CI checks. References, raw pointers and borrow checking remain planned.

**Impact:** M4 has started but Fi does not yet have a borrow checker or a complete ownership/memory-safety model. See chapter 16.

### FI-M4-002 — Codegen slot counter saturates at u16
**Severity:** P1 pending bound audit  
**Evidence:** fi-codegen allocation uses saturating_add on a u16 slot counter. If no earlier hard limit prevents more than 65,535 local/temporary slots, subsequent allocations can reuse slot 65,535.

**Required resolution:** verify parser/type-checker limits and add a checked diagnostic before slot exhaustion if no limit exists. Do not silently widen FIBC slots without a format compatibility review.

## 2. Blood findings

### BLOOD-STATUS-001 — Blood is explicitly pre-alpha
**Severity:** OBS  
**Evidence:** README says early pre-alpha and no backward compatibility before 1.0. Windows x86-64 is experimental; several cryptography/TLS implementations are explicitly unaudited.

**Impact:** Blood is a strong research reference, not a stable semantic standard. This finding is refreshed against dev commit c36ec4587dc838f9a89a657fc2cf1d967a7ba63e.

### BLOOD-OWN-001 — Ownership semantics are much richer than a simple borrow flag
**Severity:** OBS  
**Evidence:** ownership spec defines place-sensitive rules, inferred origins, last-use loans, field sensitivity, call mutation summaries, partial moves, region escape, view-bearing aggregates and closure restrictions. Rule 15 (capturing closures stored) is documented as design/not built.

**Impact:** Fi must not claim Blood parity by implementing only immutable/mutable references and a basic alias check.

### BLOOD-PROVE-001 — Prover is a verifier, not a general theorem prover
**Severity:** OBS  
**Evidence:** `compiler/prove/README.md` calls it a certificate-checking verifier, documents structural/domain/ownership checks, rejects unproved claims and says no SMT is used in the production prover/CI path.

**Impact:** Fi's future verification chapter must distinguish static proof checking, abstract interpretation, property testing and formal theorem proving.

### BLOOD-ARCH-001 — Canonical subsystem ownership is a strong invariant
**Severity:** OBS  
**Evidence:** `docs/invariants.md` maps each concern to a canonical owner and forbids duplicate parsers, analyses, caches and ad-hoc digest/key implementations.

**Impact:** Adopt the governance principle in Fi, but define Fi's owners rather than copying Blood's directory layout.

### BLOOD-TEST-001 — Test volume is substantial but is not a quality metric by itself
**Severity:** OBS  
**Evidence:** recursive tree inventory shows large compiler test counts (for example 175 files under check and 83 under own); docs describe replay, property tests, model checking and differential verification.

**Impact:** Fi should borrow test methods and coverage mapping, not use raw test-file counts as acceptance criteria.

### BLOOD-SEC-001 — Capability grants are explicit, but FFI remains trusted native code
**Severity:** OBS  
**Evidence:** `docs/blood-defaults.md` says fetched packages receive no capabilities by default and `allow_ffi: true` runs trusted native code with the program's rights; it is not a sandbox.

**Impact:** Fi's future package manager must separate capability declaration from actual OS isolation.

## 3. Open audit findings

The following require deeper source/test review:
- FIBC decoder: all count/length/jump/slot bounds and malformed input behavior;
- VM: stack/frame invariants, recursion depth, arithmetic overflow, allocation failure and trace determinism;
- JIT/LLVM: every opcode, host call ABI, ownership of allocated strings/records, cleanup paths and unsupported-operation behavior;
- enforcement: parser robustness of problem/proof/approval/history files, cryptographic comparisons and filesystem race behavior;
- type checker: inference termination, duplicate declarations, recursive records, effect propagation and error recovery;
- Blood ownership: full dataflow equations, convergence bounds, complexity and every refusal/acceptance regression test;
- Blood prover: soundness of each abstract domain and verifier invariant;
- Blood runtime: allocator, string/buffer representation, drop/unwind, concurrency and platform-specific code;
- Blood package manager and trust policy;
- Blood query/store cache correctness and crash recovery;
- all other Blood apps/packages, which are not part of Fi's core systems-language parity target unless selected.

## 4. Finding closure

A finding closes only when:
- exact source and tests are identified;
- root cause or design conflict is understood;
- owner decision is recorded where needed;
- correction is implemented or explicitly deferred;
- regression test exists where behavior is involved;
- docs and version map are updated;
- evidence is linked in the final report.
