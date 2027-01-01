# AI-related language features in Fi

This document describes what Fi can express today for deterministic,
testable agent-style programs. It also separates those language features from
something Fi does **not** provide yet: a built-in connection to a real LLM
provider.

## The important distinction

The current `ask`, `ask_as`, and `ask_tool` implementations are deterministic
host stubs. They do not send prompts to OpenAI, Gemini, or another model. Their
outputs are generated locally from the prompt, declared constraints, schema,
tool set, and seed. This makes examples, tests, and CI repeatable.

The language surface is designed so a real provider can later be connected
through the host API without changing the source-level shape of these
operations. That provider integration is not part of the current implementation.

## Implemented language features

| Capability | Fi syntax | What it does today |
| --- | --- | --- |
| Agent scope | `agent "name" { ... }` | Marks a block where agent builtins can be used. |
| Text request | `ask("prompt")` | Returns a deterministic `str` stub, not a live model response. |
| Structured output | `record`, `schema("Name")`, `ask_as(...)` | Produces a typed record with stable canonical or seed-derived field values. |
| Allowed choices | `choices("yes", "no")` | Restricts and validates the returned text against the declared choices. |
| Token limit | `max_tokens(32)` | Checks the whitespace-delimited token count. |
| Stop phrase | `stop_at("END")` | Truncates at the first matching phrase before other constraints are checked. |
| Regex constraint | `regex("[A-Z][0-9]")` | Validates against Fi's dependency-free regex subset. |
| Decoder selection | `decoder("beam", 4)` | Selects deterministically from the candidate set; it does not run a model decoder. |
| Prompt templates | `prompt Greet(name: str) -> str { ... }` | Defines a pure, typed, reusable string template. |
| Workflow chains | `chain "step" { ... }` | Groups agent steps and emits start/end trace events. |
| Typed tools | `tool Search(q: str) -> str { ... }` | Declares pure Fi functions that can be selected by `ask_tool`. |
| Tool selection | `ask_tool("prompt", tools(Search))` | Selects a declared tool and generates deterministic arguments. |
| Output events | `emit(value)` | Emits an agent event visible in traces. |
| Streaming events | `fi run file.fi --stream` | Emits deterministic whitespace-token chunks from stub responses. |
| Trace output | `--trace` / `--trace-jsonl` | Exposes agent, chain, tool, check, and interop events. |
| Source tests | `test { @@assert ... }` | Tests the same deterministic VM behavior used by `fi run`. |
| Prompt optimization | `optimize { ... }` | Scores prompt string candidates using source-level tests. |
| Enforcement | `fi enforce file.fi` | Requires clean analysis and passing tests; proof mode also requires new regression-test evidence. |

## Example

```fi
record Person {
    name: str,
    age: int,
}

fn main() -> int effects agent, io {
    agent "profile" {
        let person: Person = ask_as(
            "Describe a person",
            schema("Person")
        );
        print(person.name);
    }
    0
}
```

The example demonstrates the typed language interface. With the current
deterministic host implementation, it does not ask an external model to invent
a person.

## Determinism and seeds

The default seed is `0`. It preserves canonical behavior:

- `ask` returns its stable default response.
- `ask_as` uses canonical record values: `0` for integers, `false` for
  booleans, and the field name for strings.
- `ask_tool` selects the first declared tool and generates canonical arguments.
- Choice and decoder constraints resolve deterministically.

Use `fi run file.fi --seed N` to change the host seed. A non-zero seed changes
the stable generated values and tool selection; it does not enable randomness
or contact a model provider.

## Constraints

Constraints are pure values passed to `ask`. They are checked after stop-phrase
truncation. The supported regex subset includes literals, `.`, character
classes (including ranges and negation), `+`, `*`, `?`, `^`, `$`, and
escapes. It is intentionally not a complete regular-expression engine.

Invalid constraints and failed validation produce runtime diagnostic `R0010`.
The language does not currently expose provider-specific sampling, retry,
fallback, or structured-decoding APIs.

## Execution and backend limits

The VM is the reference execution path and has the broadest language-feature
coverage. Cranelift JIT and LLVM AOT compile supported operations, but they do
not yet implement the full agent feature set. Agent blocks, prompt operations,
and tensor operations remain on the VM path when JIT is requested; LLVM AOT
does not currently provide the agent/host-stub runtime.

The same source-level AI feature should therefore be tested on the VM unless a
specific native-backend capability is documented and tested.

## Deferred work

| Feature | Why it is not implemented yet |
| --- | --- |
| Real model-provider integration | Requires a host/provider API, configuration, credentials, and runtime policy. |
| Provider-specific retries and fallbacks | Belong in the provider/host layer rather than the core language syntax. |
| Live provider-backed prompt optimization | Current optimization evaluates candidates with local source tests. |
| Full regex or grammar constraints | Current regex support is a deliberately small, dependency-free subset. |
| Multimodal inputs and outputs | Need stable blob/reference types and a provider protocol. |
| Rich tool schemas and external tool runtimes | Current tools are pure Fi functions with deterministic argument generation. |

## Design rules

- Keep core language tests deterministic; they must not require network access
  or model credentials.
- Keep effects explicit. Agent builtins require an `agent` block and the
  enclosing function's `agent` effect.
- Keep tools pure. Tool bodies cannot perform I/O or agent operations.
- Keep generated values typed and validate constraints at the language
  boundary.
- Treat traces as observable execution records, not proof that a real model
  was called.
- Do not describe deterministic stubs as live AI inference.

See [spec.md](spec.md) for the complete current language reference and
[ENFORCEMENT_PLAN.md](ENFORCEMENT_PLAN.md) for the enforcement subsystem.
