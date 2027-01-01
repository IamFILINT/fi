# 06 — Implementation agent contract

**Class:** normative execution protocol  
**Status:** accepted process foundation.

## 1. One source of truth

The book contains language and architecture decisions. Work packages contain only bounded execution instructions. Coding agents do not decide the language design.

An agent may make local private implementation choices only when the algorithm and contract are already fixed and the choice cannot change semantics, public APIs, security, data format, cross-crate architecture or resource guarantees.

## 2. Roles

| Role | Permitted work | Forbidden work |
|---|---|---|
| Research | read source/docs/tests, map evidence | code changes, accepting decisions |
| Specification | draft algorithms/contracts and options | marking proposals accepted |
| Implementer | code one ready package | scope expansion or semantic redesign |
| Test auditor | independently test and report gaps | changing production code unless separately assigned |
| Reviewer | verify conformance and diff | redesign by review comment without decision |
| Integrator | integrate accepted packages in dependency order | merging unreviewed overlapping work |

These are logical roles. Do not claim actual sub-agents have been spawned unless the execution environment provides that capability and confirms it.

## 3. Work-package manifest

Every package must contain:

```yaml
id: FI-OWN-001
title: One observable outcome
status: ready
baseline: "<40-character Fi commit SHA>"
branch: "agent/FI-OWN-001"
owner: "<human decision owner>"
implementer: "<agent or human>"
chapters:
  - "docs/engineering-book/<chapter>.md"
decisions:
  - "D-002"
depends_on: []
objective: "<measurable outcome>"
scope:
  in: []
  out: []
files:
  allow: []
  deny: []
contract:
  public_api: []
  internal_api: []
  data_types: []
  invariants: []
  algorithm: []
diagnostics: []
tests:
  positive: []
  negative: []
  boundary: []
  regression: []
  differential: []
commands: []
budgets:
  wall_clock_per_command: "<limit>"
  memory: "<limit or measured baseline>"
  max_files_changed: 0
  retries_per_failure_class: 2
stop_conditions: []
acceptance:
  - "<objective predicate>"
evidence:
  - commit
  - diff
  - command logs
  - test summary
handoff:
  - changed_files
  - tests_run
  - tests_not_run
  - blockers
```

A package is not `ready` if any public semantic rule, algorithm, data structure, API, error condition, file boundary or acceptance predicate is unspecified.

## 4. Granularity

Do not assign "implement ownership", "finish LLVM", or "build a package manager". These are workstreams.

A package should implement one cohesive algorithm or vertical slice. It may span multiple files only when those files are necessary to deliver that single outcome. Size is measured by conceptual complexity, interface surface, test obligations and integration risk—not by arbitrary line count.

Split a package when:
- it changes more than one independent subsystem;
- it needs multiple unresolved decisions;
- its file ownership overlaps another active package;
- it cannot be tested independently;
- its resource use cannot be bounded.

Do not split into trivial edits that have no independently testable value.

## 5. Parallel agent orchestration

Parallelism requires a conflict map before launch:

| Package | Write files | Read-only files | Interfaces | Dependencies | Branch |
|---|---|---|---|---|---|

Rules:
1. One writer per file at a time.
2. Shared API changes are completed and merged before consumers start.
3. Each agent uses an isolated branch/worktree from a recorded baseline.
4. Agents never commit to `main`.
5. Independent research may run in parallel; implementation parallelism follows dependency graph.
6. A coordinator owns integration and task state.
7. The coordinator does not increase parallelism if review/integration becomes the bottleneck.

Recommended waves:
- Wave A: independent audits and spec proposals;
- Wave B: shared contract/IR interfaces;
- Wave C: isolated implementation behind frozen interfaces;
- Wave D: integration and differential testing;
- Wave E: performance, portability and release gates.

## 6. Execution protocol

1. Read the package and every referenced chapter/decision.
2. Verify prerequisites and exact baseline SHA.
3. Confirm branch isolation and file ownership.
4. Read target source, tests, callers and adjacent module contracts.
5. Compare assumptions to actual code.
6. If assumptions are false, stop and report; do not adapt the design silently.
7. Implement the exact algorithm.
8. Run the smallest relevant test.
9. Run the full package test matrix.
10. Run required format/lint/workspace checks.
11. Inspect the final diff and ensure only allowed files changed.
12. Return the completion report.

## 7. Anti-hang and anti-loop rules

Every package sets command timeouts and retry budgets. Default:
- one initial attempt;
- at most two corrective attempts for the same failure class;
- no repeated identical command unless the hypothesis or input changed;
- no unbounded polling, recursion, or automatic delegation;
- no silently switching to another task;
- stop on timeout and preserve the last useful output.

After the retry budget, return `blocked`. The coordinator must either fix the specification, reduce scope, or assign a distinct research task. Never instruct an agent to "keep trying until it works."

## 8. Resource limits

A package must state expected:
- wall-clock time;
- peak memory and disk use where material;
- number of files changed;
- number of retries;
- generated artifact size;
- test runtime and target platform.

Large LLVM, linker, generated-source or test-suite work must be chunked into independently verifiable slices. Do not assume an unlimited runner.

## 9. Completion report

Required fields:
1. package ID and baseline;
2. branch and commit SHA;
3. behavior implemented;
4. exact changed files;
5. API/type changes;
6. commands executed with exit codes;
7. tests not run and reasons;
8. benchmark results with machine/toolchain metadata;
9. limitations;
10. scope deviations (normally none);
11. blockers and next dependency.

"Done" without reproducible evidence is not completion.

## 10. Review and integration

A reviewer verifies semantics, algorithm, invariants, diagnostics, test matrix, backend policy, file allowlist, dependencies, security and diff cleanliness.

Integrate one package at a time in dependency order. Test the integrated result before merging the next package. A conflict exposing a shared design issue is a signal to stop and create a contract decision, not to choose one side mechanically.

## 11. State machine

`proposed → research → decision-needed → specified → ready → assigned → in-progress → review → accepted`

Any state can become `blocked` with evidence. Only the owner can resolve semantic decision states. Only a reviewer/integrator can mark an implementation package accepted.
