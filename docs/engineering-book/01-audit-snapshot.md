# 01 — Repository-wide audit snapshot

**Class:** evidence register  
**Status:** refreshed repository inventory; subsystem deep audits are tracked below  
**Date:** 2027-01-01

## 1. Exact repository snapshots

| Project | Ref | Commit/tree SHA | Declared state |
|---|---|---|---|
| Fi | `IamFILINT/fi@main` | `9b787ff916860bdec5c8cbe72953e9c98e69adc1` | 0.6.7 |
| Blood | `anomalyco/blood@dev` | `c36ec4587dc838f9a89a657fc2cf1d967a7ba63e` | early pre-alpha |

## 2. Inventory counts

Counts below are from GitHub's recursive tree at the exact SHAs above. "Docs" means Markdown/MDX/RST/AsciiDoc/text files selected by the inventory filter. "Source/config" counts selected source and configuration suffixes, not every file.

| Metric | Fi | Blood |
|---|---:|---:|
| All tree blobs | 62 | 9,481 |
| Documentation/text files | 14 | 312 |
| Selected source/config files | 31 | 8,403 |
| Language implementation | Rust workspace | Self-hosting Blood compiler |
| Test concentration | Rust crate tests, CI, examples | Large in-tree compiler and std test suites |

Blood's scale is materially larger. A claim that every Blood source file has been manually reviewed would be false. This book records the complete tree inventory and deep audits of selected architecture-critical areas; remaining areas are explicitly listed as not yet deeply audited.

## 3. Fi repository map

Top-level areas:
- `crates/`: 11 workspace crates.
- `docs/`: language and subsystem documentation.
- `examples/`: runnable language examples.
- `tests/fixtures/`: C ABI fixture.
- `.github/workflows/ci.yml`: CI verification pipeline.

Workspace crates:
1. `fi-diagnostics`
2. `fi-syntax`
3. `fi-lexer`
4. `fi-parser`
5. `fi-typeck`
6. `fi-ir`
7. `fi-codegen`
8. `fi-vm`
9. `fi-jit`
10. `fi-llvm`
11. `fi-cli`

## 4. Fi documentation inventory

The 14 Markdown files are:
- `CHANGELOG.md`
- `README.md`, `README.fa.md`, `README.ru.md`, `README.zh.md`, `README.ar.md`
- `docs/ENFORCEMENT_PLAN.md`
- `docs/INTEROP.md`
- `docs/ROADMAP_NATIVE.md`
- `docs/SYNTAX_DRAFT.md`
- `docs/VERSIONING.md`
- `docs/VISION.md`
- `docs/ai-features.md`
- `docs/spec.md`

The English README, Persian README, changelog, current language spec, enforcement plan, interop plan, native roadmap and syntax draft were inspected. The remaining language editions and the full versioning/vision documents require a dedicated consistency pass before the audit is marked complete.

## 5. Blood repository map

The 9,479-blob tree includes:
- `compiler/`: self-hosting compiler and compiler tests;
- `std/`: standard library;
- `pkg/`: first-party packages;
- `apps/`: CLI tools and applications;
- `tools/`: compiler and repository tooling;
- `bench/`: benchmark suites;
- `editors/`: editor and syntax tooling;
- `examples/`: examples and integration fixtures;
- `backend/`, `linker/`: backend and linker documentation/implementation;
- `skills/`: agent skill and reference material;
- `docs/`: normative and user-facing language/compiler guides;
- `releases/`: versioned release notes.

Compiler area inventory (all files, then tests whose names end in `_tests.blood`):

| Area | Files | Test files |
|---|---:|---:|
| syntax | 70 | 35 |
| resolve | 62 | 38 |
| check | 284 | 175 |
| cfg | 56 | 25 |
| own | 157 | 83 |
| prove | 55 | 21 |
| bir | 28 | 8 |
| ir | 50 | 20 |
| codegen | 41 | 21 |
| llvm | 236 | 137 |
| asm | 45 | 22 |
| emit | 187 | 79 |
| link | 77 | 45 |
| eval | 120 | 64 |
| query | 191 | 105 |
| store_v2 | 37 | 14 |
| drive | 343 | 183 |
| diag | 27 | 10 |
| lsp | 11 | 5 |

