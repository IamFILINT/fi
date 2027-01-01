# Agent Audit Instructions

**Authority:** Read the complete [Engineering Book](README.md) before doing any work. This file is a task entry point and does not override the book.

## Mission

Perform an independent, evidence-based audit of the current Fi and Blood repositories against the Engineering Book. The first task is verification and correction of the book, not implementation.

## Required sequence

1. Read every chapter in this directory, including the audit coverage ledger, findings register, feature chapter template and all source-audit chapters.
2. Inspect the latest default branches of `IamFILINT/fi` and `anomalyco/blood`. Record the exact commit SHA, branch and date for every inspected baseline.
3. Re-verify every material finding in the book against current source. For each finding, record the exact path, line range, relevant symbol/function, observed behavior and whether it is confirmed, fixed, regressed, stale or inconclusive.
4. Verify claims about tests and CI from workflow definitions and actual run results separately. Reading a test or workflow is not evidence that it passed. Never claim a test, build, benchmark or CI run succeeded unless you actually ran it and captured the result.
5. Audit for missing coverage, contradictory statements, stale links, incorrect file paths, unsupported claims and inconsistencies between the book, source, examples and tests.
6. Review Blood's architecture and implementation evidence independently. Do not extrapolate from README descriptions or a tree inventory to claim that all source has been audited.
7. Update the audit coverage ledger and findings register with evidence-backed status changes. Preserve historical baselines and explain superseded findings rather than silently deleting them.
8. Prepare a concise executive report: confirmed issues, fixed issues, new issues, unresolved decisions, incomplete audit areas, test/CI evidence, and recommended next work packages.

## Hard constraints

- **Do not implement features or fix source code.**
- Do not modify Fi or Blood runtime, compiler, parser, type checker, code generator, public APIs, tests or build configuration.
- Do not invent language semantics, ownership rules, compatibility promises, performance claims or security guarantees.
- Do not make owner-level architecture decisions. Mark them as unresolved and state the alternatives and consequences.
- Do not start implementation merely because a work package exists in the book.
- Do not delete or overwrite existing documentation without first explaining the exact reason, affected claims and replacement plan.
- Documentation edits must be limited to the Engineering Book and must preserve traceability to the evidence.
- If repository access, build resources, platform dependencies or test execution are unavailable, state that limitation explicitly. Do not substitute assumptions for evidence.
- Treat FFI, Python interop, local enforcement and package capabilities according to their documented trust boundaries; do not describe them as sandboxes without proof.

## Deliverables

Create an audit report containing:

1. **Baseline table:** repository, branch, commit SHA, date inspected.
2. **Finding-by-finding verification:** book finding ID, status, source evidence, line references, test evidence and recommended documentation update.
3. **New findings:** severity, impact, reproducible evidence and missing tests.
4. **Coverage matrix:** every audit area marked complete, partial, blocked or not started, with reasons.
5. **Contradictions and owner decisions:** exact conflict, alternatives, consequences and decision needed.
6. **Verification log:** exact commands, environment/toolchain, exit codes and relevant output summaries for anything actually run.
7. **Implementation readiness:** classify each work package as ready for owner approval, blocked by specification, blocked by evidence, or not ready. Do not execute it.

## Stop condition

After completing the independent audit and documentation corrections, stop. Present the report and wait for explicit owner approval before any source implementation or architectural change.

The Engineering Book is the shared engineering reference. This instruction file only defines the current audit assignment; it cannot authorize broader work or override an accepted owner decision.
