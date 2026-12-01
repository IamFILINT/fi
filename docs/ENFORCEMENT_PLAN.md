# Fi Enforcement Plan - Subsystem Source of Truth

> Status: living document. This file is the canonical plan for Fi's **current
> fail-closed enforcement subsystem** and the roadmap to make it a hard compiler
> gate that agents cannot bypass or deny. It describes the system **As-Is**, the
> **Gaps** we know about, and the **Planned** work. When enforcement behavior
> changes, update this document in the same change.
>
> Related: [VISION.md](VISION.md) is the north-star source of truth for the
> language/product redesign. [VERSIONING.md](VERSIONING.md) tracks enforcement
> feature/diagnostic/format versions. Future enforcement changes must align with
> that vision.
>
> Last verified against: `main` @ `f6ba543`+ (0.5.0 human-first enforcement UX; FFI allowlist/extern MVP in progress). Verify current CI with `gh run list --branch main`.

---

## 1. Executive Summary

Fi enforcement is a fail-closed compiler gate for agent-produced repairs. When a
source file has diagnostics (errors **or** warnings), `fi enforce` refuses to
pass and writes a **problem** that pins the offending diagnostics to the exact
source hash, toolchain, and baseline tests. To pass the gate, a repair must:

1. Fix every diagnostic so the source re-analyzes cleanly.
2. Keep the toolchain and source hash matching the challenge.
3. Supply a **proof** that resolves every problem diagnostic.
4. Back each resolution with **new passing regression tests** executed by
   `fi-test`.
5. In trusted mode, CI provides `FI_ENFORCE_KEY`; Fi verifies/writes hidden approval MAC.

The goal is stated plainly: **the compiler cannot be run away from or denied.**
If evidence is missing, stale, unsigned, or tampered with, the gate fails closed
with a stable machine-readable error (`--json` and `E07xx` codes).

**Scope of this document:** enforcement only. It does not attempt to be the full
Fi language roadmap, but it records the interfaces enforcement depends on
(toolchain fingerprint, `fi-test`, diagnostics) so changes there can be traced.

---

## 2. Design Principles and Invariants

These invariants are the contract. Any change that weakens one must be an
explicit, reviewed decision recorded in section 9.

1. **Fail closed.** Diagnostics of any severity block a pass. Missing or invalid
   evidence blocks a pass. There is no implicit "good enough" path.
2. **Every diagnostic is accountable.** Each diagnostic becomes a challenge
   item with a stable id, code, severity, span, message, and optional help.
3. **Evidence, not claims.** A resolution is only accepted with verifier
   `fi-test` and at least one **new** passing regression test not present in the
   challenge baseline.
4. **Binding.** Receipts bind to the problem id, the current toolchain
   fingerprint, and the current source hash. Replay across files or toolchains
   fails.
5. **Authority separation.** Trusted mode uses an HMAC key (`FI_ENFORCE_KEY`)
   to sign challenges, receipts, and attestations. Agents without the key cannot
   forge trust; CI holds the key.
6. **Local mode degrades explicitly.** With no key, the gate still fails closed
   on diagnostics and evidence, but signatures are optional and clearly not
   authoritative. This is a developer convenience, not a trust boundary.
7. **Machine-readable.** `--json` emits deterministic status documents so agents
   and CI can branch on outcomes without scraping prose.
8. **Deterministic and auditable.** Artifacts are plain text with explicit
   formats, sealed with SHA-256, and MAC'd with HMAC-SHA256. No silent writes
   or acceptance.

---

## 3. Current Architecture (As-Is)

### 3.1 Artifact Model (0.5.0 human-first)

