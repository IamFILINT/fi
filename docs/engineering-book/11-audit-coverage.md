# 11 — Audit coverage ledger

**Class:** living audit tracker  
**Status:** open. Update only with evidence and exact commit/path references.

## Fi

| ID | Area | Required review | Current evidence | Status |
|---|---|---|---|---|
| FI-AUD-001 | Workspace | manifests, dependency graph, public APIs | all 11 Cargo manifests inventoried | partial |
| FI-AUD-002 | Front end | lexer/parser/AST/typeck complete pass | source pass at `026ce6f8e9a66b1fe67344f22d240d55b1be5df2`: `fi-syntax`, `fi-lexer`, `fi-parser`, `fi-typeck`, `docs/spec.md`, `docs/SYNTAX_DRAFT.md`, selected examples; parser non-progress defect FE-BUG-001 and numeric-boundary issues documented in chapter 13; type-checker source and embedded tests reviewed at audit branch; duplicate symbol overwrite finding FE-TC-BUG-001 and return-analysis risk documented in chapter 14; test execution and backend semantic correspondence remain open | partial |
| FI-AUD-003 | FIBC | every opcode/codec/verifier/consumer | FIBC v3 encoder/decoder, all opcode tags, Reader/Writer, codec tests and selected VM consumer paths reviewed at `cb1d5e8`; detailed findings in chapter 12; verifier and fuzzing remain unaudited | partial |
| FI-AUD-004 | VM | every opcode, stack, frames, runtime errors | frame entry, slot access, call/jump handling, instruction limit and selected tensor/index paths reviewed at `cb1d5e8`; full opcode and test audit remains | partial |
| FI-AUD-005 | JIT | opcode lowering, ABI, allocation, fallback | manifest, benchmark and selected CI/docs inspected | partial |
| FI-AUD-006 | LLVM | opcode lowering, ABI, layout, link, failure | manifest and CI/docs inspected; full source not read | partial |
| FI-AUD-007 | CLI | command parsing, exit codes, file I/O | selected command paths inspected | partial |
| FI-AUD-008 | Enforcement | artifacts, hashes, HMAC, ledger, filesystem safety | plan and selected implementation inspected | partial |
| FI-AUD-009 | Diagnostics | all codes, spans, catalogue drift | diagnostic structure/catalog sample inspected | partial |
| FI-AUD-010 | Examples/tests | all fixtures and test coverage | tree and CI workflow inventoried | partial |
| FI-AUD-011 | Docs | all 14 docs and translations consistency | core docs read; some long docs require full review | partial |

## Blood

| ID | Area | Required review | Current evidence | Status |
|---|---|---|---|---|
| BL-AUD-001 | Tree/docs | all docs categorized and reviewed | full tree counts and 312 docs inventoried; selected core docs read | partial |
| BL-AUD-002 | Front end | syntax/ingest/resolve/rewrite source and tests | architecture map, syntax README and selected source inspected | partial |
| BL-AUD-003 | Type checker | full check pipeline and test families | docs and directory/test inventory | partial |
| BL-AUD-004 | Ownership | plan/flow/live/check algorithms and tests | ownership spec, guide, CFG and selected source inspected | partial |
| BL-AUD-005 | Prover | structural/domain/ownership soundness | prover README and verifier/BIR source inspected | partial |
| BL-AUD-006 | BIR/IR | data model, wire, validation, evolution | BIR wire and CFG source inspected | partial |
| BL-AUD-007 | Codegen/layout | ABI, target layouts, lowering | layout source and target docs inspected | partial |
| BL-AUD-008 | Backends | LLVM/native/WASM, platform tests | directory inventory and selected docs/source | partial |
| BL-AUD-009 | Runtime | allocation, strings, buffers, drops, tasks | docs only / not full source audit | open |
| BL-AUD-010 | Query/store | cache soundness, WAL, recovery, tests | architecture inventory/docs; not deep source review | open |
| BL-AUD-011 | Packages | package resolver, lockfile, capability enforcement | package guide/defaults; not full implementation review | partial |
| BL-AUD-012 | Tooling | CLI, LSP, lint, rewrite, profiler | tree inventory and selected docs | partial |
| BL-AUD-013 | Ecosystem | apps, pkg, std, security and maintenance | tree inventory; selected package docs | open |
| BL-AUD-014 | CI/release | workflows, seed bootstrap, target matrix | docs and AGENTS workflow; full workflow audit remains | partial |

## Rules for updating this ledger

- A file being listed in the tree is inventory evidence, not review evidence.
- A README being read is documentation evidence, not implementation evidence.
- A test file being counted is not proof that its test passed.
- A CI command in YAML is not proof that CI passed.
- To mark deep audit complete, record the exact commit, paths, symbols, tests, commands and findings.
- Unknown or unreviewed areas remain open; do not mark them green to make the table look complete.
