# 16 — Fi 0.6.7 ownership milestone: mutable local bindings

**Audit target:** IamFILINT/fi@main commit 9b787ff916860bdec5c8cbe72953e9c98e69adc1; release 0.6.7.
**Evidence:** commit diff from 0.6.6 baseline cb1d5e8d010918f84f51b16d7706d92bf71840c5, current fi-syntax, parser, type checker, codegen, spec, README, changelog, roadmap, example and CI changes.
**Status:** first M4 slice audited from source/diff; no tests executed independently in this documentation pass.

## 1. What 0.6.7 actually adds

The first ownership milestone is mutable local bindings, not references or a borrow checker.

    let x: int = 1;      // immutable
    let mut y: int = 1;  // mutable
    y = y + 1;

The documented rules are:
- bindings are immutable by default;
- let mut creates a mutable local binding;
- assignment to an immutable local or parameter is rejected with E0313;
- assignment to an unknown name is rejected with E0302;
- assigned expression type must match the binding type (E0301);
- function parameters are immutable.

The release adds examples/ownership.fi and a CI step that checks/runs the example through VM, JIT and LLVM AOT and checks rejection of assignment to an immutable binding.

## 2. Implementation path

- fi-syntax::Stmt::Let now carries a mutable: bool.
- Stmt::Assign carries a target identifier, value expression and source span.
- Parser recognizes let mut and simple identifier assignment statements.
- Type checker stores local bindings as Binding { ty, mutable }, with a lookup path that can inspect mutability.
- Assignment checks the binding exists, checks mutability, and unifies the assigned value type with the binding type.
- Codegen lowers assignment to the existing Op::Store(slot). It does not add a new FIBC opcode.
- Parameters are registered as immutable bindings.

This is a binding mutability feature. It is not a reference type, pointer, aliasing rule, lifetime, borrow, move, drop, ownership transfer, or memory-safety proof.

## 3. Confirmed design boundary

M4 has started, but the roadmap still lists &T, &mut T, raw pointers and borrow checking as planned work. The mutable-local slice alone does not make Fi memory-safe and does not provide Rust/Blood ownership parity.

The implementation uses a mutable flag in the type-checker's lexical environment. The VM does not track binding mutability; it executes already-checked slot stores. This is appropriate for a compile-time binding rule, provided every public execution path performs type checking before code generation/execution. Any future direct-IR/FIBC entry point must not assume VM enforcement of source mutability.

## 4. Audit questions and tests required

1. Parser recovery: malformed let mut and assignment syntax must terminate with diagnostics and preserve following declarations.
2. Scope/shadowing: assignment must resolve the nearest lexical binding; inner shadowing must not mutate an outer binding.
3. Parameters: assignment to every parameter form must produce E0313.
4. Nested blocks: mutable locals must remain visible only in their lexical scope; assignments inside nested blocks must update the intended slot.
5. Type mismatch: assignment must not mutate the binding's established type.
6. Return/control flow: assignments in branches and loops must have defined behavior and correct backend lowering.
7. Backend parity: example output and final values must match VM, JIT and LLVM AOT; CI presence is not proof of a fresh pass.
8. Codegen slot lifetime: slot allocation uses a u16 counter with saturating increment. The complete parser/type-checker source pass found no hard local/temporary count limit. Treat slot exhaustion as a confirmed P1 defect: add an explicit checked limit and diagnostic before slot 65535 can be reused.
9. Simple assignment only: parser currently recognizes an identifier followed by =; compound assignment and assignment to fields/indexes are not part of this slice unless separately specified.

## 5. Status and implementation prohibition

This chapter records current 0.6.7 behavior. It does not approve the future ownership architecture. Do not add &T, &mut T, raw pointers, move semantics, destructors or borrow-checking rules by extrapolating from mutable: bool.

The owner must approve a separate ownership semantics chapter before any reference/borrow implementation begins. That chapter must define places, loans, origins, aliasing, reborrowing, mutation, move states, lifetimes/regions, drop behavior, closure capture, FFI interaction and diagnostics.

## 6. Current verification facts

The merged CI workflow contains a dedicated mutable-local step:
- checks examples/ownership.fi;
- runs it on VM and JIT;
- builds and runs it through LLVM AOT;
- expects immutable assignment to fail with E0313.

This audit did not execute those commands or inspect a fresh workflow run. The only supported claim is that the workflow is configured to perform these checks.
