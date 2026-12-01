# Fi language specification

Fi is expression-oriented. A block's value is its last expression. Statements end
with `;`, but a trailing expression does not.

## Lexical structure

- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`
- Integers: decimal digits, optional leading `-` handled as unary operator
- Floats: digits `.` digits
- Strings: `"..."` with `\\`, `\"`, `\n`, `\t`
- Comments: `//` to end of line, `/* ... */`
- Keywords: `fn`, `let`, `test`, `record`, `prompt`, `chain`, `optimize`, `tool`, `candidates`, `metrics`, `if`, `else`, `while`, `return`, `assert`, `check`, `agent`, `effects`, `true`, `false`

## Types

| Type | Meaning |
| --- | --- |
| `int` | signed 64-bit integer |
| `float` | IEEE-754 double |
| `bool` | boolean |
| `str` | UTF-8 string |
| `unit` | no value |
| `tensor[N, M, ...]` | fixed-shape float tensor, dimensions are integer literals |
| `RecordName` | nominal record declared at the top level |

Types are invariant. There are no implicit numeric conversions.

## Functions

```
fn name(param: type, ...) -> type effects io, agent {
    ...
}
```

`effects` is optional. Declared effects must cover every effect used in the body;
missing declarations are errors, not warnings.

## Expressions

Literals, variables, unary `-` and `!`, binary operators (arithmetic, comparison,
`&&`, `||`), calls, `if`/`else`, blocks, tensor literals `[1.0, 2.0]`, agent blocks,
and record field access (`value.field`).

Agent blocks are typed scopes for model interaction:

```
agent "researcher" {
    let answer: str = ask("Explain shape checking");
    emit(answer);
}
```

Inside an agent block, `ask`, `ask_as`, `ask_tool`, and `emit` are available and the
enclosing function must declare the `agent` effect.

`ask` accepts optional constraints produced by pure builtins:

```
agent "classifier" {
    let label: str = ask("Classify", choices("safe", "review"), max_tokens(2), stop_at("."));
    let code: str = ask("Code", choices("A1", "B2"), regex("[A-Z][0-9]"), decoder("greedy", 2));
    emit(label);
}
```

- `choices("a", "b", ...)` restricts the deterministic response to the given values.
- `max_tokens(n)` requires the response to contain at most `n` whitespace-delimited tokens.
- `stop_at("END")` truncates the response at the first occurrence of the phrase.
- `regex(pattern)` requires the response to contain a match. The dependency-free subset supports
  literals, `.`, character classes with ranges and negation, `+`, `*`, `?`, `^`, `$`, and escapes.
- `decoder(mode, width)` restricts deterministic candidate choices. `greedy` uses the first
  choice; `beam` and `sample` use the first `width` choices. Modes are `greedy`, `beam`, and
  `sample`.

Constraints are checked after stop-phrase truncation. Invalid constraints fail with `R0010`.

## Records and typed outputs

Records are nominal top-level declarations with primitive fields:

```
record Person {
    name: str,
    age: int,
    active: bool,
    score: float,
}
```

`schema("Person")` produces a schema value for a declared record. Inside an agent
block, `ask_as("prompt", schema("Person"))` returns a `Person` value:

```
agent "profile" {
    let person: Person = ask_as("Describe a person", schema("Person"));
    assert person.name == "name", "canonical name";
}
```

Fields are read with `person.name`. Seed `0` generates canonical values (`0`,
`false`, and the field name for strings); other seeds generate stable values from
the prompt, field name, and seed. Records compare structurally. Invalid schemas
fail with `R0012`.

## Prompt composition

Top-level `prompt` declarations are pure string templates that can be called like
functions. `chain` blocks group a sequence of steps in an agent workflow:

```
prompt Greeting(name: str) -> str { "Hello, " + name }

agent "workflow" {
    let message: str = Greeting("Fi");
    let label: str = chain "classify" { ask(message, choices("safe", "review")) };
    emit(label);
}
```

Prompt bodies cannot use `ask`, `ask_as`, `ask_tool`, or `emit`; they are inlined at call sites.
String values concatenate with `+`, including in prompt bodies. `chain` blocks require
the `agent` effect and produce their tail expression's value.
Trace events include `chain:start:<name>` and `chain:end:<name>`.

## Typed tools

Top-level `tool` declarations are pure functions that an agent may call through
`ask_tool`. Parameters must be `int`, `float`, `bool`, or `str`:

```
tool Search(query: str) -> str {
    "result for " + query
}

tool Lookup(term: str) -> str {
    "lookup " + term
}

agent "research" {
    let answer: str = ask_tool("Find Fi", tools(Search, Lookup));
    emit(answer);
}
```

`tools(...)` accepts only declared tool names and rejects duplicates. Every tool in
one set must have the same return type, which becomes the type of `ask_tool`.
Tool bodies cannot use agent or I/O effects; violations fail with `E0406`.
Seed `0` selects the first tool and generates canonical arguments; other seeds
select a tool and generate arguments from a stable hash of the seed, prompt, and
parameter name. Tool calls emit `tool_call` and `tool_result` trace events.

