# Fi Syntax Draft

This document sketches the concrete syntax for Fi v1, building on the current prototype's indentation-based grammar.

## Current prototype syntax (reference)

```fi
fn main() -> int {
    let x: int = 42
    let y: int = x + 1
    y
}

record Person {
    name: str,
    age: int,
}

extern "C" {
    fn puts(s: str) -> int;
}

agent "profile" {
    let person: Person = ask_as("Describe a person", schema("Person"));
}
```

## v1 syntax goals

- Indentation-based blocks (like Python), no braces required for single-statement bodies
- `name: Type` annotations everywhere
- Short keywords: `fn`, `let`, `mut`, `if`, `else`, `while`, `for`, `return`, `assert`, `check`, `extern`, `record`, `agent`, `prompt`, `tool`, `test`
- Expression-oriented: last expression in block is its value
- UTF-8 source, `\xNN` in bytes literals

## Module / package layout

```
project/
  fi.toml           # manifest: name, version, deps, build config
  src/
    main.fi         # entry point
    lib.fi          # library root (optional)
    utils/
      math.fi
      io.fi
  tests/
    test_math.fi
```

`fi.toml` example:
```toml
[package]
name = "myapp"
version = "0.1.0"

[dependencies]
# local path or registry
utils = { path = "../utils" }
```

Import syntax:
```fi
import utils.math as math
import std.io

fn main() -> int {
    math.add(1, 2)
}
```

## Types

```
Type := Primitive
      | RecordName
      | tensor[Dim, ...]
      | Type?          # Option<T>
      | Result<T, E>   # built-in result type
      | fn(Params) -> Ret

Primitive := int | float | bool | str | bytes | unit
Dim := int_literal | _
```

Option/Result sugar:
```fi
let x: int? = none
let y: int? = some(42)
let z: Result<int, str> = ok(1)
let w: Result<int, str> = err("failed")
```

## Functions

```fi
fn add(x: int, y: int) -> int {
    x + y
}

# single-expression body (no braces needed)
fn square(x: int) -> int = x * x

# mut parameter (owned, can be modified)
fn inc(mut x: int) -> int {
    x = x + 1
    x
}

# generic (syntax TBD - decision #3)
fn id[T](x: T) -> T = x
```

## Variables

```fi
let x: int = 42
let mut y: int = x
y = y + 1

# type inference for initializers
let z = 3.14        # float
let s = "hello"     # str
let b = b"bytes"    # bytes
```

## Control flow

```fi
if cond {
    then_branch
} else {
    else_branch
}

# expression form
let x = if cond { 1 } else { 2 }

# while loop
while cond {
    body
}

# for over range (syntax TBD)
for i in 0..10 {
    body
}

# early return
fn early(x: int) -> int {
    if x < 0 { return 0 }
    x
}
```

## Records

```fi
record Person {
    name: str,
    age: int,
    active: bool,
    scores: tensor[3],
}

# construction
let p: Person = Person {
    name: "Alice",
    age: 30,
    active: true,
    scores: [1.0, 2.0, 3.0],
}

# field access
p.name
p.age

# structural equality
p == p  # true
```

## Extern C ABI

```fi
extern "C" {
    fn malloc(size: int) -> int;      # returns pointer as int
    fn free(ptr: int);
    fn puts(s: str) -> int;
}

# call
let ptr = malloc(100)
puts("hello")
free(ptr)
```

Unsafe/FFI syntax (decision #6):
```fi
# pointer type (raw, no borrow checking)
let p: *int = malloc(4) as *int
*p = 42
let v: int = *p
free(p as int)
```

## Extern Python

```fi
extern "Python" {
    fn math.sqrt(x: float) -> float;
    fn os.getenv(key: str) -> str?;
}

let root = math.sqrt(2.0)
let path = os.getenv("PATH")  # returns str?
```

## Agents & prompts

```fi
prompt "summarize" {
    "Summarize: {text}"
}

tool "fetch" {
    url: str,
    timeout: int? = 30,
} -> str

agent "analyze" {
    let text: str = fetch("https://example.com")
    let summary: str = ask("summarize", { text: text })
    summary
}
```

## Tests

```fi
test "addition" {
    assert add(1, 2) == 3
    check add(-1, 1) == 0, "additive inverse"
}

test "person record" {
    let p = Person { name: "A", age: 1, active: false, scores: [0.0] }
    assert p.name == "A"
}
```

## Validation statements (inside agents)

```fi
agent "validate" {
    let x: int = ask_as("Give a number", schema(int))
    assert x > 0, "must be positive"
    check x < 100, "should be small"
}
```

## Builtins (prototype subset)

| Function | Signature |
|----------|-----------|
| `print` | `fn print(s: str) -> unit` |
| `len` | `fn len(s: str) -> int`, `fn len(b: bytes) -> int` |
| `str_to_bytes` | `fn str_to_bytes(s: str) -> bytes` |
| `bytes_to_str` | `fn bytes_to_str(b: bytes) -> str` (fails `R0015` on invalid UTF-8) |
| `bytes_len` | `fn bytes_len(b: bytes) -> int` |
| `assert` | `fn assert(cond: bool, msg: str) -> unit` |
| `check` | `fn check(cond: bool, msg: str) -> unit` |

## Open syntax questions

1. **Sized primitives**: `i32`, `u64`, `f32` etc. or just `int`/`float`?
2. **Generics**: `fn id[T](x: T)` vs `fn id(x: T[T])`?
3. **For loops**: `for i in 0..10`, `for item in collection`, both?
4. **Pointer syntax**: `*T` for raw ptr, `&T` for borrow, `&mut T` for mut borrow?
5. **Match expression**: add pattern matching?
6. **Attribute syntax**: `#[inline]`, `#[test]`, `#[extern]`?

## Migration from prototype

| Prototype | v1 |
|-----------|-----|
| `fn f() -> int { 1 }` | `fn f() -> int = 1` (single expr) |
| braces required | optional for single-stmt blocks |
| `tensor[N]` | `tensor[N]` (same) |
| `schema("Name")` | `schema(Name)` (type-level) |
| `extern "C" { fn ... }` | same |

## Next steps

- [ ] Finalize generics syntax (decision #3)
- [ ] Define module resolution algorithm
- [ ] Specify pointer/borrow syntax (decision #6)
- [ ] Write grammar in `docs/GRAMMAR.md`
- [ ] Prototype parser changes in `crates/fi-parser`