Other notable test-heavy areas include `std/` (718 files, 316 test files) and `pkg/verify/` (42 files, 23 test files). These counts show the extent of the implementation and test surface; they do not prove test quality or coverage.

## 6. Deep-audit status

| Area | Inventory | Docs read | Core source inspected | Tests inspected | Status |
|---|---|---|---|---|---|
| Fi current language | yes | yes, current spec 0.6.7 | lexer/parser/typeck/AST, mutable-local change, codegen and CLI path | embedded tests/CI configured; not executed | broad static source pass; full test/semantic closure open |
| Fi bytecode and VM | yes | yes | complete fi-vm source file, IR codec and codegen paths | embedded VM tests read; not executed | full static VM pass; dynamic verification open |
| Fi JIT and LLVM | yes | yes | complete fi-jit and fi-llvm source files (3,635 and 3,433 lines), opcode support predicates, translation, type/stack analysis, runtime helpers and embedded tests | 85 JIT and 35 AOT tests read; not executed | full static source pass; runtime/differential verification open |
| Fi enforcement | yes | yes | CLI/enforcement source sample | CI and changelog | partial deep audit |
| Blood syntax | yes | guide and syntax README | AST/parser architecture sample | tree and test counts | partial deep audit |
| Blood ownership | yes | normative spec and guide | CFG, ownership flow/check/plan, diagnostics samples | test counts and named examples | partial deep audit |
| Blood BIR/prover | yes | prover README | BIR wire and verifier entry source | test inventory | partial deep audit |
| Blood effects/concurrency | yes | guides | not yet full source audit | test inventory | docs-led |
| Blood codegen/layout/backends | yes | targets/perf docs | layout and verifier samples | test inventory | partial deep audit |
| Blood package ecosystem | yes | package guide and README | not full package-by-package source audit | package tree | inventory/docs-led |
| Blood tools/apps/UI/crypto/TLS | yes | selected docs | not fully audited | not fully audited | inventory only |

## 7. Refreshed 0.6.7 / Blood dev observations

- Fi main advanced three commits beyond the 0.6.6 audit baseline and is now 0.6.7. The merge adds mutable local bindings, simple assignment statements, type-checker mutability metadata, Store-based lowering, a dedicated example and a CI step covering VM/JIT/LLVM AOT plus immutable-assignment rejection.
- Fi VM source was read in full at the refreshed branch. Chapter 15 records the static audit and newly confirmed semantic/robustness findings. The source test module was read but no test command was run.
- Blood dev advanced to c36ec4587dc838f9a89a657fc2cf1d967a7ba63e. The recursive tree now contains 9,481 blobs, 312 documentation/text files and 8,403 selected source/config files under the inventory suffix filter. This is inventory, not a complete source review.

- JIT and LLVM source files were fully read at the refreshed 0.6.7 source commit. Chapter 17 records the backend matrix and semantic mismatches; source-test counts are not test-pass evidence.

- Codegen, FIBC IR, diagnostics, SHA/HMAC, CLI orchestration and enforcement source files were fully read. Chapters 12 and 18 record the remaining codec and trust-boundary risks.\n\n## 8. Evidence and limitations

- Fi's CI runs formatting, Clippy with warnings denied, workspace tests, release build, version check, end-to-end examples, C/Python interop checks, source tests, standalone build, LLVM AOT checks and other targeted cases. Read the current workflow before relying on this summary.
- Blood's AGENTS.md directs contributors to the skill, style and invariants docs; its compiler workflow requires focused tests, area check/lint, development compiler build and finish gates. Blood's exact local commands depend on its installed toolchain and environment.
- No tests or benchmarks were executed during this remote repository-documentation audit. CI configuration and test files were inspected as evidence of intended validation, not as fresh execution results.
- The Blood benchmark README and WASM docs describe methodology; their published figures are not comparable to Fi's Fibonacci microbenchmark.
- The snapshot may change immediately after this date. All implementation packages must pin a refreshed baseline.

## 9. Audit closure criteria

This audit is closed only when every relevant directory has:
- a current owner and dependency map;
- key source files read;
- public and internal API inventory;
- test and CI map;
- documentation-to-code consistency check;
- security/resource/platform review;
- unresolved questions logged.

Until then, the status remains partial for the areas above.
