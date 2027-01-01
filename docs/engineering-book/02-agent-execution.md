# 02 — Agent execution and implementation contracts

> **Class:** normative execution protocol  
> **Status:** accepted process foundation; actual agent orchestration tool is not assumed  
> **Scope:** coding agents and human implementers assigned to Fi work packages.

## 1. Operating principle

The owner and specification process decide **what** Fi means and **how** a subsystem must behave. Coding agents implement that accepted design.

An implementation agent is not a language architect by default. It MUST NOT decide public syntax, type rules, ownership semantics, runtime behavior, security boundaries, backend fallback policy, or cross-crate architecture unless the work package explicitly delegates a narrowly bounded decision.

## 2. Work-package granularity

A work package is the smallest independently reviewable change that:
- has one primary outcome;
- has a bounded file and API surface;
- has explicit dependencies;
- can be tested independently;
- can be integrated without requiring unrelated unfinished work.

Do not define a package as "implement ownership", "finish LLVM", or "make Fi production ready". Those are workstreams, not executable packages.

A package should usually cover one coherent algorithm or one narrow vertical slice. It may touch multiple files when those files form one necessary change. Avoid arbitrary line-count limits: scope is measured by concepts, interfaces, files, and test obligations.

## 3. Required work-package manifest

Every package MUST include:

| Field | Meaning |
|---|---|
| ID | Stable unique identifier, e.g. `FI-OWN-001` |
| Title | One concrete outcome |
| Status | proposed / ready / assigned / in-progress / blocked / review / accepted |
| Baseline | Exact Fi commit SHA |
| Branch | Dedicated branch name |
| Owner | Human owner of the decision |
| Implementer | Agent identity or human |
| Chapter refs | Normative chapters governing the work |
| Decision refs | Accepted decision IDs |
| Objective | Observable outcome |
| In scope | Exact behavior to implement |
| Out of scope | Explicitly forbidden adjacent work |
| Prerequisites | Completed package IDs and decisions |
| Allowed files | Exact paths or narrow path patterns |
| Forbidden files | Protected paths and unrelated modules |
| API contract | Exact signatures, types, invariants |
| Algorithm | Ordered steps and pseudocode |
| Data model | Types, fields, ownership and invariants |
| Diagnostics | Exact codes, messages/categories and spans |
| Test plan | Test names/cases and expected outcomes |
| Commands | Exact build/check/test commands |
| Resource budget | Time, memory, retries, output limits |
| Completion evidence | Commit, diff, logs, test summary |
| Stop conditions | Conditions requiring immediate halt |
| Handoff | Required report format |

A package without a complete contract is not ready for a coding agent.

## 4. Agent roles

Roles are logical responsibilities. They do not imply that the runtime can spawn independent sub-agents. If actual sub-agent execution is unavailable, use separate isolated tasks/branches and do not claim that sub-agents were launched.

Suggested role boundaries:
- **Research agent:** reads reference docs/source/tests; produces evidence only; no code changes.
- **Fi baseline agent:** maps current Fi modules and tests; no code changes.
- **Specification agent:** drafts proposals and detailed chapter text; cannot accept decisions.
- **Implementation agent:** implements one ready package.
- **Test agent:** independently checks the package's test coverage and reproduces results; no scope expansion.
- **Review agent:** checks conformance and diff boundaries.
- **Integration owner:** resolves conflicts and merges accepted work.

## 5. Parallelism rules

Parallel work is allowed only when file ownership and dependencies are disjoint.

Before launch, the coordinator MUST produce a conflict map:
- package ID;
- owned files;
- read-only dependencies;
- public interfaces consumed;
- prerequisite package IDs;
- expected output artifacts.

Two agents MUST NOT write the same file concurrently. If a shared interface must change, create a contract package first, merge it, then launch dependent packages.

Recommended execution waves:
1. Independent documentation/research packages.
2. Interface/contract packages.
3. Independent implementation packages behind frozen interfaces.
4. Integration and cross-subsystem tests.
5. Performance and portability work.

