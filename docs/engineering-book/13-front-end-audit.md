# 13 — Front-end audit: lexer, parser, AST and type checker

**Audit target:** Fi front-end at branch `docs/engineering-book-v2`, commit `026ce6f8e9a66b1fe67344f22d240d55b1be5df2` (source baseline inherited from the Fi 0.6.6 snapshot).  
**Scope actually read:** `fi-syntax/src/lib.rs`, `fi-lexer/src/lib.rs`, `fi-parser/src/lib.rs`, `fi-typeck/src/lib.rs`, `docs/spec.md`, `docs/SYNTAX_DRAFT.md`, and selected examples.  
**Status:** source-level pass with unresolved runtime/test validation. This is not a claim that the full front-end test suite has passed.

## 1. Pipeline and data model observed

The public pipeline represented by the inspected crates is:

1. Lexer produces `Token { kind, span }` values and a `DiagnosticBag`.
2. Parser consumes the token vector and returns a `Program` plus diagnostics.
3. The AST is defined in `fi-syntax`; source spans are byte-offset ranges shared with diagnostics.
4. Type checking builds record/signature tables, checks tools/prompts/tests/functions, and accumulates diagnostics.
5. The code generator consumes the checked AST and lowers it to the shared Fi IR/FIBC contract (the later lowering stages are outside this chapter's detailed audit).

The AST currently contains top-level functions, tests, records, prompts, optimize declarations, tools and extern blocks. Expressions include literals, calls, if/block, tensors, agent/chain scopes, record access/index/slice and record literals. It does not currently model assignment statements, mutable bindings, loops other than `while`, `for`, `match`, pointer/reference types, generic parameters, Option or Result.

## 2. Confirmed source observations

### FE-OBS-001 — The implemented grammar is brace-delimited and semicolon-sensitive

**Evidence:** `Parser::block` requires `{`, consumes statement forms, and treats a non-semicolon-terminated expression as the block tail. `let`, `return`, `assert`, `check`, and test assertions require semicolons. Function, record, prompt, tool, extern and expression-block parsing use braces.

**Implication:** `docs/spec.md` is broadly aligned with the implementation's concrete block shape. `docs/SYNTAX_DRAFT.md` is not a normative grammar: it calls the current prototype indentation-based while showing brace syntax, and also describes unimplemented v1 syntax. A coding agent must not use that draft as an implementation contract.

### FE-OBS-002 — Lexical identifiers are ASCII-only

**Evidence:** `lex_ident` accepts ASCII letters/underscore initially and ASCII alphanumeric/underscore thereafter. String and byte literal contents are decoded as UTF-8 characters; byte literals encode non-escaped Unicode characters as UTF-8 bytes.

**Implication:** Unicode identifiers are not part of the current lexical contract. This is consistent with the identifier expression in `docs/spec.md`; do not expand identifier rules without a language-owner decision and normalization/security review.

### FE-OBS-003 — String and byte literal escape sets differ

**Evidence:** string literals accept `\\\\`, `\\"`, `\\n`, `\\t`, and `\\r`. Byte literals accept those plus `\\xNN`. Invalid escapes add diagnostics. Newlines terminate unterminated literals.

**Implication:** The spec's string escape list currently omits `\\r`, although the lexer accepts it. This is a documentation mismatch to reconcile; do not remove behavior silently.

### FE-OBS-004 — Integer literals are parsed as positive i64 tokens before unary negation

**Evidence:** `lex_number` parses the digit sequence directly as `i64`; `-` is a separate token parsed by `unary_expr`.

**Implication:** The mathematically valid signed minimum `-9223372036854775808` cannot be represented through the current positive-token-first path: its magnitude exceeds `i64::MAX`, so lexing reports “integer literal is too large” before unary negation is applied. This boundary needs an explicit language decision and regression test. A future fix must preserve overflow diagnostics for genuinely out-of-range literals.

### FE-OBS-005 — Tensor dimensions are stored as host `usize`

**Evidence:** `TypeKind::Tensor(Vec<usize>)`; parser accepts positive `i64` dimension tokens and casts them to `usize`.

**Implication:** The accepted dimension domain is host-width-dependent. On a 32-bit target, a positive dimension larger than `usize::MAX` can truncate during the cast. The language needs a target-independent dimension bound and checked conversion before cross-platform guarantees can be made.

## 3. Confirmed parser robustness issue

### FE-BUG-001 — Top-level parser can fail to make progress after a malformed function header

**Severity:** P1 — parser termination / denial-of-service risk on malformed source.

**Evidence:**
- `Parser::program` loops until EOF and dispatches to `function()` whenever the current token is `Fn`.
- `Parser::expect` reports a diagnostic but does not advance when the expected token is absent.
- `ident`, `params`, `type_ref`, and `block` can each return without consuming the unexpected token.
- A minimal malformed prefix such as `fn fn` leaves the second `Fn` token current after the first `function()` returns. The top-level loop sees `Fn` again and repeats the same parse path.

**Required confirmation:** Add a parser regression test with a bounded execution timeout (or a direct progress assertion) proving the parser returns diagnostics for malformed input rather than hanging. Also test malformed record, prompt, tool and extern declarations.

**Required implementation constraint for the future agent:** Every top-level parse iteration must either consume at least one token, reach EOF, or explicitly synchronize to a later top-level boundary. Do not solve this by blindly incrementing inside `expect`, because nested productions need context-aware recovery. A safe design is to add a parser progress invariant and production-specific synchronization points.

**Acceptance criteria:**
- `parse("fn fn")` terminates and returns diagnostics.
- Truncated declarations at every required-token boundary terminate.
- Valid source produces byte-for-byte equivalent AST behavior and no new diagnostics.
- Recovery does not swallow the next valid top-level declaration after a malformed declaration.
- Fuzzed token streams cannot cause a non-progress loop.

## 4. Type-checker architecture observed

The type checker uses a multi-pass structure:
1. collect record declarations and detect recursive record graphs;
2. collect function, prompt and extern signatures;
3. collect tool signatures;
4. check tools and prompts;
5. check tests, optimization declarations and functions.

Lexical environments are represented as a stack of hash maps. Type equality/unification and expression checking are centralized in the type checker. Function effects are compared against declared effect sets; tests are given the complete current effect set. Tool and prompt bodies are required to remain pure. Record literals are checked against declared fields, with duplicate and unknown fields diagnosed.

This is an implementation description, not a proof of type-system soundness. The complete type-checker test matrix, recursion/termination properties, diagnostic recovery and all runtime/codegen correspondences remain open.

## 5. Additional review targets — not yet findings

The following questions must be closed before this audit package can be marked complete:

- Whether short-circuit operators have matching semantics in parser lowering, VM, JIT and LLVM.
- Whether return-path analysis is sound for nested blocks, short-circuit expressions, loops and conditionals.
- Whether parser recovery preserves later valid declarations in every malformed production.
- Whether duplicate declarations consistently avoid signature-table overwrite and misleading cascaded diagnostics.
- Whether record-cycle detection handles all declaration-order permutations and reports useful source spans.
- Whether effect propagation through nested calls, agent scopes, chains and externs is consistent across all backends.
- Whether every diagnostic code/message/help string is represented accurately in the diagnostic catalogue.
- Whether the lexer/parser/type checker have unit, property and fuzz tests; repository tree inventory alone is not test evidence.

## 6. Work package for the coding agent

**Package:** `FI-FE-ROBUSTNESS-001`  
**Goal:** make malformed-source parsing total with respect to termination and establish checked numeric-boundary behavior.  
**Allowed files:** initially `crates/fi-parser/src/lib.rs`, `crates/fi-lexer/src/lib.rs`, and their direct test modules. Any change to AST or public syntax requires a separate owner-approved package.  
**Forbidden:** changing accepted grammar, changing public diagnostic code meanings, introducing new syntax, refactoring the entire parser, or modifying VM/JIT/LLVM.

**Sequence:**
1. Add failing regression tests for the malformed `fn fn` case and truncated forms.
2. Add a parser progress invariant and context-aware recovery.
3. Add a boundary test for `i64::MIN`; present the smallest compatible lexer/parser design for owner review before changing literal semantics.
4. Add 32-bit-safe tensor dimension validation tests; do not silently clamp or truncate.
5. Run formatting, Clippy, targeted crate tests and full workspace tests.
6. Report exact commands, exit codes, test names, changed paths and remaining limitations.

**Resource policy:** do not build LLVM or run expensive whole-workspace jobs until the targeted front-end tests pass. No benchmark is required for a parser termination fix; a small malformed-input corpus and bounded fuzz run are required.

## 7. Audit closure state

This chapter adds source evidence and one high-confidence parser termination finding. It does not close FI-AUD-002. Closure requires full source/test review, all listed review targets, regression evidence, and exact CI/test results.
