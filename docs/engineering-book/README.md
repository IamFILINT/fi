# Fi Engineering Book

**Edition:** 2.0 — repository audit baseline  
**Audit snapshot:** 2027-01-01  
**Normative language:** English source of truth; Persian explanatory edition may accompany it.  
**Status:** audit and architecture baseline. Feature-specific implementation chapters become normative only after owner approval.

This book is the single engineering authority for Fi design and implementation. It replaces the previous roadmap-style document. It is written for language owners, reviewers, and coding agents. A coding agent must be able to implement a ready work package without inventing language semantics or architecture.

## Start here

1. Read [authority and method](00-authority-and-method.md).
2. Read the [repository audit snapshot](01-audit-snapshot.md).
3. Read the [current Fi language contract](02-fi-current-language.md).
4. Read the [Fi implementation anatomy](03-fi-implementation-anatomy.md).
5. Read the [Blood architecture study](04-blood-architecture-study.md).
6. Read the [comparative gap analysis](05-comparative-gap-analysis.md).
7. Follow the [agent execution contract](06-agent-execution.md).
8. Use the [verification and benchmark rules](07-verification-and-benchmarks.md).
9. Track sequencing in the [engineering work map](08-engineering-work-map.md).
10. Review the [audit findings](09-audit-findings.md).
11. Use the [feature chapter template](10-feature-chapter-template.md) for every new specification.
12. Track deep-audit closure in the [audit coverage ledger](11-audit-coverage.md).
13. Read the [FIBC v3 codec and VM boundary audit](12-fibc-format-audit.md).
14. Read the [front-end source audit](13-front-end-audit.md).
15. Read the [type-checker audit](14-type-checker-audit.md).
16. Read the [VM runtime audit](15-vm-runtime-audit.md).
17. Read the [Fi 0.6.7 mutable-local milestone audit](16-fi-067-mutable-locals.md).
18. Read the [JIT and LLVM backend source audit](17-native-backend-audit.md).
19. Read the [codegen, CLI and enforcement audit](18-codegen-cli-enforcement-audit.md).

## Agent entry point

Before auditing or changing documentation, give the agent [AGENT-AUDIT-INSTRUCTIONS.md](AGENT-AUDIT-INSTRUCTIONS.md) and require it to read this entire book. The instruction file authorizes an independent audit and documentation corrections only; it does not authorize source implementation.

## Authority

This book is the canonical design and implementation reference. It does not automatically promote every current behavior or draft into future language semantics.

- **Observed** means verified in source, tests, or repository metadata at the stated commit.
- **Current contract** means behavior Fi 0.6.7 documents as present.
- **Proposal** means a candidate design, not approved.
- **Accepted** means explicitly approved by the language owner.
- **Implemented** means code exists and required tests demonstrate it.
- **Partial** means only a declared subset is supported.
- **Not implemented** means no implementation evidence was found.
- **Unknown** means not yet audited sufficiently.

If a statement in this book conflicts with current source or an accepted decision, stop and record the conflict. Never resolve it by guessing.

## Book rules

Every feature chapter must define:
- exact user-visible syntax and CLI/API behavior;
- static and runtime semantics;
- algorithms and ordered execution steps;
- data structures, fields, invariants and ownership;
- compiler pipeline placement and module boundaries;
- exact files and public/private APIs;
- diagnostics and error behavior;
- positive, negative, boundary, regression and differential tests;
- performance and resource budgets;
- dependencies, forbidden changes and rollback strategy;
- atomic work packages and acceptance evidence.

A chapter without these elements is not ready for coding agents.

## Current repository facts

The inspected Fi baseline is `IamFILINT/fi` branch `main`, commit `9b787ff916860bdec5c8cbe72953e9c98e69adc1`, release 0.6.7.

The inspected Blood baseline is `anomalyco/blood` branch `dev`, commit `c36ec4587dc838f9a89a657fc2cf1d967a7ba63e`. Blood describes itself as early pre-alpha and explicitly disclaims pre-1.0 backward compatibility.

These are dated snapshots. Fi 0.6.7 adds the first M4 mutable-local slice; Blood's dev branch has also advanced. Refresh both repositories before issuing implementation work.

## What this edition is and is not

This edition records repository evidence, architecture constraints, comparison findings, and the execution protocol. It does **not** pretend that every future feature (ownership, generics, modules, package manager, self-hosting, etc.) already has a fully approved Fi design. Such chapters are authored in sequence and become implementation-ready only after owner decisions are recorded.

There is no separate master prompt. Agents receive the relevant chapter plus a work-package manifest. The book is sufficient as the shared authority; a small task-specific prompt may only point to those materials and may not restate or override them.
