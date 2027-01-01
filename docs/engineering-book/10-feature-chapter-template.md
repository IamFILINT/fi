# 10 — Feature chapter template

**Class:** required template for normative feature chapters  
**Status:** template; copy it for each feature.

A feature chapter is not ready for implementation agents until all required sections are complete or explicitly marked not applicable with a reason.

## 1. Identity and status

- Feature ID:
- Title:
- Owner:
- Status: proposal / accepted / implemented / partial / deprecated
- Version target:
- Related decisions:
- Related work packages:
- Baseline commit:

## 2. Purpose and non-goals

Explain the user problem, why Fi needs the feature, what it does, and what it explicitly does not do. State what existing Fi behavior must remain unchanged.

## 3. User-visible contract

Provide exact syntax and complete examples. Specify:
- grammar and precedence;
- declarations and visibility;
- type rules;
- evaluation order;
- mutability and value category;
- compile-time errors;
- runtime behavior;
- CLI/API behavior;
- serialization and compatibility effects.

Include examples for accepted, rejected and edge-case programs.

## 4. Formal semantics

Define terms first. Use inference rules or precise pseudocode where needed. Specify:
- preconditions;
- state transition;
- postconditions;
- observable effects;
- failure behavior;
- invariants;
- termination conditions.

No ambiguous words such as "usually", "smart", "safe", "efficient" or "automatic" without a precise definition.

## 5. Architecture placement

Show the exact pipeline:

```text
source -> token/AST -> semantic representation -> IR -> verifier -> backend/runtime
```

Identify the owning crate/module for every stage and the direction of dependencies. State which existing owners must be extended and which duplicate implementations are forbidden.

## 6. Data structures

For every struct/enum/table, specify:
- exact name and module;
- fields and types;
- field invariants;
- ownership/lifetime;
- indexing and sentinel policy;
- serialization representation;
- mutation rules;
- complexity of key operations.

Include Rust-like code for proposed internal data structures only after the architecture is accepted.

## 7. Algorithms

Every algorithm includes:
1. inputs and preconditions;
2. output and postconditions;
3. ordered phases;
4. pseudocode;
5. complexity (time and space);
6. error paths;
7. deterministic ordering requirements;
8. cancellation/timeout/resource behavior;
9. incremental invalidation behavior if relevant.

If the algorithm is adapted from Blood or another reference, explain semantic differences and why Fi's version is correct.

## 8. Diagnostics

For each diagnostic:
- stable code;
- triggering condition;
- primary and secondary spans;
- exact message/help contract;
- precedence when multiple rules fail;
- example source;
- expected rendered output;
- recovery behavior.

Never reuse a released diagnostic code for a materially different meaning.

## 9. File-level implementation plan

| Step | File | Change | API/type | Must not touch | Reason |
|---|---|---|---|---|---|

List exact paths and symbols. If paths do not yet exist, state the intended module owner and creation order. No wildcard "refactor compiler" task.

## 10. Work-package decomposition

Break the feature into atomic packages. Each package needs the complete manifest in Chapter 06. Include:
- dependency graph;
- file conflict map;
- estimated complexity and risk;
- expected code/test/doc footprint;
- resource budgets;
- owner decision dependencies;
- explicit stop conditions.

Do not invent a line-count estimate when it would be misleading. Estimate by interfaces, algorithms, files and tests; state a range and confidence.

## 11. Test matrix

List exact test IDs/names and expected outcomes for:
- positive cases;
- negative cases;
- boundary cases;
- interactions with existing features;
- malformed inputs;
- diagnostics;
- backend parity;
- platforms;
- fuzz/property/differential tests.

## 12. Commands

Give exact commands for:
- format;
- compile/check;
- unit tests;
- integration tests;
- end-to-end tests;
- differential tests;
- lint;
- benchmark;
- generated artifacts;
- cleanup.

Commands must be verified against the actual repository/toolchain. Mark environment-specific commands and expected prerequisites.

## 13. Performance and resource budget

Define:
- baseline hardware and compiler;
- asymptotic complexity;
- expected allocations and peak memory;
- worst-case input shape;
- timeouts and maximum work;
- benchmark acceptance threshold only when measurable.

## 14. Security and trust boundaries

Identify untrusted inputs, file/network/process access, FFI, unsafe code, serialization, caches, keys, credentials, sandbox assumptions and denial-of-service risks.

State explicitly what the feature does not protect against.

## 15. Compatibility and migration

Specify effects on source syntax, AST, FIBC, CLI, public Rust API, generated artifacts, package format and target platforms. Include migration tool or explicit no-migration decision.

## 16. Acceptance checklist

A feature is accepted only when:
- design decision is accepted;
- code matches the algorithm;
- all required tests pass;
- diagnostics match the contract;
- backend support is verified or explicitly rejected;
- no forbidden files changed;
- performance/security requirements pass;
- docs, examples, changelog and version map are synchronized;
- review and integration evidence are recorded.