## Validation statements

```
assert condition, "message";
check condition, "message";
```

Both statements require a `bool` condition. The optional message must be a string literal.
`assert` is fatal and fails with `R0009` when the condition is false. `check` is non-fatal
and emits a trace event when run with `fi run --trace`.

## Tests

```
test "name" {
    @@assert condition, "message";
}
```

Test blocks live at the top level alongside functions. `@@assert` is a test-only
assertion that fails the test with `R0009` when its `bool` condition is false.
Test bodies may use `io` and `agent` effects without an `effects` clause.

`fi test <file.fi>` typechecks the source and runs every test block against the
same deterministic VM used by `fi run`. No `main` function is required.

## Optimization

Top-level `optimize` blocks score candidate strings for a prompt using test blocks
as metrics:

```
prompt Greeting(name: str) -> str { "Hello, " + name }

test "greeting" {
    @@assert Greeting("Fi") == "Hello, Fi", "canonical greeting";
}

optimize "greeting" {
    prompt Greeting;
    candidates "Hi, ", "Hello, ";
    metrics "greeting";
}
```

`fi optimize <file.fi>` replaces the first string literal in the target prompt body
with each candidate, compiles the result, and runs each named test. The candidate
passing the most metric tests wins; ties keep the earlier candidate. Each prompt may
be optimized once. `fi optimize <file.fi> --write` patches the winning string literal
into the source file. Invalid targets, empty candidate or metric lists, unknown tests,
and duplicate prompt targets fail with `E0311`.

## Builtins

| Function | Signature | Effect |
| --- | --- | --- |
| `print(x: int or float or bool or str) -> unit` | prints to stdout | `io` |
| `emit(s: str) -> unit` | emits an agent event | `agent` |
| `ask(prompt: str, constraints: constraint...) -> str` | deterministic model stub with validation | `agent` |
| `schema(name: str) -> schema(Name)` | schema for a declared record | pure |
| `ask_as(prompt: str, schema: schema(Name)) -> Name` | deterministic typed model stub | `agent` |
| `tools(name: tool...) -> tools(Name...)` | typed set of declared tools | pure |
| `ask_tool(prompt: str, tools: tools(Name...)) -> T` | deterministic tool call with a shared return type `T` | `agent` |
| `choices(value: str...) -> constraint` | allowed-response constraint | pure |
| `max_tokens(limit: int) -> constraint` | token budget constraint | pure |
| `stop_at(phrase: str) -> constraint` | stop-phrase constraint | pure |
| `regex(pattern: str) -> constraint` | dependency-free regex validation constraint | pure |
| `decoder(mode: str, width: int) -> constraint` | deterministic decoder candidate constraint | pure |
| `tensor_fill(dims: int..., value: float) -> tensor[...]` | creates a tensor | pure |
| `tensor_add(a, b) -> tensor[...]` | shape-checked elementwise add | pure |
| `tensor_sum(t) -> float` | sums all elements | pure |
| `tensor_shape(t) -> str` | shape as a string | pure |

`ask`, `ask_as`, and `ask_tool` are deliberately deterministic: they return stable
values derived from the prompt so tests and CI are reproducible. A real provider can be
plugged into the host API later without changing language semantics. `fi run --seed N`
changes the host seed using a stable hash; seed `0` preserves the default first-choice
behavior, canonical record values, and the first tool in a tool set.

## Tracing

`fi run --trace` prints human-readable trace lines. `fi run --trace-jsonl` prints
one JSON object per event instead:

```
{"step":12,"kind":"agent_emit","message":"safe"}
```

Events include `trace`, `check_failed`, `agent_emit`, `ask`, `tool_call`, and
`tool_result`. The `step` is the VM instruction count, which makes traces reproducible
for a fixed program and seed.

`fi run --stream` emits deterministic chunk events for `ask` responses. Human-readable
output uses `[stream] <chunk>` lines; with `--trace-jsonl`, events use the kinds
`stream_start`, `stream_chunk`, and `stream_end`. Chunks are the whitespace-separated
tokens of the response in order, so streaming never introduces nondeterminism.

## Error model

Diagnostics use stable codes:

- `E01xx` lexing
- `E02xx` parsing
- `E03xx` typing, including `E0311` invalid `optimize` blocks and `E0312` invalid tool calls
- `E04xx` effects, including `E0403` agent scope and `E0406` impure prompt or tool bodies
- `E05xx` tensor shapes
- `E06xx` tests
- `E07xx` enforcement challenges, fix receipts, and attestations
- `R0xxx` runtime, including `R0009` assertion failure, `R0010` constraint failure,
  `R0011` missing test bytecode, `R0012` invalid schema or field access, `R0013`
  invalid tool calls, and `R0014` integer overflow

Every diagnostic carries a source span, a message, and where possible a fix hint.
The compiler collects multiple errors in one pass instead of stopping at the first.

