# 02 — Fi 0.6.7 current language contract

**Class:** current-state reference, not a future v1 design  
**Baseline:** `IamFILINT/fi@9b787ff916860bdec5c8cbe72953e9c98e69adc1`

This chapter records the language documented by the current implementation. It must not be read as a commitment that this exact surface is the final Fi 1.0 design.

## 1. Lexical contract

Identifiers are ASCII: `[A-Za-z_][A-Za-z0-9_]*`. Integer literals are signed 64-bit values; floats are IEEE-754 double literals. Strings use double quotes and documented escapes. Byte strings use `b"..."` and include `\xNN` escapes. Comments are `//` line comments and `/* ... */` block comments.

The lexer is byte-oriented and token spans are byte offsets. Diagnostics render line/column positions from these spans. Unicode source-position behavior requires explicit tests before any future UTF-8 identifier or display-column promise is made.

## 2. Types

| Type | Current meaning |
|---|---|
| `int` | signed 64-bit integer |
| `float` | IEEE-754 double |
| `bool` | boolean |
| `str` | UTF-8 string |
| `bytes` | byte sequence |
| `unit` | no value |
| `tensor[N, ...]` | fixed-shape float tensor with literal dimensions |
| `RecordName` | nominal declared record |

No implicit numeric conversion is permitted. The current type model also contains internal types for constraints, schemas, tool sets, function types and inference variables. The public spec does not define a general generic type system, Option/Result, enums, traits or pointer/reference types.

## 3. Declarations and functions

Top-level declarations currently include:
- `fn` functions;
- `record` declarations;
- `prompt` declarations;
- `tool` declarations;
- `optimize` blocks;
- `test` blocks;
- `extern` blocks.

Function shape:

```fi
fn name(param: type, ...) -> type effects io, agent {
    ...
}
```

The `effects` clause is optional. Declared effects must cover effects used in the function body. Current effects include `io`, `agent`, `ffi`, and `py` in the syntax/type model; check the exact diagnostic catalogue and current docs for user-facing status.

## 4. Expressions and statements

The language is expression-oriented: a block's tail expression supplies its value. Statements end with semicolons; the tail expression does not.

Current expression forms include literals, variables, unary and binary operators, calls, `if/else`, blocks, tensor literals, record literals, agent blocks, chain blocks, field access, byte indexing and slicing.

Current statements include `let`, `let mut`, identifier assignment, expression statements, `return`, `while`, `assert`, and `check`. Mutable locals are the first M4 slice added in 0.6.7; they do not imply references or borrowing.

Do not assume `for`, `match`, closures, compound assignment, field/index assignment, module imports, attributes or indentation-based blocks exist in the current parser.

## 5. Mutability (0.6.7)

Bindings are immutable by default. `let mut name: type = value;` declares a mutable local, and `name = expression;` assigns to that local. Assignment to an immutable binding or parameter is rejected with E0313; unknown targets use E0302; assignment values must match the binding type. Parameters remain immutable. The feature is implemented in the AST/parser/type checker and lowered to the existing FIBC Store opcode. It is not a borrow checker or ownership/memory-safety system. See chapter 16 for the source audit.

## 6. Records

Records are nominal top-level declarations. Fields may use primitive types or other declared records. Nested records are supported; direct and mutual recursive record types are rejected. Record literals must supply declared fields, and field access uses dot syntax. Record equality is structural in the documented implementation.

## 7. Agent, prompt, chain and tool language

An `agent "name" { ... }` block scopes `ask`, `ask_as`, `ask_tool` and `emit`. Enclosing functions must declare the `agent` effect.

Prompts are pure string-template functions. Chain blocks group trace-visible steps. Tools are declared as pure Fi functions and selected from typed tool sets.

Critical runtime truth: `ask`, `ask_as`, and `ask_tool` are deterministic local host stubs. They do not contact a live model provider. Traces show deterministic host operations, not proof of remote inference.

## 8. Constraints and optimization

Current ask constraints include:
- `choices`;
- `max_tokens`;
- `stop_at`;
- a dependency-free regex subset;
- `decoder` with deterministic candidate selection.

`optimize` blocks substitute candidate string literals into a named prompt, compile and run named source tests, and select the candidate that passes the most metrics. Ties keep the earlier candidate. `--write` patches the winning string literal into the source.

## 9. Tests and validation

Source-level `test` blocks are compiled into test functions and run on the VM. `@@assert` is test-only. `assert` is fatal; `check` is non-fatal and can emit trace information.

The current test runner uses one deterministic VM execution per test definition. The spec's tests may use the explicitly gated extern interfaces.

## 10. Builtins

The documented builtin family includes:
- output: `print`, `emit`;
- agent: `ask`, `ask_as`, `ask_tool`;
- schema/tools: `schema`, `tools`;
- constraints: `choices`, `max_tokens`, `stop_at`, `regex`, `decoder`;
- tensors: `tensor_fill`, `tensor_add`, `tensor_sum`, `tensor_shape`;
- bytes: `str_to_bytes`, `bytes_to_str`, `bytes_len`.

Exact signatures and effects are defined in `docs/spec.md`; the compiler implementation is the evidence when a prose table drifts.

## 11. Diagnostics and fail-closed policy

Diagnostic families include lexical `E01xx`, parse `E02xx`, type `E03xx`, effects `E04xx`, tensor `E05xx`, tests `E06xx`, enforcement `E07xx`, and runtime `R0xxx`. Stable codes are part of the current contract.

The current CLI treats every diagnostic, including warnings, as blocking for check/test/optimize/run/build. No partial code generation is intended for a program with diagnostics.

## 12. Extern interfaces

C externs are declared with `extern "C" from "..."` and are scalar-only in the current prototype. The VM uses Unix dynamic loading; JIT and LLVM support documented scalar C extern subsets. Calls are capability-gated and require explicit permission.

Python externs use a persistent subprocess worker and a length-prefixed protocol. Supported values include scalar int/float/bool/str/bytes/unit. Python calls are capability-gated and map bridge/import/call failures to runtime diagnostics.

This is not direct Rust crate integration, Rust ABI support, embedded CPython, automatic binding generation, or a general opaque-handle system.

## 13. Syntax draft conflict

`docs/SYNTAX_DRAFT.md` contains indentation-based syntax, `for`, generics, Option/Result, modules, pointer syntax, and other future sketches. These conflict with the current brace/semicolon parser and are marked TBD in places. They are proposals, not the current language contract.

**Implementation prohibition:** no parser migration or syntax replacement may be derived from this draft without an owner-approved decision record and a migration plan.
