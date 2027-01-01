# 00 — Governance and decision rights

> **Class:** normative process  
> **Status:** accepted process foundation  
> **Scope:** all Fi design and implementation work performed under this book.

## 1. Roles

### 1.1 Language owner

The repository owner is the final authority for:
- language identity and product scope;
- syntax and public semantics;
- memory model and safety guarantees;
- compatibility and breaking changes;
- public APIs and standard-library policy;
- acceptance of architectural trade-offs;
- promotion of proposals to accepted decisions.

Implementation agents MUST NOT assume these rights.

### 1.2 Specification editor

The specification editor converts owner decisions and verified repository facts into precise documents. The editor may identify contradictions, research alternatives, and recommend designs. The editor MUST label recommendations as proposals until approved.

### 1.3 Implementation agent

An implementation agent writes code strictly within an accepted work package. It may make local mechanical choices only when the package explicitly delegates them and the choices cannot alter public semantics, cross-module contracts, security properties, or architecture.

### 1.4 Reviewer/integrator

The reviewer checks conformance to the book, scope boundaries, tests, diagnostics, API compatibility, and integration safety. Passing CI alone is not acceptance.

## 2. Decision classes

| Class | Examples | Who decides |
|---|---|---|
| Product | target users, v1 scope, language identity | Owner |
| Language semantics | ownership, mutability, evaluation order, type inference | Owner |
| Public surface | syntax, keywords, CLI/API contracts | Owner |
| Architecture | IR boundaries, backend contract, runtime model | Owner after technical proposal |
| Security | unsafe boundary, FFI policy, sandbox claims | Owner after explicit threat analysis |
| Local implementation | private helper naming, loop structure within fixed algorithm | Agent, if delegated |
| Mechanical | formatting, generated tables, routine refactors | Agent, within package scope |

An agent may recommend a decision but may not mark it accepted.

## 3. Decision record format

Every non-trivial design decision lives in `decisions/NNNN-short-title.md` and contains:

- ID and title.
- Status: proposed / accepted / rejected / superseded.
- Date and decision owner.
- Problem statement.
- Constraints and invariants.
- Options considered.
- Detailed consequences and trade-offs.
- Chosen option and rationale.
- Alternatives rejected and why.
- Compatibility and migration impact.
- Affected chapters, modules, tests, and work packages.
- Open follow-up questions.

A decision is accepted only after explicit owner approval. Silence, a passing build, or an agent's assertion is not approval.

## 4. Proposal procedure

1. Agent/editor identifies an unresolved decision.
2. It writes a bounded research note with repository evidence.
3. It presents options, consequences, and a recommendation.
4. Work packages depending on the decision remain blocked.
5. Owner selects or requests further research.
6. Editor records the accepted decision and updates dependent chapters.
7. Integrator verifies that no contradictory proposal remains marked normative.

## 5. Conflict handling

When a chapter, source file, test, README, or roadmap disagrees:
- preserve the exact references and commit IDs;
- classify each statement as observed, normative, proposed, or stale;
- do not silently choose one;
- stop implementation if the conflict affects semantics or public behavior;
- resolve through an owner decision or correction to the relevant document.

## 6. Design freeze

A feature is frozen for implementation when its public and internal contracts are accepted. During implementation, agents may discover defects or impossible assumptions. They must report them; they must not quietly redesign the contract.

A proposed change after freeze requires:
1. a change request;
2. impact analysis;
3. owner approval;
4. updated specification;
5. updated package and test plan.

## 7. Version and compatibility control

Fi is currently pre-1.0. This does not grant agents permission to break APIs casually. The current `docs/VERSIONING.md` governs the existing release contract. Future language redesigns require explicit versioned decisions.

Every proposed breaking change must identify:
- affected source programs and examples;
- affected FIBC format and readers/writers;
- affected diagnostics and CLI output;
- affected backends and FFI;
- migration tooling or an explicit decision not to provide it;
- release/version increment.

## 8. Documentation quality gate

A chapter MUST distinguish:
- facts verified in code;
- current public contract;
- accepted future contract;
- unresolved proposal;
- implementation status.

A chapter MUST NOT use vague acceptance phrases such as "works correctly", "supports ownership", "fast", or "production-ready" without measurable definitions and evidence.

## 9. Prohibited agent behavior

Agents MUST NOT:
- invent syntax or semantics;
- broaden the work package;
- add a second parser/type checker/IR/runtime to avoid extending the canonical owner;
- add fallback behavior not specified by the contract;
- delete or rewrite existing behavior without explicit permission;
- modify unrelated files;
- introduce dependencies without approval;
- claim tests or benchmarks were run when they were not;
- retry the same failing command indefinitely;
- hide unsupported cases behind silent success;
- mark a proposal accepted.

## 10. Stop conditions

Stop and report immediately when:
- a required decision is open;
- the target branch or baseline changed unexpectedly;
- a file outside the allowlist must change;
- an API contract is inconsistent;
- a test exposes a pre-existing failure that blocks meaningful verification;
- build/test commands exceed the package's stated time or resource budget;
- the same failure persists after the defined retry allowance;
- the task would require a public semantic change.

The report must state the exact blocker, evidence, attempted bounded actions, and the smallest owner decision needed.