| Artifact | Format | Path | Fields | Integrity | Producer | Consumer |
|---|---|---|---|---|---|---|
| Problem | `fi-problem-v1` | `<source_dir>/.fi/enforce/<stem>.problem.txt` | `toolchain`, `id`, `source`, `baseline-test`, `diagnostic`, `help`, `seal` | SHA-256 seal over non-comment lines | `fi enforce` on diagnostics | `fi enforce` |
| Proof | `fi-proof-v1` | `<source_dir>/.fi/enforce/<stem>.proof.txt` (or `--proof`) | `toolchain`, `problem`, `source`, `resolution`, `evidence`, `seal` | SHA-256 seal over non-comment lines | human/agent fills template | `fi enforce` |
| Approval | `fi-approval-v1` | `<source_dir>/.fi/enforce/<stem>.approval` | `key_id`, `toolchain`, `problem`, `source`, `proof`, `mac` | HMAC-SHA256 | `fi enforce` with key/trusted | `fi enforce` |

Old `--receipt/--attest/--attest-verify/legacy sign-receipt/verify-attestation (removed)` and MAC sidecars are removed from the CLI surface.

Constants live in `crates/fi-cli/src/enforce.rs`:

```text
PROBLEM_FORMAT      = fi-problem-v1
PROOF_FORMAT        = fi-proof-v1
APPROVAL_FORMAT         = fi-approval-v1
(removed)  = (removed)
(removed)    = (removed)
ENFORCE_DIR           = .fi/enforce
KEY_ENV               = FI_ENFORCE_KEY
KEY_ID_ENV            = FI_ENFORCE_KEY_ID
DEFAULT_KEY_ID        = default
KEY_MIN_BYTES         = 16
```

### 3.2 CLI Surface (As-Is)

| Command | Flags | Behavior | Failure |
|---|---|---|---|
| `fi enforce <file>` | `--proof <f>`, `--json`, `--allow-ffi`, `--allow-ffi-lib <path>` | Issue problem/proof template on diagnostics; verify proof+approval when clean; pass only with valid evidence | exit 1, `E07xx` |

Key handling:

- `FI_ENFORCE_KEY` must be >= 16 bytes when present (`E0706` otherwise).
- `FI_ENFORCE_KEY_ID` defaults to `default`; bound into approval MAC.
- `FI_ENFORCE_TRUSTED=1|true|yes|required` enables trusted mode: key required, approval written/verified.
- Local no-key mode: accepts existing matching `.approval` without MAC if proof/toolchain/problem/source match; mismatch/rewrite still fail-closed.

### 3.3 Enforcement Lifecycle (As-Is)

**A. Problem issuance** (source has diagnostics):
1. Analyze source. Any diagnostic -> fail closed.
2. Write `fi-problem-v1` to `.fi/enforce/<stem>.problem.txt`.
3. Write `fi-proof-v1` template to `.proof.txt` if missing.
4. Emit human checklist or JSON `status:"problem"`; exit 1.

**B. Proof verification** (clean source + problem exists):
1. Re-analyze source: zero diagnostics required.
2. Run all source tests; at least one test required; all must pass.
3. Read/verify proof: seal, toolchain, problem id, source hash.
4. Every problem diagnostic needs exactly one `fixed` resolution and at least one evidence test that is known, passing, and new vs baseline.
5. Approval: trusted/key-present writes/verifies HMAC approval; no-key local accepts existing matching approval (no MAC) only if proof/toolchain/problem/source match.
6. Remove problem on success; emit PASS/json `status:"passed"`.

**C. Clean pass** (no diagnostics, no open problem): tests pass -> PASS.

### 3.4 Validation Rules (As-Is)

- Any diagnostic blocks pass.
- Proof seal must verify; toolchain, problem id, source hash must match.
- Every problem diagnostic resolved exactly once; `status == fixed`.
- Each resolution needs >=1 evidence test; at least one must be known, passing, and new (not in baseline).
- Unknown/duplicate resolution ids fail. Unknown/failing evidence tests fail.
- Approval: trusted mode requires key and valid MAC. Key-present non-trusted writes/verifies MAC. No-key local requires existing matching approval (no MAC), mismatch fails `E0707`.

### 3.5 Diagnostic Catalog (Enforcement-Relevant)

