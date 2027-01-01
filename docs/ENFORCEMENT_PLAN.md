# Fi Enforcement Plan

> **Status:** Current implementation reference for Fi 0.6.6.
>
> This document separates the enforcement behavior that exists in the repository
> from work that remains on the roadmap. Update it alongside enforcement code,
> tests, CI, and the changelog.

## 1. What enforcement does

`fi enforce <file.fi>` is a fail-closed validation gate for source files,
including code written or modified by an agent. It runs the compiler's analysis
and test pipeline. A diagnostic of any severity blocks a pass.

When analysis finds diagnostics, Fi writes a readable problem file and a proof
template under the source file's `.fi/enforce/` directory. After the source is
repaired, the developer or agent can fill in the proof and run enforcement
again. Fi checks that the proof refers to the same problem, toolchain, and
source, and that each reported problem has a corresponding resolution backed
by new passing regression-test evidence.

Enforcement is a local compiler gate. It does not, by itself, prevent an agent
from editing files, invoking other tools, or bypassing the command. CI policy
and repository permissions are still needed for an external authority boundary.

## 2. Current artifacts

| Artifact | Format | Default location | Purpose |
| --- | --- | --- | --- |
| Problem | `fi-problem-v1` | `.fi/enforce/<stem>.problem.txt` | Records the source hash, toolchain fingerprint, baseline tests and their SHA-256 definition and body hashes, and diagnostics. |
| Proof | `fi-proof-v1` | `.fi/enforce/<stem>.proof.txt` | Records a resolution for each problem diagnostic and names regression tests as evidence. |
| Approval | `fi-approval-v1` | Hidden `.fi/enforce/<stem>.approval` | Stores the approval MAC and the suite hash of all current test definitions when key-backed or trusted enforcement is used. |
| Audit ledger | `fi-audit-v1` | `.fi/enforce/<stem>.history` | Append-only hash-chained events: `problem`, `rejected`, and `verified`, with problem id, source hash, and suite hash. |

Problem and proof files are human-readable text with SHA-256 integrity seals.
The hidden approval uses HMAC-SHA256. The approval is not a user-authored
proof file and should not be edited manually.

## 3. Current command interface

```sh
fi enforce <file.fi>
fi enforce <file.fi> --proof <file>
fi enforce <file.fi> --json
fi enforce <file.fi> --allow-ffi [--allow-ffi-lib <path>]
fi enforce <file.fi> --allow-py [--allow-py-module <name>]
```

The `--allow-ffi` and `--allow-py` flags enable the corresponding extern
capabilities while the source tests are run. Optional allowlist flags restrict
the permitted native library paths or Python modules.

The JSON interface reports one of these statuses: `problem`, `passed`,
`failed`, or `error`. Enforcement diagnostics use the `E07xx` family.

## 4. Current lifecycle

### A. Source has diagnostics

1. Fi analyzes the source.
2. Any diagnostic blocks execution and enforcement success.
3. Fi writes a `fi-problem-v1` record under `.fi/enforce/`.
4. Fi creates a proof template when one does not already exist.
5. The command reports the problem and exits unsuccessfully.

### B. Source has been repaired

1. Fi analyzes the current source again; it must have no diagnostics.
2. Fi requires at least one source-level test and runs all tests.
3. The proof must have a valid seal and match the problem id, toolchain
   fingerprint, and current source hash.
4. Every baseline test from the problem must still exist with the same
   SHA-256 definition hash. Removing or editing a baseline test fails closed
   with `E0704`. Baseline test bodies are also hashed; a new evidence test
   whose body matches a baseline test body fails closed with `E0704`.
5. Every problem diagnostic must have a `fixed` resolution.
6. Each resolution must cite known, passing test evidence, including at least
   one test that was not in the problem's baseline test list. That new test
   must contain at least one `assert` statement; a test with only `check` or
   no assertion fails closed with `E0704`.
7. With `FI_ENFORCE_KEY` configured, Fi writes and verifies the hidden HMAC
   approval. With trusted mode active, Fi requires an existing approval and
   verifies it; it never creates one. The approval includes a SHA-256 hash of
   all current test definition hashes (`suite`), and the HMAC covers it. An
   approval with a different suite fails closed with `E0707`; a missing
   approval in trusted mode fails closed with `E0706`.
8. Fi appends `verified` to `.fi/enforce/<stem>.history`, then closes the
   problem and reports `passed`. Earlier steps append `problem` when a problem
   is written and `rejected` when proof verification fails.
