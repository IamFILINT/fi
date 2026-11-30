# Changelog

All notable changes to Fi are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
Semantic Versioning.

## [Unreleased]

### Added

- Typed tool declarations with `tool`, `tools(...)`, and `ask_tool(...)`.
  Tool sets must name declared tools with a common return type and execute
  deterministic pure tool bodies.
- `E0312` diagnostics for invalid tool declarations and tool calls.
- `R0013` diagnostics for invalid toolsets or missing compiled tool functions.

### Changed

- `fi check` also reports tool declarations.

## [0.3.0] - 2026-11-29

### Added

- `fi run --stream` emits deterministic chunk events for `ask` responses.
- `optimize` blocks and `fi optimize` score prompt candidates against source-level
  test metrics, with optional `--write` source patching.
- `E0311` diagnostics for invalid optimizer declarations.

### Changed

- `fi check` also reports optimize blocks.

## [0.2.0] - 2026-11-29

### Added

- Typed structured outputs with `record`, `schema("Name")`, `ask_as`, nominal
  record values, and field access.
- Validation statements `assert` and `check`.
- Generation constraints `choices`, `max_tokens`, `stop_at`, `regex`, and
  `decoder`, with deterministic `R0010` failures.
- Source-level `test` blocks and the `fi test` command.
- Hardened FIBC decoding, explicit format versioning, stable traces,
  `--trace-jsonl`, and `--seed N`.
- Composable `prompt` declarations and trace-visible `chain` workflow blocks.
- String concatenation with `+`, including prompt bodies.
- `fi --version` for release identification.

### Changed

- `Value::Record` and `Op::GetField` are part of the bytecode format;
  `FORMAT_VERSION` is now `2`.
- `fi check` reports functions, records, prompts, and tests.

## [0.1.0] - 2026-11-29

### Added

- Initial compiler pipeline: source, lexer, parser, AST, type/effect/shape
  checking, IR, FIBC bytecode, and stack VM.
- CLI commands `check`, `run`, `build`, `dis`, and `explain`.
- Typed effects, tensor shapes, stable diagnostics, and deterministic `ask`.