| Code | Meaning | Trigger | Fail-closed impact |
|---|---|---|---|
| E0701 | Open challenge / challenge write | Diagnostics present; or challenge exists on clean source | Blocks pass until receipt or explicit removal |
| E0702 | Invalid/incomplete receipt | Missing fields, bad lines, unreadable receipt | Blocks pass |
| E0703 | Toolchain mismatch | Receipt toolchain != current fingerprint | Blocks pass |
| E0704 | Enforcement evidence failed | Diagnostics remain, no tests, failing tests, verify_receipt errors | Blocks pass |
| E0705 | Missing challenge | Receipt supplied without challenge | Blocks pass |
| E0706 | Invalid attestation key/key id/MAC | Key < 16 bytes, bad MAC, key id mismatch, write/read errors | Blocks attest/verify |
| E0707 | Attestation/receipt mismatch | Toolchain/challenge/source/receipt hash mismatch | Blocks attest/verify |
| E0708 | Legacy challenge MAC (removed in 0.5.0 UX) | Reserved/compat | N/A in current CLI |
| E0709 | Legacy receipt MAC (removed in 0.5.0 UX) | Reserved/compat | N/A in current CLI |

(Full language diagnostic catalog lives in
`crates/fi-diagnostics/src/lib.rs`; enforcement codes are the `E07xx` block.)

### 3.6 CI Integration (As-Is)

