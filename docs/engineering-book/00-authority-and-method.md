# 00 — Authority, decisions, and audit method

**Class:** normative process  
**Status:** accepted process rules  
**Scope:** every Fi language, compiler, runtime, tooling, and ecosystem change.

## 1. Decision rights

The language owner retains final authority over product scope, language identity, syntax, type rules, memory model, safety guarantees, public APIs, compatibility, runtime behavior, standard-library policy, and architectural trade-offs.

A specification editor researches and writes precise proposals. It may recommend a design but cannot accept it.

A coding agent implements accepted specifications. It cannot create public semantics or change architecture merely because the code is easier that way.

A reviewer checks conformance, evidence, scope, tests, security boundaries, and integration risk. Passing CI is necessary where required, but is not sufficient for acceptance.

## 2. Normative vocabulary

- **MUST / MUST NOT:** mandatory requirement.
- **SHOULD / SHOULD NOT:** default requirement; deviation needs a written reason.
- **MAY:** permitted option.
- **Current:** verified behavior in the inspected Fi version.
- **Target:** desired future capability.
- **Proposal:** unresolved design candidate.
- **Accepted:** owner-approved specification.
- **Ready:** implementation package has no unresolved semantic or architectural decisions.

## 3. Source authority

For statements about what Fi currently does, use evidence in this order:
1. source and tests at the exact baseline commit;
2. current language spec and versioning document;
3. subsystem documentation and CI;
4. README and roadmap prose.

For future behavior:
1. accepted decision records;
2. normative feature specifications;
3. implementation manuals and work-package contracts;
4. non-normative tutorials and examples.

A roadmap, Vision draft, syntax sketch, issue, or agent suggestion never overrides accepted semantics.

## 4. Conflict procedure

When source, tests, docs, examples, or generated artifacts disagree:
1. record exact commit, paths, symbols, and test names;
2. label each statement observed/current/proposed/stale;
3. determine whether the conflict affects user-visible behavior, semantics, or implementation only;
4. stop dependent coding work;
5. present alternatives and consequences;
6. obtain owner decision;
7. update the source-of-truth chapter and tests.

Do not silently normalize contradictions.

## 5. Decision records

Use `decisions/NNNN-short-title.md`. Every record contains:
- ID, title, status, owner and date;
- problem and constraints;
- invariants that must remain true;
- alternatives considered;
- detailed consequences and costs;
- chosen option and rationale;
- rejected alternatives and reasons;
- syntax/API/ABI/bytecode/compatibility impact;
- affected chapters, files, tests and work packages;
- open follow-ups.

Status transitions are `proposed → accepted` or `proposed → rejected`. Superseding an accepted decision requires a new record; never rewrite history without trace.

## 6. Implementation readiness gate

A feature is not ready for code until all are true:
- language semantics are accepted;
- public syntax and API are fixed;
- type-checking and runtime behavior are specified;
- algorithm and data structures are specified;
- invariants and failure modes are explicit;
- compiler pipeline and module ownership are fixed;
- file allowlist and forbidden touchpoints are stated;
- diagnostics are allocated and specified;
- tests and expected outcomes are enumerated;
- performance, memory and platform requirements are measurable;
- dependencies are completed or stable;
- work packages are bounded and independently reviewable.

If any item is missing, the next task is research or specification, not implementation.

## 7. Audit method

An audit must distinguish repository inventory from code review. For each subsystem:
1. inventory files and owners;
2. read architecture docs and local instructions;
3. inspect entry points, core data types and invariants;
4. trace producer → representation → consumer → runtime/backend;
5. inspect positive, negative, boundary and regression tests;
6. inspect CI commands and supported platforms;
7. compare documentation claims to source and tests;
8. record findings with confidence and evidence;
9. record unknowns rather than filling gaps with assumptions.

The Blood repository is large. Its full tree is inventoried, but a subsystem is only marked deeply audited after its implementation and test paths have been inspected. A README-only review is never called a full code audit.

## 8. Change control

Every implementation PR cites a book chapter, accepted decision, and work-package ID. Any semantic change updates the specification, examples, diagnostics, tests, compatibility notes and implementation contract in the same change.

No agent may:
- invent syntax or semantics;
- introduce duplicate parsers, type checkers, IRs, caches or runtimes;
- add unapproved dependencies;
- broaden a package into adjacent work;
- silently change FIBC or public APIs;
- delete current functionality to simplify a backend;
- claim tests or benchmarks were run without evidence;
- use unbounded retries or polling;
- merge directly into the default branch.

## 9. No separate master prompt

The Engineering Book is the single shared authority. There is no need for a second master prompt that duplicates it. A task prompt should contain only:
- package ID;
- chapter and decision references;
- baseline SHA and branch;
- allowed files;
- exact commands;
- stop conditions;
- required completion report.

If a task prompt conflicts with the book, the book wins.