Enforcement is fail-closed: `fi check`, `fi test`, `fi optimize`, `fi run`, and
`fi build` treat *every* diagnostic, including warnings, as blocking. There are no
suppression flags and no partial codegen; a program with any diagnostic is not
executed or written.

## Enforcement gate

`fi enforce <file.fi>` is the repair gate for generated code. It performs the same
strict analysis as `fi check`, then:

1. If any diagnostic exists, writes a challenge beside the source file at
   `<source-dir>/.fi/enforce/<name>.challenge`, listing every diagnostic with a stable
   challenge id, code, severity, span, message, help text, and the current
   baseline test names. It exits `1`.
2. If the source is clean, requires at least one `test` block and runs all tests.
   It exits `0` only when the source is diagnostic-free and every test passes.

A clean run with an existing open challenge must be resolved with a receipt; the
gate does not silently overwrite an open challenge.

`fi enforce <file.fi> --receipt <receipt>` verifies a fix receipt against the
challenge and the current source:

- the receipt must be sealed, name the same challenge id, use the current
  toolchain fingerprint, and bind to the current source hash;
- the current source must have zero diagnostics;
- every test must pass;
- every challenge diagnostic needs a `fixed` resolution with verifier `fi-test`;
- every resolution must name at least one *new* passing regression test that did
  not exist in the challenge baseline.

`fi enforce <file.fi> --receipt <receipt> --attest <file>` writes a CI-authority
attestation after the receipt passes. `--attest-verify <file>` verifies an
attestation against the current receipt while the challenge still exists.
`fi verify-attestation <file> --receipt <receipt> [--source <source>]` verifies
the attestation and receipt without needing the challenge, which is the
release-gate form. Passing `--source` also binds the attestation to the current
source hash. All attestation commands require the CI-only `FI_ENFORCE_KEY`
environment variable, which must be at least 16 bytes. `FI_ENFORCE_KEY_ID`
optionally names the key for rotation and defaults to `default`. The attestation
is line-oriented and tab-separated:

```
fi-attest-v1
key_id<TAB><key-id>
toolchain<TAB><toolchain-fingerprint>
challenge<TAB><challenge-id>
source<TAB><sha256-of-repaired-source>
receipt<TAB><sha256-of-receipt-file>
mac<TAB><64-hex-digit-hmac-sha256>
```

The MAC covers every line before the `mac` line and is computed with
HMAC-SHA256 over `FI_ENFORCE_KEY`. Verification recomputes the MAC and binds the
toolchain, challenge id, source hash, and exact receipt hash. A local agent can
write a receipt without the key, but cannot produce an attestation that a
CI-held key will accept. Use `fi verify-attestation` in a release job with the
same key after `fi enforce` has passed and removed the challenge. In GitHub
Actions, store the key as the `FI_ENFORCE_KEY` repository secret; fork pull
requests do not receive it, so CI falls back to a non-secret test key for the
format round trip. Branch protection must prevent agents from editing the
workflow that receives the secret.

`fi enforce --json` writes machine-readable status to stdout while diagnostics stay
on stderr. Challenge output uses `"status":"challenge"` with the challenge id,
toolchain, source hash, baseline tests, and diagnostic records. A passing receipt
uses `"status":"passed"`; failures use `"status":"error"` or
`"status":"failed"` with stable codes, including `E0706` for attestation key or
MAC failures and `E0707` for attestation/receipt mismatches.

The receipt format is line-oriented and tab-separated:

```
fi-receipt-v2
toolchain<TAB>fi-<version>-<rustc-fingerprint>-<catalog-fingerprint>
challenge<TAB><challenge-id>
source<TAB><sha256-of-repaired-source>
resolution<TAB><diagnostic-id><TAB>fixed<TAB>fi-test<TAB><summary>
evidence<TAB><diagnostic-id><TAB>test<TAB><test-name>
seal<TAB><64-hex-digit-sha256>
```

Text fields escape `\\`, `\t`, `\n`, and `\r`. The seal covers every line before
the `seal` line. Challenges use the same escaping and sealing rules. A receipt is
accepted only when the compiler revalidates the code and tests itself; the receipt
is an audit record, not a substitute for recompilation. Receipt seals are SHA-256
integrity digests, not public-key signatures. Attestations use HMAC-SHA256 with a
CI-held key. Recompilation, source-hash binding, test execution, and the CI secret
are the security boundary; branch protection must prevent agents from editing the
workflow that holds the key.

## Bytecode

`fi build` writes a `FIBC` binary: little-endian, version `FORMAT_VERSION`, with a function table
and a flat stack-machine instruction stream. Function names beginning with
`$test$` are generated from `test` blocks; names beginning with `$tool$` are generated
from `tool` declarations. `fi run` executes `main` on the Fi VM, while `fi test`
executes each generated test function. Decoding rejects bad magic, unsupported
versions, truncated streams, duplicate functions, and trailing bytes.