`.github/workflows/ci.yml` (`verify` job) runs, in order:

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace`
4. `cargo build --workspace --release`
5. `--version`, e2e `run`, prompt workflow, typed tool calls (trace-jsonl),
   source-level tests, check all examples.
6. **Enforcement gate:** `fi enforce examples/tests.fi`.
7. **Enforce examples with tests:** loop over `examples/*.fi` containing `^test `.
8. **Enforcement fails closed:** bad source must fail and leave a challenge.
9. **Enforcement receipt round trip:** with `FI_ENFORCE_KEY` (secret) or CI
   fallback `ci-test-key-0123456789abcdef` + key id `ci`:
   - initial enforce must fail with challenge JSON;
   - author a receipt resolving the diagnostic with a new passing test;
   -    - `fi enforce --proof ...` passes and writes hidden `.approval`;
   - tamper the receipt; enforce must fail.
10. Optimize prompts, structured trace, streaming trace.

CI is the authoritative verifier: it runs on a clean checkout and holds the
signing key. Local runs without the key are convenience only.

---

## 4. Trust Model and Threat Analysis

### 4.1 Trust Boundaries

- **Agent / untrusted worker:** can edit source, tests, receipts, and local
  `.fi/enforce` artifacts in the workspace.
- **CI / authority:** clean checkout, holds `FI_ENFORCE_KEY`, publishes the
  pass/fail result and approval.
- **Local developer:** key optional; unsigned artifacts accepted for speed.

### 4.2 Assets

Source integrity, diagnostic accountability, regression evidence, toolchain
identity, and attestation authority.

### 4.3 Threat Matrix (As-Is -> Residual Risk -> Planned)

| Threat | Current mitigation | Residual risk | Planned |
|---|---|---|---|
| Trivial/tautological regression test | Must be new + passing + `fi-test` | Agent writes `assert 1 == 1` | Phase 2: evidence binding / quality policy |
| Delete/rename baseline tests to dodge "new" | Baseline list recorded in challenge | Nuanced; baseline mutation not hash-bound | Phase 2: baseline test hashing |
| Agent authors its own receipt | Legacy receipt MAC required when key set | Local no-key mode accepts unsigned | Phase 1: require-key trusted mode |
| Delete/tamper challenge | MAC + source/toolchain binding | Local no-key deletion possible | Phase 1/4: trusted mode + audit ledger |
| Replay receipt across source/toolchain | Source hash + toolchain + problem id checks | None known for signed path | Keep; add tests |
| Key leakage | Secret in CI; local env | Leak => forgery | Phase 6: rotation, least privilege |
| Fork PR fallback key semantics | CI uses public fallback when secret absent | Forks can't truly attest | Phase 1/6: explicit policy |
| Diagnostic-id instability/index games | Id = hash(code,message,index) | Index shifts could churn ids | Phase 2: stable id review |
| No proof the test covers the diagnostic | Only name-based evidence | Weak semantic tie | Phase 2/3: span/symbol tie, verifiers |
| No append-only audit trail | Artifacts are files | History can be rewritten locally | Phase 4: ledger |
| Attestation optional in `enforce` | hidden approval in enforce flow | Trusted policy not globally enforced | Phase 1: require in trusted mode |

---

## 5. Known Gaps / Limitations (Honest As-Is)

1. **Evidence strength:** "new passing test" is name-based; trivial tests pass.
2. **No proof-carrying verifier** beyond `fi-test`; `proof`/external verifiers
   deferred.
3. **Local/no-key mode** is convenience, not strong authority.
4. **Format versioning** is constants-only; migration story is thin.
5. **No immutable audit ledger.**
6. **No test-quality/coverage/mutation policy** for touched diagnostics.
7. **Baseline test mutation** is not hash-bound (only list comparison).
8. **Approval is required in trusted mode; no-key local path is limited** in the `enforce` flow; CI round-trip uses it but
   policy is not global.
9. **`sign-receipt` is agent-accessible** when the key is present in the
   environment; trusted mode must restrict this.
10. **Coarse CLI error mapping** (E0702/E0703 split) for receipt verification.

---

## 6. Roadmap (Phased, Detailed)

Each phase lists objective, scope, touchpoints, acceptance, and risks.

### Phase 0 - Source of Truth (this doc)

- **Objective:** canonical enforcement plan.
- **Deliverable:** `docs/ENFORCEMENT_PLAN.md`.
- **Acceptance:** As-Is, Gaps, Roadmap, Decisions template present.

### Phase 1 - Policy Hardening (fail-closed defaults) (In Progress)

- **Objective:** make trusted mode explicit and non-optional in CI.
- **Scope:**
  - [x] Add `--require-key` / `FI_ENFORCE_TRUSTED`; CI uses required mode.
  - [x] Require attestation in trusted mode; reject unsigned challenge/receipt.
  - [x] Restrict `sign-receipt` to CI/authority in trusted mode.
  - [x] Tighten E0702/E0703 mapping and exit semantics.
- **Touchpoints:** `fi-cli/src/lib.rs`, `enforce.rs`, diagnostics, CI, docs.
- **Acceptance:** CI fails if key/attestation missing; local mode clearly
  labeled non-authoritative.
- **Risks:** developer friction; document local override.

### Phase 2 - Stronger Evidence Binding

- **Objective:** tie evidence to the diagnostic, not just a test name.
- **Scope:**
  - Record test execution transcript/hash in receipt/attestation evidence.
  - Hash baseline tests in challenge; detect baseline mutation.
  - Require regression test to reference diagnostic/span/symbol (design).
  - Minimum evidence schema per diagnostic class.
- **Touchpoints:** `enforce.rs` (formats v3), `lib.rs`, CI.
- **Acceptance:** trivial tests rejected by policy; baseline tamper fails.
- **Risks:** format migration; agent ergonomics.

### Phase 3 - Verifier Extensibility

- **Objective:** support verifiers beyond `fi-test`.
- **Scope:** verifier interface (`proof`, `fmt`, `lint`, `type`, external);
  receipt v3 resolution schema; allowed-verifier policy.
- **Acceptance:** pluggable verifiers with policy gating.

### Phase 4 - Auditability and Non-Repudiation

- **Objective:** append-only enforcement ledger.
- **Scope:** JSONL ledger with timestamps, actor/context, artifact hashes;
  signed audit events; CI artifact upload; `fi enforce status`.
- **Acceptance:** tamper-evident history; report command.

### Phase 5 - Agent Containment / Protocol

- **Objective:** deny/allow next-action protocol for agent runtimes.
- **Scope:** versioned JSON schema; no write/commit/PR merge while challenge
  open in trusted mode (policy hook).
- **Acceptance:** agents receive machine-readable gate decisions.

### Phase 6 - Cryptographic / Operational Hardening

- **Objective:** key lifecycle and stronger attestation.
- **Scope:** rotation docs/tests, multiple verification keys, key ids in all
  artifacts, optional asymmetric signatures, secret/fork policy.
- **Acceptance:** rotation tested; least-privilege documented.

---

## 7. Schema / Example Reference

Canonical examples (abridged; see code for exact serialization):

**Challenge** (`.fi/enforce/<stem>.problem.txt`):

```text
fi-problem-v1
toolchain	fi-0.4.0-deadbeef
id	<challenge-id>
source	<sha256>
baseline	old
diagnostic	D0001-...	E0301	error	4	8	type mismatch
help	change the annotation
seal	<sha256>
```

**Legacy challenge/receipt MAC sidecars:** removed in 0.5.0 UX; replaced by hidden `.approval`.

```text
(removed)
mac	<hmac>
key_id	ci
```

**Receipt** (`.fi/receipts/<name>.proof.txt` or caller path):

```text
fi-proof-v1
toolchain	fi-0.4.0-deadbeef
challenge	<challenge-id>
source	<sha256>
resolution	D0001-...	fixed	fi-test	fixed the type
evidence	D0001-...	test	regression
seal	<sha256>
```

**Receipt MAC** (`<receipt>.mac`): same shape as challenge MAC with
`(removed)`.

**Attestation** (`fi-approval-v1`):

```text
fi-approval-v1
key_id	ci
toolchain	fi-0.4.0-deadbeef
challenge	<challenge-id>
source	<sha256>
receipt	<sha256-of-receipt-text>
mac	<hmac>
```

**Enforce JSON:** `{"status":"challenge"|"passed"|"failed"|"error", ...}` with
`challenge_id`, `challenge_path`, `source`, `tests`, `diagnostics`, or
`errors:[{code,message}]`.

Versioning policy: bump `*_FORMAT` constants for breaking changes; support a
compatibility window in CI; document migrations here.

---

## 8. Verification Matrix

| Invariant / Gap | Unit | CLI integration | CI e2e | Tamper/property | Status |
|---|---|---|---|---|---|
| Fail closed on diagnostics | OK | OK | OK | - | Done |
| Approval MAC | OK | OK | OK | OK | Done (0.5.0 UX) |
| Attestation binding | OK | OK | OK | OK | Done |
| New passing regression test | OK | OK | OK | - | Done (weak) |
| Baseline immutability | - | - | - | - | Planned (P2) |
| Trivial-test rejection | - | - | - | - | Planned (P2) |
| Verifier extensibility | - | - | - | - | Planned (P3) |
| Audit ledger | - | - | - | - | Planned (P4) |
| Trusted-mode require-key | - | - | partial | - | Planned (P1) |

---

## 9. Open Decisions

1. Trusted-mode trigger: env presence vs explicit flag vs CI-only?
2. Resolved (0.5.0): old sign-receipt/verify-attestation CLI removed; approval handled inside `fi enforce`.
3. How strong must regression evidence be (semantic tie vs heuristic vs proof)?
4. Baseline test immutability policy (hash vs allowlist changes)?
5. Attestation requirement default (always in CI? local opt-in?).
6. Fork PR behavior: fallback key vs skip trusted attestation.
7. Receipt format v3 compatibility window.

---

## 10. Document Maintenance

- Label sections **As-Is**, **Planned**, or **Decision Needed**.
- Any enforcement behavior change must update: code + tests + CI + this doc +
  `CHANGELOG.md`.
- Re-verify "Last verified against" on each enforcement-touching merge.
- Keep the threat matrix and verification matrix current; add rows for new
  gaps rather than deleting history.