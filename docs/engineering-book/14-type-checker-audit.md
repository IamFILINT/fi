# 14 — Type-checker audit: declarations, scopes, effects and calls

**Historical audit target:** Fi 0.6.6 source snapshot at `cb1d5e8d010918f84f51b16d7706d92bf71840c5`. The 0.6.7 mutable-binding extension is audited separately in chapter 16.  
**Primary source:** `crates/fi-typeck/src/lib.rs` (complete file read, including embedded unit tests), plus the front-end chapter and parser source.  
**Status:** implementation-level pass of the type-checker file; test execution and cross-backend semantic validation remain open.

## 1. Observed checking order

The public `check(program)` function runs these passes in order:

1. collect record names, resolve record fields, reject recursive record graphs;
2. collect function, prompt and extern signatures;
3. collect tool signatures;
4. check prompt bodies;
5. check function bodies;
6. check tool bodies;
7. check tests;
8. check optimization declarations.

This permits forward references to records/functions/prompts/tools because signatures are collected before bodies are checked. The type checker uses a stack of lexical scopes, a map of function signatures, a separate tool-signature map, and a substitution map for type variables.

## 2. Confirmed defect

### FE-TC-BUG-001 — Duplicate declarations are diagnosed but still overwrite the canonical signature

**Severity:** P1 — incorrect name resolution after a duplicate declaration.

**Evidence:**
- `collect_signatures` calls `report_declaration_conflict(&name, ...)` for functions, prompts and extern functions.
- Regardless of whether a conflict was found, it then calls `self.signatures.insert(name, Signature { ... })`.
- `collect_tools` similarly emits a duplicate-name diagnostic and then unconditionally calls `self.tool_signatures.insert(...)`.
- Therefore the duplicate declaration replaces the earlier signature in the symbol table despite the diagnostic.

**Observable consequence:** A program containing two declarations with the same name can cause calls and body checks to resolve against the later signature, even though the earlier declaration was already accepted as the first canonical declaration. This makes diagnostics and semantic analysis dependent on declaration order and can generate misleading secondary errors.

**Required owner-approved correction:** Make declaration registration atomic: if the name is already occupied or conflicts with another namespace, report the duplicate and do not replace the first registered declaration. Decide and document whether Fi uses one unified namespace for records/functions/prompts/externs/tools; current conflict checks imply broad cross-category uniqueness, but this needs a formal language rule.

**Regression matrix:**
- function/function duplicate with different parameter and return types;
- prompt/function duplicate in both source orders;
- extern/function duplicate in both source orders;
- tool/function duplicate in both source orders;
- record/function duplicate in both source orders;
- two tools with same name but different signatures;
- a valid call before and after the duplicate declaration must resolve to the first accepted declaration, while the duplicate diagnostic remains.

**Acceptance criteria:** exactly one canonical symbol remains; no later duplicate overwrites it; diagnostic spans point to the duplicate declaration; valid non-duplicate programs retain behavior.

## 3. Other type-checker behaviors requiring explicit contract

### FE-TC-OBS-001 — Record cycle detection rejects all recursive record edges

Record fields permit primitive `int`, `float`, `bool`, `str`, or declared record types. A depth-first three-state traversal rejects a back-edge as a recursive record type. Because there is no indirection/reference type in the current type model, rejecting direct and mutual recursive records is consistent with the current representation. The implementation and tests still need permutation and diagnostic-quality coverage.

### FE-TC-OBS-002 — Type-variable substitution is global to one checker instance

The checker owns one `subst: HashMap<usize, Ty>` and resolves variables recursively. The inspected current type conversion does not construct fresh `Ty::Var` values for ordinary declarations; this appears to be dormant/general-purpose infrastructure in the current language subset. Before adding inference, the owner must specify variable allocation, occurs-check policy, scheme generalization/instantiation and scope boundaries. Do not assume Hindley–Milner inference is already implemented.

### FE-TC-OBS-003 — Effect checking is direct and call-propagated

