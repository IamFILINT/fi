# Fi language specification

Fi is expression-oriented. A block's value is its last expression. Statements end
with `;`, but a trailing expression does not.

## Lexical structure

- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`
- Integers: decimal digits, optional leading `-` handled as unary operator
- Floats: digits `.` digits
- Strings: `"..."` with `\\`, `\"`, `\n`, `\t`
- Byte literals: `b"..."` with `\\`, `\"`, `\n`, `\t`, `\xNN`
- Indexing: `b[i]` returns `int`; slicing: `b[start..end]` returns `bytes` (clamped to bounds)
- Comments: `//` to end of line, `/* ... */`
- Keywords: `fn`, `let`, `test`, `record`, `prompt`, `chain`, `optimize`, `tool`, `candidates`, `metrics`, `if`, `else`, `while`, `return`, `assert`, `check`, `agent`, `effects`, `extern`, `true`, `false`

## Types

| Type | Meaning |
| --- | --- |
| `int` | signed 64-bit integer |
| `float` | IEEE-754 double |
| `bool` | boolean |
| `str` | UTF-8 string |
| `bytes` | byte sequence (hex escapes `\xNN`) |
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

## Variables and assignment

```
let x: int = 1;          // immutable binding
let mut y: int = 1;      // mutable binding
y = y + 1;               // assignment to a mutable local
```

A binding is immutable by default. Assignment to a binding declared without
`mut` fails with `E0313`. Assignment to an unknown name fails with `E0302`.
The value type must match the binding type (`E0301`). Parameters are immutable.

## Expressions

Literals, variables, unary `-` and `!`, binary operators (arithmetic, comparison,
`&&`, `||`), calls, `if`/`else`, blocks, tensor literals `[1.0, 2.0]`, record literals
(`Name { field: expr, ... }`), agent blocks, and record field access (`value.field`).
Byte sequences (`bytes`) concatenate with `+`.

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

Records are nominal top-level declarations with primitive fields. A field can also
use another declared record as its type, so records can nest. Record types cannot
be recursive (directly or through other records):

```
record Person {
    name: str,
    age: int,
    active: bool,
    score: float,
}
```

Record literals construct values directly:

```
let p: Person = Person { name: "Fi", age: 1 };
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
Tests may call extern C/Python functions; enable them with `fi test --allow-ffi` or
`fi test --allow-py` (plus the relevant allowlists).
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
| `print(x: int or float or bool or str or bytes) -> unit` | prints to stdout | `io` |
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
| `str_to_bytes(s: str) -> bytes` | UTF-8 encode a string to bytes | pure |
| `bytes_to_str(b: bytes) -> str` | strict UTF-8 decode; fails with `R0015` on invalid UTF-8 | pure |
| `bytes_len(b: bytes) -> int` | byte length | pure |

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

Events include `trace`, `check_failed`, `agent_emit`, `ask`, `tool_call`,
`tool_result`, `ffi_call`, and `py_call`. The `step` is the VM instruction count, which makes traces reproducible
for a fixed program and seed.

`fi run --stream` emits deterministic chunk events for `ask` responses. Human-readable
output uses `[stream] <chunk>` lines; with `--trace-jsonl`, events use the kinds
`stream_start`, `stream_chunk`, and `stream_end`. Chunks are the whitespace-separated
tokens of the response in order, so streaming never introduces nondeterminism.

## Error model

Diagnostics use stable codes:

- `E01xx` lexing
- `E02xx` parsing
- `E03xx` typing, including `E0311` invalid `optimize` blocks, `E0312` invalid tool calls,
  and `E0313` assignment to an immutable binding
- `E04xx` effects, including `E0403` agent scope and `E0406` impure prompt or tool bodies
- `E05xx` tensor shapes
- `E06xx` tests
- `E07xx` enforcement challenges, fix receipts, and attestations
- `R0xxx` runtime, including `R0009` assertion failure, `R0010` constraint failure,
  `R0011` missing test bytecode, `R0012` invalid schema or field access, `R0013`
  invalid tool calls, `R0014` integer overflow, `R0015` invalid UTF-8 bytes, and
  `R0016` bytes index out of bounds

Every diagnostic carries a source span, a message, and where possible a fix hint.
The compiler collects multiple errors in one pass instead of stopping at the first.

Enforcement is fail-closed: `fi check`, `fi test`, `fi optimize`, `fi run`, and
`fi build` treat *every* diagnostic, including warnings, as blocking. There are no
suppression flags and no partial codegen; a program with any diagnostic is not
executed or written.

## Enforcement gate

`fi enforce <file.fi>` is the human-first repair gate for generated code. It
performs strict analysis, then:

1. If any diagnostic exists, writes a readable problem and proof template under
   `<source-dir>/.fi/enforce/` (`.problem.txt`, `.proof.txt`). It exits `1`.
2. If the source is clean, requires at least one `test` block and runs all tests.
3. If an open problem exists, it verifies the proof against the problem,
   toolchain fingerprint, current source hash, and all tests. Every baseline
   test must still exist with the same definition hash; removed or edited
   baseline tests fail closed with `E0704`. Baseline test bodies are also
   hashed; evidence that copies a baseline body fails closed with `E0704`.
   Every problem diagnostic must be resolved with `status=fixed` and at least
   one **new** passing regression test not in the baseline; that test must
   contain an `assert` statement. The suite of all test hashes is hashed and
   bound into the approval.
4. With `FI_ENFORCE_KEY` configured, Fi writes/verifies a hidden `.approval`
   MAC. With `FI_ENFORCE_TRUSTED` active, Fi requires an existing approval and
   verifies its MAC; it does not create one. `FI_ENFORCE_PREV_KEYS` lists
   comma-separated previous keys that verification also accepts, so keys can
   rotate without losing old approvals. In local no-key mode an existing
   matching approval is accepted without MAC.
5. Fi appends hash-chained events to `.fi/enforce/<stem>.history`
   (`fi-audit-v1`): `problem`, `rejected`, and `verified`. Before any other
   work, Fi checks the chain. A broken chain fails closed with `E0708`.

Artifacts:

- `fi-problem-v1` (`.problem.txt`): toolchain, problem id, source hash,
  baseline tests and their definition and body hashes, diagnostics, SHA-256 seal.
- `fi-proof-v1` (`.proof.txt`): toolchain, problem id, source hash,
  `resolution <id> fixed <summary>`, `evidence <id> test <name>`, SHA-256 seal.
- `fi-approval-v1` (`.approval`, hidden): key id, toolchain, problem, source,
  proof hash, test-suite hash, HMAC-SHA256 MAC. Not a human workflow artifact.
- `fi-audit-v1` (`.history`): append-only hash-chained events. Each entry has
  sequence number, event, problem, source hash, suite hash, previous hash, and
  its own SHA-256 hash.

CLI:

```sh
fi enforce <file.fi>
fi enforce <file.fi> --proof <file>
fi enforce <file.fi> --json
fi enforce <file.fi> --allow-ffi [--allow-ffi-lib <path>] [--allow-py] [--allow-py-module <name>]
```

`--json` emits `status: problem|passed|failed|error` with stable `E07xx` codes.
No old `--receipt/--attest/sign-receipt/verify-attestation` commands are exposed.

## Extern interop (prototype)

Extern declarations bind host libraries/modules into Fi without modifying upstream source:

```fi
extern "C" from "./libffi_math.so" {
    fn add_i64(a: int, b: int) -> int;
}

