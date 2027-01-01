# Fi Engineering Book

> **Document class:** normative engineering reference, decision ledger, and implementation manual  
> **Status:** Foundation edition — 2027-01-01  
> **Applies to:** Fi repository  
> **Primary language:** English for machine-readable precision; Persian companion explanations may be added without changing normative clauses.

This book is the engineering source of truth for designing, implementing, testing, and maintaining Fi. It is not a feature wishlist and it is not permission for an implementation agent to invent language semantics.

The intended reader is both a human language designer and an implementation agent. A chapter must teach the subject, define the exact contract, show examples and commands, specify internal implementation, and define objective completion criteria.

## 1. Authority

The book has four document classes:

1. **Normative specification** — rules that implementations MUST obey.
2. **Decision record** — owner-approved choices, including rejected alternatives and rationale.
3. **Implementation manual** — exact algorithms, data structures, interfaces, file ownership, test plans, and bounded work packages.
4. **Tutorial/reference** — explanations, examples, commands, and operational procedures.

A document MUST identify its class and status. A proposal is not normative. A code comment or README does not override an accepted decision record.

### 1.1 Authority order

For the current implementation, executable behavior and tests on the inspected commit are evidence of what exists. For future implementation, accepted decision records and normative chapters govern.

When sources conflict:

- Current behavior: code and tests on the exact commit, then current language spec, then version map and subsystem docs.
- Future behavior: accepted decision record, then normative specification, then implementation manual.
- Roadmaps and README files never override either.

No agent may resolve a conflict by guessing. It must stop and file a blocked report with the conflicting references.

## 2. Required chapter format

Every substantive engineering chapter MUST contain the following sections, or explicitly mark a section not applicable:

1. Purpose and scope.
2. Status: implemented / partial / prototype / proposed / accepted / blocked / deprecated.
3. Normative vocabulary and definitions.
4. User-visible language or CLI contract.
5. Syntax and grammar, where applicable.
6. Static semantics and typing rules.
7. Runtime semantics and observable behavior.
8. Compiler pipeline position and data-flow.
9. Internal data structures with field-level descriptions.
10. Algorithms, in ordered steps and pseudocode.
11. Error conditions and diagnostic mapping.
12. Exact repository ownership: files, modules, APIs, and forbidden touchpoints.
13. Examples: accepted, rejected, boundary, and regression cases.
14. Commands to build, inspect, test, benchmark, and debug.
15. Test matrix and expected outcomes.
16. Performance and resource budgets.
17. Security and trust boundaries.
18. Dependencies and prerequisite decisions.
19. Work-package decomposition.
20. Acceptance criteria and evidence required.
21. Known limitations and explicitly deferred behavior.
22. References to source files, tests, and decision records.

A chapter is not implementation-ready if an agent must choose an algorithm, public syntax, semantic rule, data representation, diagnostic meaning, or cross-module API that the chapter has not specified.

## 3. Status and normative language

The words MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY are normative.

- **Observed:** verified in code or tests at a named commit.
- **Implemented:** present and tested in the current repository.
- **Partial:** works for a documented subset.
- **Prototype:** experimental behavior, not a stable contract.
- **Proposed:** design under discussion.
- **Accepted:** owner-approved design, not necessarily implemented.
- **Blocked:** cannot proceed without a named dependency or owner decision.
- **Deprecated:** retained temporarily with an explicit migration/removal plan.

Do not label a feature implemented merely because a roadmap, vision document, or syntax sketch describes it.

## 4. Book layout

| Path | Responsibility |
|---|---|
| `00-governance.md` | Authority, decision rights, change control |
| `01-repository-baseline.md` | Evidence-based inventory of Fi and Blood |
| `02-agent-execution.md` | Agent roles, work-package contracts, isolation and stop rules |
| `03-compiler-architecture.md` | Current Fi pipeline and architecture constraints |
| `decisions/` | Owner decision records |
| `language/` | Syntax, grammar, types, effects, ownership, safety |
| `compiler/` | Front end, IR, optimization, code generation |
| `runtime/` | VM, memory, allocation, concurrency, host interface |
| `backends/` | Cranelift, LLVM, native targets, WASM |
| `stdlib/` | Standard-library design and implementation |
| `ecosystem/` | Packages, build, FFI, tooling |
| `verification/` | Tests, diagnostics, fuzzing, formal and differential checks |
| `work-packages/` | Atomic implementation contracts |
| `appendices/` | Glossary, command index, references, compatibility tables |

## 5. Implementation-readiness gate

A feature may enter implementation only when:

- Its semantics are accepted.
- Dependencies and public interfaces are fixed.
- Its implementation algorithm is specified.
- Data structures and invariants are specified.
- File ownership and allowed changes are explicit.
- Tests include positive, negative, boundary, and regression cases.
- Diagnostics and failure behavior are defined.
- Performance/security requirements are measurable.
- Work packages have bounded scope and stop conditions.

If any condition is false, the next task is specification work, not coding.

## 6. No silent redesign

Current Fi syntax and behavior are not disposable merely because a future draft suggests alternatives. The indentation-based syntax described in `docs/VISION.md` and `docs/SYNTAX_DRAFT.md` is not automatically accepted. No parser migration, syntax replacement, bytecode break, or public API redesign may be implemented without a specific owner-approved decision and migration plan.

Existing agent, prompt, tool, tensor, trace, and enforcement behavior must be inventoried and protected during systems-language development unless an explicit decision changes it.

## 7. Research method

Blood is a reference implementation, not an authority. For each candidate capability:

1. Read its normative docs and implementation guide.
2. Locate the implementation owner and tests in Blood.
3. Record what Blood actually implements versus what it documents as target work.
4. Inspect Fi's corresponding code and tests.
5. Identify semantic differences and constraints.
6. Propose at least one Fi-specific design.
7. Record trade-offs and alternatives.
8. Obtain owner approval.
9. Write implementation-ready chapters and work packages.
10. Only then assign coding agents.

Do not copy Blood code or assume Blood's semantics are automatically suitable for Fi.

## 8. Change control

Any change to a normative chapter MUST include:
- a decision record or a reference to an existing accepted decision;
- updated examples and tests;
- updates to affected implementation work packages;
- a compatibility/versioning impact statement;
- a review of dependent chapters.

Every implementation PR MUST cite the relevant chapter and work-package ID. A PR that implements an undocumented semantic choice is out of scope even if its tests pass.

## 9. Completion definition

The book is complete for a feature only when the feature is fully specified and the implementation can be performed without open design decisions. The entire book is complete only when every v1 feature has a normative chapter, a verified implementation plan, and traceable acceptance evidence.

The book is expected to grow substantially. Line count is not a goal. Completeness, internal consistency, testability, and absence of implementation ambiguity are the goals.
