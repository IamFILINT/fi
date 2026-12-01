# AI language features in Fi

Fi deliberately adopts a small, auditable subset of features found in BAML, LMQL,
Guidance, and DSPy. The goal is deterministic, testable generation rather than a
large surface area of provider-specific prompting syntax.

## Current implementation

| Feature | Source inspiration | Fi syntax | Status |
| --- | --- | --- | --- |
| Typed model output | BAML | `ask(prompt) -> str` | Implemented |
| Structured model output | BAML | `record`, `schema("Name")`, `ask_as(...)` | Implemented |
| Strict validation | BAML `@assert` | `assert condition, "message";` | Implemented |
| Non-fatal validation | BAML `@check` | `check condition, "message";` | Implemented |
| Choice constraints | LMQL choice sets | `ask(prompt, choices("yes", "no"))` | Implemented |
| Token budget | LMQL `max_len` | `ask(prompt, max_tokens(32))` | Implemented |
| Stop phrase | LMQL `STOPS_AT` | `ask(prompt, stop_at("END"))` | Implemented |
| Regex subset | LMQL/BAML validation | `ask(prompt, choices("A1"), regex("[A-Z][0-9]"))` | Implemented |
| Declarative decoders | LMQL decoders | `ask(prompt, choices("yes", "no"), decoder("beam", 4))` | Implemented |
| Composable prompt templates | Guidance/DSPy modules | `prompt Greet(name: str) -> str { "Hello, " + name }` | Implemented |
| Workflow chains | Guidance chain-of-thought | `chain "name" { ask(...); ... }` | Implemented |
| Deterministic stub | BAML/DSPy testability | `ask` returns a stable string; `ask_as` returns canonical/stable records; `ask_tool` runs a stable pure tool; `--seed N` is stable | Implemented |
| Trace provenance | LMQL inference certificates | `fi run --trace-jsonl` | Implemented |
| Streaming events | BAML/LMQL streaming | `fi run --stream` with deterministic chunk events | Implemented |
| Source-level tests | BAML `test` blocks | `test "name" { ... @@assert ... }` | Implemented |
| Metric-driven optimization | DSPy compilers | `optimize "name" { prompt Greet; candidates "..."; metrics "test"; }` | Implemented |
| Typed tool calls | BAML tools / DSPy tools | `tool Name(param: str) -> str { ... }` and `ask_tool("prompt", tools(Name))` | Implemented |
| Fail-closed repair gate | verifier-in-the-loop research / compiler challenges | `fi enforce file.fi` plus sealed challenge/receipt files | Implemented |
| Locked toolchain evidence | reproducible-build supply chain practice | receipt records `fi-<version>-<rustc-fingerprint>-<catalog-fingerprint>` and a source hash | Implemented |
| Proof-backed resolution | Dafny/Lean verifier loops | `resolution ... fixed <verifier> <summary>` | Deferred (only `fi-test` accepted) |
| Machine-readable enforcement | agent protocol / MCP-style tooling | `fi enforce --json` | Implemented |
| CI-authority attestation | supply-chain attestation / reproducible checks | `(removed)`, `(removed)`, and `fi (removed verify-attestation)` with `FI_ENFORCE_KEY` and `FI_ENFORCE_KEY_ID` HMAC-SHA256 | Implemented |

See [ENFORCEMENT_PLAN.md](ENFORCEMENT_PLAN.md) for the enforcement source-of-truth plan, threat model, and roadmap. See [VERSIONING.md](VERSIONING.md) for feature/diagnostic/format versioning from `0.0.0` onward.

## Deferred

| Feature | Reason |
| --- | --- |
| Full regex engine and grammar/CFG constraints | The dependency-free subset covers literals, classes, quantifiers, anchors, and escapes; full support needs a new dependency or a substantial parser. |
| Provider-specific retry/fallback policies | Belongs in the host API/config layer, not the language surface. |
| Multimodal literals | Needs a stable blob/reference type and provider protocol. |
| Provider-backed prompt optimization | The deterministic source-test harness is implemented; live provider scoring remains a host/API concern. |

## Design rules

- Features must remain deterministic under CI; no network access or model calls in tests.
- Effects stay explicit: `ask`, `ask_as`, `ask_tool`, and `emit` require `effects agent` and an `agent` block.
- Validation failures are diagnostics, not exceptions: `assert` is fatal (`R0009`), `check` is trace-visible and non-fatal.
- Constraints are values produced by pure builtins and consumed by `ask`, so they compose in one call.
- Tool bodies are pure and tool arguments are generated deterministically; impure tool bodies fail with `E0406`.
- Regex validation is dependency-free and deliberately partial; invalid patterns and failed matches are `R0010`.
- Optimization stays deterministic: candidate scoring uses source tests and the same VM as `fi test`; ties keep earlier candidates.
- Enforcement is fail-closed: warnings block like errors, challenges are sealed, and receipts are accepted only after recompilation and passing regression tests. Receipt seals are SHA-256 integrity digests, not public-key signatures; trusted CI attestations use HMAC-SHA256 with a key held outside the agent.