9. Before any other work, Fi validates the audit hash chain. A broken chain
   fails closed with `E0708`.

### C. No open problem exists

Fi still requires the source to be diagnostic-free and its source-level tests
to pass before reporting success.

## 5. Key and trust behavior

- `FI_ENFORCE_KEY` supplies the HMAC key. A configured key must meet the
  implementation's minimum length requirement (16 bytes).
- `FI_ENFORCE_KEY_ID` identifies the key; it defaults to `default`.
- `FI_ENFORCE_PREV_KEYS` is a comma-separated list of previous keys (each at
  least 16 bytes). Approval verification accepts a MAC made with
  `FI_ENFORCE_KEY` or any previous key; new approvals are signed with
  `FI_ENFORCE_KEY`. A short previous key fails closed with `E0706`.
- `FI_ENFORCE_TRUSTED=1|true|yes|required` enables trusted mode, where a key
  is required and an existing approval is authenticated. Trusted mode never
  writes an approval; a missing approval fails closed with `E0706`. Create
  the approval first with `FI_ENFORCE_KEY`.
- With a key configured outside trusted mode, approval is written or verified
  using HMAC.
- Local no-key mode is a developer convenience, not a cryptographic trust
  boundary. A matching existing approval may be accepted without a MAC; this
  does not establish authority against a malicious local actor.

The key must be held by the trusted CI environment, not supplied by an
untrusted agent. A local command cannot prove that the CI environment itself
is trustworthy.

## 6. Current limitations

The enforcement mechanism is useful but should not be overstated:

1. Evidence is associated with diagnostics by test names; it does not prove
   semantic coverage of the specific defect.
2. A newly named passing test can still be weak or trivial.
3. Baseline test names and SHA-256 hashes of their definitions and bodies are
   recorded, so removal, edits, and copied bodies are detected. Since 0.6.3,
   the key-backed approval MAC also covers a SHA-256 hash of every current test
   definition, so a changed test suite invalidates the approval.
4. The audit ledger is hash-chained but not signed. It detects edits and
   truncation after the last check, but a local actor can delete the whole file.
   Trusted CI must retain the file or a copy.
5. The current proof verifier is centered on Fi's own source-level test runner;
   a general external-verifier interface is not implemented.
6. Local no-key mode is not a security boundary.
7. Enforcement does not sandbox arbitrary native or Python code enabled by
   explicit interop flags.

These limitations are part of the current design status, not guarantees that
the system has already solved the broader problem of agent containment.

## 7. Roadmap

| Area | Current status | Possible next step |
| --- | --- | --- |
| Fail-closed diagnostics | Implemented | Preserve in regression tests. |
| Human-readable problem and proof | Implemented | Improve diagnostics and repair ergonomics. |
| Source/toolchain/problem binding | Implemented | Add compatibility and migration tests. |
| New passing regression-test evidence | Implemented, name-based | Strengthen evidence quality and binding. Baseline test definitions are hash-bound since 0.6.0; new evidence must contain `assert` since 0.6.1 and cannot copy a baseline body since 0.6.2. |
| HMAC-backed approval | Implemented | Key rotation via `FI_ENFORCE_PREV_KEYS` since 0.6.5; document CI/fork policy. |
| Key rotation | Implemented (0.6.5) | Previous keys accepted during approval verification; signing uses the current key. |
| Baseline test integrity | Implemented (0.6.0) | Keep regression checks; body hashes since 0.6.2. |
| Keyed suite signature | Implemented (0.6.3) | Approval MAC covers the suite hash of all current test definitions. |
| Evidence quality checks | Partial (0.6.2) | New evidence must contain at least one `assert` statement and cannot copy a baseline test body. Rejecting unrelated tests is not implemented. |
| External verifier interface | Not implemented | Define a versioned verifier contract. |
| Append-only audit history | Implemented (0.6.6) | Hash-chained `fi-audit-v1` events in `.fi/enforce/<stem>.history`; broken chain fails with `E0708`. Signing of ledger events is not implemented. |
| Agent action policy integration | Not implemented | Integrate enforcement decisions with agent runtimes and repository controls. |

## 8. Maintenance rules

- Mark every capability as implemented, partial, or planned.
- When enforcement behavior changes, update this document, the implementation,
  tests, CI, and `CHANGELOG.md` together.
- Do not describe a local compiler command as an unbypassable security
  boundary. Stronger guarantees require trusted CI, protected credentials,
  and repository-level policy.
