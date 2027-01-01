# 12 — FIBC v3: codec and VM boundary audit

**Class:** source audit  
**Status:** partial, evidence-backed  
**Baseline:** Fi commit `cb1d5e8d010918f84f51b16d7706d92bf71840c5`  
**Scope:** `crates/fi-ir/src/lib.rs`, `crates/fi-vm/src/lib.rs`. This is not a full VM or backend audit.

## 1. Data model

The current bytecode model is a stack-machine instruction stream. A `Program` is a hash map of function names to `Function { name, slots, code }`. Each function carries a u16 slot count and a Vec of operations. The FIBC header is four-byte magic `FIBC` followed by format version 3.

The opcode enum currently defines 37 variants, with numeric tags 1 through 37. The format serializes function entries in sorted key order, which makes the top-level function ordering deterministic despite the in-memory HashMap.

Values include signed 64-bit integers, f64, bool, UTF-8 strings, bytes, unit, tensors (shape plus f64 data), and named records. Calls include ordinary Fi calls, C extern calls, and Python calls.

## 2. Codec behavior observed

### Encoding

- Function count is written as u16 using `names.len() as u16`.
- Function code length is written as u32 using `function.code.len() as u32`.
- String and byte payload lengths are written as u32 using unchecked casts.
- Tensor rank and record/extern/Python argument or field counts are written as u16 using unchecked casts.
- Tensor dimensions and jump targets are written as u64.
- `encode` returns `Result<Vec<u8>, String>`, but the inspected implementation does not currently return an error for these narrowing conversions.

**Finding FIBC-01 — unchecked narrowing in encoder.** Values larger than the wire field can be truncated before serialization. The encoder's Result signature therefore suggests validation that this implementation does not perform. This is a correctness and format-integrity defect for oversized in-memory programs. The practical reachability depends on allocation limits, but the boundary should still be explicit.

### Decoding

- Reader bounds are checked with checked addition and slice range validation.
- Strings are validated as UTF-8.
- Unknown opcode, value, extern type, and Python type tags are rejected.
- Duplicate function names and trailing bytes are rejected.
- The decoder checks that the declared code length does not exceed total input byte length, then decodes each instruction with per-field bounds checks.

**Finding FIBC-02 — boolean payload is not canonical.** Boolean values decode as `reader.u8()? != 0`; every nonzero byte is accepted as true. If the wire format intends a canonical one-byte boolean, values other than 0 and 1 should be rejected. Otherwise the format specification must explicitly define this permissiveness.

**Finding FIBC-03 — no post-decode structural verifier is visible at this boundary.** The decoder reconstructs instructions but does not validate jump destinations against function code length, local slot indices against declared slots, call targets/arity, stack-height consistency, tensor shape/data consistency, or record field invariants. Some conditions may be caught dynamically by the VM or earlier by the compiler, but decoded bytecode is not shown to pass a dedicated verifier here.

**Finding FIBC-04 — host-width conversion needs an explicit policy.** u64 jump targets and tensor dimensions are cast to usize. On a narrower host, values can truncate. A checked conversion should reject values not representable on the host, or the wire/runtime must define a portable representation independent of usize.

## 3. VM consumer behavior observed

The VM executes the operation vector by instruction pointer and uses a shared value stack plus call frames.

- Fetching an instruction uses `code.get(ip)` and returns runtime diagnostic R0004 if execution runs past the bytecode.
- Load computes the frame-relative slot with checked addition and reports R0001 if the slot is absent.
- Store pops a value and resizes the stack if the computed slot is beyond the current stack length. It does not enforce `slot < Function.slots` at this execution point.
- Jump and JumpIfFalse assign the instruction pointer directly. An invalid target is detected only on the next fetch, as R0004.
- Ordinary calls calculate the argument base with checked subtraction. Known function calls resize the stack to the callee slot count and push a frame; unknown names are dispatched as builtins.
- The VM has a 10,000,000 instruction execution limit.

These checks reduce crash risk for several malformed streams, but they are runtime checks, not a bytecode verifier. In particular, accepting an out-of-range Store can grow the stack independently of the function's declared slot count.

## 4. Existing test evidence

The inspected `fi-ir` unit tests cover:
- encode/decode round trip for a representative program;
- bytes value round trip;
- bad magic;
- current format version;
- unsupported format version;
- trailing bytes.

These tests do not, in the inspected file, cover oversized encoder fields, noncanonical booleans, invalid jump targets, invalid slot references, malformed tensor shape/data pairs, recursive value depth/resource exhaustion, or systematic truncation at every byte boundary.

The VM file contains extensive inline tests, including source-level byte and tensor behavior. This audit has not enumerated or executed the full VM test suite.

## 5. Required engineering work before treating FIBC as a stable interchange format

1. Specify the wire format field-by-field, including endianness, integer widths, canonical booleans, maximum lengths, recursion/resource limits, and host-width behavior.
2. Make encoding checked: replace narrowing casts with `try_from` and return contextual errors.
3. Add a dedicated verifier after decoding. At minimum validate control-flow targets, slot bounds, instruction operands, call references/arity where statically knowable, tensor dimensions/data length, and resource limits.
4. Define whether external bytecode is trusted, untrusted, or only an internal compiler artifact. The answer determines whether verification is mandatory at every load boundary.
5. Add mutation/fuzz tests for the decoder and property tests for encode/decode.
6. Add malformed-bytecode VM tests to ensure all invalid programs fail with diagnostics rather than panic, hang, or allocate without bound.
7. Version changes must include compatibility policy and golden fixtures for old versions.

## 6. Open questions

- Is FIBC intended to be a public, persisted, cross-version artifact or only an internal compiler-to-runtime transport?
- Are tensors permitted to have arbitrary shape/data combinations in the IR model, or must `data.len() == product(shape)` always hold?
- Should slot count be a strict frame invariant, including for Store, or merely an initial allocation hint?
- Should unknown call names be permitted for builtin dispatch, and how is the builtin namespace protected from collisions?
- What maximum function count, instruction count, string length, tensor rank, and recursive value depth should be normative?

## 7. Exact evidence

- `crates/fi-ir/src/lib.rs`: `encode`, `decode`, `encode_op`, `decode_op`, `encode_value`, `decode_value`, `Writer`, `Reader`, and the inline `tests` module.
- `crates/fi-vm/src/lib.rs`: `run`, `run_function`, `run_frame`, `run_tool_frame`, `Vm::execute`, slot access, call-frame handling, and jump handling.
- This review used the baseline commit recorded above. It did not run Cargo tests or fuzzers; test statements above describe source-level test presence only.