Do not maximize agent count. Maximize independent, reviewable throughput while keeping integration cost controlled.

## 6. Branch and worktree isolation

Each implementation package MUST use a dedicated branch or worktree based on a recorded baseline. It MUST NOT commit to the default branch.

The coordinator must verify:
- branch base is the declared baseline;
- no active agent owns the same paths;
- only allowed files changed;
- generated files are intentional;
- no unrelated formatting or cleanup is included.

A package is integrated only after review and passing its specified gates. Do not merge a package merely because it compiles locally.

## 7. Execution loop

1. Read the package and all referenced chapters.
2. Verify prerequisite decisions and packages.
3. Verify branch and baseline.
4. Inspect the exact target files and their callers/tests.
5. Confirm that the code matches the assumptions in the package.
6. If it does not, stop and report the mismatch; do not improvise.
7. Implement only the specified algorithm.
8. Run the smallest relevant test first.
9. Run the package's full test matrix.
10. Run formatting, lint, and workspace checks required by the package.
11. Inspect the final diff for scope violations.
12. Produce a completion report with exact evidence.

## 8. Bounded retry and hang prevention

Every package must define a retry budget. Unless a package specifies a stricter limit:
- one initial attempt;
- at most two corrective attempts for the same failure class;
- no repeated identical command without a changed hypothesis;
- no unbounded polling;
- no recursive delegation loop;
- no task may silently switch to an adjacent feature.

For long-running commands:
- define a timeout;
- capture the last useful output;
- terminate on timeout;
- report the exact command and elapsed time;
- do not restart automatically unless the package explicitly allows it.

If an agent cannot make progress after the retry budget, it must return a blocked report. The coordinator may re-specify the task or assign a different investigation; it must not instruct an endless retry.

## 9. Resource and output budgets

Each package defines:
- maximum wall-clock time per command;
- maximum memory/CPU expectation where measurable;
- maximum number of files changed;
- maximum retries;
- maximum generated artifact size;
- expected report length.

If a package cannot reasonably estimate resource use, it must first be split or researched. A large code generation or build must not be launched on the assumption that the runner has unlimited RAM or disk.

## 10. Required completion report

The agent returns:

1. Package ID and baseline SHA.
2. Branch and resulting commit SHA.
3. Summary of implemented behavior.
4. Exact files changed.
5. Public/private APIs added or changed.
6. Tests and commands executed, with exit status.
7. Tests not executed and why.
8. Benchmark results, if required, with machine/toolchain metadata.
9. Known limitations.
10. Scope deviations (must be none unless pre-approved).
11. Blockers and recommended next package.

"Done" without evidence is not an acceptable report.

## 11. Review checklist

Reviewer MUST verify:
- implementation matches the accepted algorithm;
- no unapproved semantic choice was introduced;
- invariants are encoded in types or checks where possible;
- errors are deterministic and correctly classified;
- no duplicate subsystem or cache was added;
- tests include negative and boundary cases;
- backend behavior is explicit;
- FFI and unsafe boundaries are honest;
- no accidental public API expansion occurred;
- diff contains only allowed files;
- all commands claimed as run have evidence.

## 12. Integration protocol

The integrator:
1. fetches the branch diff;
2. checks package scope and dependencies;
3. runs the package tests against the integration baseline;
4. checks cross-package interactions;
5. resolves conflicts only with the relevant owners;
6. merges in dependency order;
7. records the accepted commit and evidence;
8. updates package status and chapter implementation status.

Do not merge multiple large branches together before testing them individually. When a merge conflict reveals a shared architectural change, stop and create a contract decision rather than mechanically choosing one side.

## 13. Task states

`proposed → ready → assigned → in-progress → review → accepted`

Any state may transition to `blocked` with a reason. `accepted` requires review evidence and integration commit. A package cannot be marked accepted merely because its agent says it is complete.