Function signatures carry declared effects. Calls require every effect listed by the callee signature; the caller records it in `used_effects`, and the final function pass diagnoses undeclared effects. Prompt/tool bodies are required to be pure. Tests are granted the current complete effect set (io, agent, ffi, py). The type checker does not infer a transitive effect row and rewrite signatures; the declared signatures are the contract.

### FE-TC-OBS-004 — Agent scope is tracked as mutable checker state

`in_agent` is toggled while checking agent/chain bodies and restored afterward. Agent builtins such as `ask`, `ask_as`, `ask_tool`, and `emit` require agent scope. The audit should verify nested agent/chain restoration and error-path behavior; the current AST walk is synchronous, but state restoration must remain correct under nested constructs.

### FE-TC-OBS-005 — Tensor type equality is exact shape equality

`Ty::Tensor(Vec<usize>)` unification reports shape mismatch when dimensions differ. Tensor literals currently infer a one-dimensional shape from element count and require float elements. `tensor_fill` requires positive integer literal dimensions and a float fill value. This is a narrow static shape model, not general rank-polymorphic or symbolic tensor typing.

### FE-TC-OBS-006 — `block_always_returns` is a syntactic approximation

Return analysis recursively searches statements and expressions for a return-like expression. It does not construct a control-flow graph or prove reachability. In particular, its `any`-based statement scan treats a return nested in any statement expression as if the entire block always returns, and the expression helper treats a return in either side of a binary expression as an always-returning expression. The language currently lacks short-circuit-aware control-flow typing here. This requires targeted tests before the checker can claim sound definite-return analysis.

**Important distinction:** This observation is not automatically a confirmed wrong-code bug. It is a correctness risk in the static approximation; codegen/runtime behavior and the intended semantics of return nested in expressions must be checked before severity is finalized.

## 4. Work package for the coding agent

**Package:** `FI-TC-SYMBOL-001`  
**Goal:** make duplicate declaration handling preserve a single canonical symbol and add regression coverage.

**Allowed files:** `crates/fi-typeck/src/lib.rs` and direct type-checker tests. Documentation may be updated only to reflect approved current behavior.  
**Forbidden:** adding type features, changing the public namespace policy without owner approval, changing effect semantics, or refactoring the entire type checker.

**Execution order:**
1. Add failing tests for the duplicate declaration matrix.
2. Identify all symbol insertion points and all namespaces they conflict with.
3. Propose the minimal atomic-registration helper and namespace rule.
4. Implement only after the owner accepts the namespace rule.
5. Run targeted type-checker tests, all front-end crate tests, then workspace tests.
6. Report exact commands, test names, exit codes, changed paths and remaining gaps.

**Package:** `FI-TC-RETURNS-002`  
**Goal:** validate definite-return behavior.

**Allowed files:** type-checker tests first; source changes require a separate approved patch.  
**Required cases:** nested block returns, return in let initializer, return in call argument, return in binary operand, return in if condition, both branches returning, one branch returning, return inside while body, statements after return. Compare checker decisions with the actual codegen/runtime behavior. Do not rewrite the analysis until semantics are agreed.

## 5. Relationship to Fi 0.6.7

The 0.6.7 release changed the local environment representation from a type-only binding to Binding { ty, mutable }, added simple assignment checking and made parameters immutable. Those changes do not remove the duplicate global declaration-registration finding in this chapter. The mutable-local slice and its tests are documented in chapter 16.

## 6. Remaining verification

This chapter does not close FI-AUD-002. Still required:
- execute every embedded lexer/parser/type-checker test and record results;
- test parser progress/recovery on malformed declarations;
- audit all AST expression forms against return analysis;
- compare short-circuit behavior across type checker, IR, VM, JIT and LLVM;
- verify effect propagation and namespace rules;
- inspect codegen for all accepted AST forms;
- add property/fuzz tests for malformed source and declaration permutations.

No CI pass is claimed by this chapter.
