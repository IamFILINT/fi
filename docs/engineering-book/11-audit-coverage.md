# 11 — Audit coverage ledger

**Class:** living audit tracker  
**Status:** open. Update only with evidence and exact commit/path references. Refreshed against Fi main 9b787ff916860bdec5c8cbe72953e9c98e69adc1 and Blood dev c36ec4587dc838f9a89a657fc2cf1d967a7ba63e.

## Fi

| ID | Area | Required review | Current evidence | Status |
|---|---|---|---|---|
| FI-AUD-001 | Workspace | manifests, dependency graph, public APIs | all 11 Cargo manifests inventoried | partial |
| FI-AUD-002 | Front end | lexer/parser/AST/typeck complete pass | Fi 0.6.6 front-end source pass plus 0.6.7 mutable-local diff/source review; parser progress defect and numeric boundaries in chapter 13; duplicate signature overwrite and return-analysis risk in chapter 14; mutable Binding and assignment rules in chapter 16; tests not executed | partial |
| FI-AUD-003 | FIBC | every opcode/codec/verifier/consumer | FIBC v3 encoder/decoder and all opcode tags reviewed at 0.6.6 baseline; chapter 12; no complete independent bytecode verifier or fuzz run established | partial |
| FI-AUD-004 | VM | every opcode, stack, frames, runtime errors | complete fi-vm/src/lib.rs read at Fi 0.6.7 commit 9b787ff; all opcode match arms, frames, stack, arithmetic, tensors, bytes, builtins, FFI/Python worker and embedded tests reviewed; chapter 15 findings; tests not executed | static source pass complete; runtime verification open |
| FI-AUD-005 | JIT | opcode lowering, ABI, allocation, fallback | complete fi-jit source read at 0.6.7; 85 embedded tests read; chapter 17; no test execution or dynamic differential run | static source pass complete; runtime verification open |
| FI-AUD-006 | LLVM | opcode lowering, ABI, layout, link, failure | complete fi-llvm source read at 0.6.7; 35 embedded tests read; chapter 17; no test execution or dynamic differential run | static source pass complete; runtime verification open |
| FI-AUD-007 | CLI | command parsing, exit codes, file I/O | complete fi-cli/src/lib.rs read; 14 embedded tests read; chapter 18; no test execution | static source pass complete; runtime verification open |
| FI-AUD-008 | Enforcement | artifacts, hashes, HMAC, ledger, filesystem safety | complete fi-cli/src/enforce.rs read; 8 embedded tests read; chapter 18; no security audit/test execution | static source pass complete; security verification open |
| FI-AUD-009 | Diagnostics | all codes, spans, catalogue drift | complete diagnostics and SHA/HMAC source read; catalogue test and 6 crypto tests read; chapter 18; not executed or independently audited | static source pass complete; verification open |
| FI-AUD-010 | Examples/tests | all fixtures and test coverage | tree and CI workflow inventoried; 0.6.7 ownership example/CI step reviewed; no test execution in this audit | partial |
| FI-AUD-011 | Docs | all 14 docs and translations consistency | English/Persian README and core docs inspected; full long-document and translation consistency pass remains | partial |
| FI-AUD-012 | M4 mutable locals | AST/parser/typeck/codegen/CI and boundary semantics | Fi 0.6.7 diff and current source reviewed; chapter 16; tests not executed | static slice audit complete; runtime verification open |
| FI-AUD-013 | Native backends | JIT/LLVM opcode lowering, ABI, arithmetic and parity | complete JIT and LLVM source files read; 85/35 embedded tests read; chapter 17; no execution | static source pass complete; runtime/differential verification open |
| FI-AUD-014 | Codegen/IR/CLI/enforcement/diagnostics | lowering, wire boundary, CLI dispatch, approval and diagnostics | complete codegen, IR, CLI, enforcement, diagnostics and SHA/HMAC files read; chapters 12 and 18; tests not executed | static source pass complete; runtime/security verification open |

## Blood

| ID | Area | Required review | Current evidence | Status |
|---|---|---|---|---|
| BL-AUD-001 | Tree/docs | all docs categorized and reviewed | full tree at c36ec4587dc838f9a89a657fc2cf1d967a7ba63e: 9,481 blobs, 312 docs; selected core docs read | partial |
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