extern "Python" from "math" {
    fn factorial(n: int) -> int;
}
```

- `"C"` externs carry the `ffi` effect; `"Python"` externs carry the `py` effect.
- Callers must declare the effect (`fn main() -> int effects ffi, py, io { ... }`).
- Prototype types: C takes `int`/`float`/`bool` and returns `int`/`float`/`bool`/`unit`; Python additionally takes/returns `str`.
- Capability gates: C calls require `--allow-ffi` (optional `--allow-ffi-lib`); Python calls require `--allow-py` (optional `--allow-py-module`). A Python module allowlist entry covers that module and its dotted submodules. Blocked calls fail with `R0103`.
- C uses `dlopen`/`dlsym` on Unix. Python starts a persistent `python3`/`python` worker on the first call, imports modules once, and uses a length-prefixed binary protocol; Python exceptions (including import failures) map to `R0102`, missing interpreters to `R0101`.

## Bytecode

`fi build` writes a `FIBC` binary: little-endian, version `FORMAT_VERSION`, with a function table
and a flat stack-machine instruction stream. Function names beginning with
`$test$` are generated from `test` blocks; names beginning with `$tool$` are generated
from `tool` declarations. `fi run` executes `main` on the Fi VM, while `fi test`
executes each generated test function. Decoding rejects bad magic, unsupported
versions, truncated streams, duplicate functions, and trailing bytes.


## Execution backends and feature coverage

The language front end performs lexing, parsing, type checking, and lowering
before execution or code generation. The default `fi run` path executes Fi
bytecode on the VM. The VM is the reference backend and currently has the
broadest language-feature coverage.

- `fi run <file.fi>`: compile and execute through the VM.
- `fi run <file.fi> --jit`: attempt Cranelift JIT execution. Unsupported
  operations or JIT compilation failures fall back to the VM.
- `fi build <file.fi>`: write FIBC bytecode by default.
- `fi build <file.fi> --standalone`: copy the Fi executable and append an
  embedded FIBC payload, producing a standalone bytecode executable.
- `fi build <file.fi> --backend llvm`: compile the supported subset through
  LLVM and link a native executable. This path does not silently provide VM
  semantics for unsupported operations; unsupported programs fail to build.

The backends are not feature-equivalent. Cranelift support is strongest for
scalar arithmetic, control flow, direct calls, strings, records, bytes,
validation, printing, and supported C extern calls. Some JIT implementations
are Unix-only. Agent/prompt operations and tensor operations remain on the VM
path when JIT is requested.

LLVM AOT supports the documented primitive and record operations, control flow,
direct calls, printing, byte conversions, validation, and the supported C
extern subset. It does not currently implement the VM's agent/prompt runtime
or tensor execution. Check the release notes and backend documentation before
assuming that a particular program can be compiled by every backend.

## Deterministic agent host operations

The language currently defines `ask`, `ask_as`, and `ask_tool` as
deterministic host operations. The current host implementation is a local stub:
it does not contact an external LLM provider. The prompt, schema, constraints,
tool declarations, and seed determine stable outputs so programs and tests
remain reproducible.

A non-zero `--seed` changes the stable generated values and tool selection.
It does not enable random sampling or live model inference. A future host
provider can implement these operations, but provider integration is outside
the current language/runtime implementation.
