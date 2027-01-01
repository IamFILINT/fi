# Fi

**语言：** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi 是一种为机器生成代码而构建的实验性编程语言。

当前版本：`0.5.9`。发布说明见 [CHANGELOG.md](CHANGELOG.md)。

通常的做法是教模型写人类导向的语言。Fi 走相反的路：一种小巧、规则、完全显式的语言，其规则使得语言模型常见的错误无法被静默表达。

## 设计规则

1. **无隐式转换。** `int` 和 `float` 永不混合，除非显式转换。
2. **无 null，无部分函数。** 每个值都是全的；错误是值。
3. **类型化效果。** I/O 和模型调用必须在函数上声明。
4. **形状检查的张量。** 张量维度参与类型检查。
5. **确定性 host API。** 模型调用可复现；agent 轨迹显式。
6. **机器可读诊断。** 每个错误都有稳定的 `E####` 代码、源码范围和建议修复。
7. **验证式生成。** `assert`、`check` 和 `ask` 约束将模型输出保持在声明的边界内。
8. **源码级测试。** `test` 块和 `fi test` 使生成的程序可自验证。
9. **类型化结构化输出。** `record`、`schema` 和 `ask_as` 使模型结果成为具名记录而非未检查的字符串。
10. **可组合的提示词。** 纯 `prompt` 声明和可追踪的 `chain` 块使提示词工作流显式且可复现。
11. **基于指标的优化。** `optimize` 块用源码级测试指标为提示词候选打分。
12. **类型化工具调用。** `tool`、`tools(...)` 和 `ask_tool(...)` 使 agent 的工具使用确定性、纯函数化且返回类型检查。
13. **Fail-closed enforcement。** `fi enforce` 将诊断转为可读问题，要求通过回归测试，并且只有在编译器重新验证修复后的源码和 toolchain 后才接受密封的证明。配置 `FI_ENFORCE_KEY` 时，CI 写入/验证隐藏的批准。

## 流水线

```
source -> lexer -> parser -> AST -> type/effect/shape check -> typed IR -> bytecode ─┬─→ VM (默认)
                                                                                └─→ Cranelift JIT (--jit, integer/bool/float/string/record/bytes)
```

## 快速开始

```fi
fn square(x: int) -> int {
    x * x
}

fn main() -> int {
    let n: int = square(7);
    print(n);
    n
}
```

```fi
fn half(x: float) -> float {
    x / 2.0
}

fn main() -> float {
    half(5.0)
}
```

```sh
cargo run -p fi-cli -- check examples/hello.fi
cargo run -p fi-cli -- test examples/tests.fi
cargo run -p fi-cli -- enforce examples/tests.fi
cargo run -p fi-cli -- enforce examples/tests.fi --json
# 修复诊断，添加回归测试，填写 .fi/enforce/tests.proof.txt，然后：
FI_ENFORCE_KEY=ci-only-key-at-least-16-bytes cargo run -p fi-cli -- enforce examples/tests.fi
cargo run -p fi-cli -- optimize examples/optimize.fi
cargo run -p fi-cli -- run examples/hello.fi --allow-ffi
cargo run -p fi-cli -- run examples/py_bridge.fi --allow-py
cargo run -p fi-cli -- run examples/tools.fi --trace-jsonl --seed 0
cargo run -p fi-cli -- run examples/validation.fi --trace-jsonl --seed 0
cargo run -p fi-cli -- run examples/validation.fi --stream --seed 0
cargo run -p fi-cli -- run --jit examples/hello.fi
cargo run -p fi-cli -- run --jit examples/float.fi
cargo run -p fi-cli -- build examples/hello.fi -o hello.fib
cargo run -p fi-cli -- exec --jit hello.fib
cargo run -p fi-cli -- build --backend llvm examples/hello.fi -o hello
./hello
cargo run -p fi-cli -- explain E0301
cargo run -p fi-cli -- --version
```

## 执行后端

Fi 默认通过栈式 VM (`fi-vm`) 执行字节码。Cranelift JIT (`fi-jit`) 提供快速路径：

- `fi run --jit` / `fi exec --jit` 尝试 JIT 编译。
- 如果程序使用不支持的操作（agent、prompt、tensor）或编译失败，执行自动回退到 VM。
- JIT 支持整数、bool 和 float 的算术/比较，包括通过 libm `fmod` 在 Unix 上的 float `%`。float 取余在非 Unix 平台或 libm 不可用时回退到 VM。
- 字符串字面量、字符串拼接 (`+`) 和字符串相等 (`==`/`!=`) 在 Unix 上 JIT 编译；字符串操作在非 Unix 平台回退到 VM。
- record 结构相等 (`==`/`!=`) 在 Unix 上 JIT 编译（对 int/float/string/嵌套 record 字段逐字段）。
- record 字面量 (`Name { field: expr }`) 和字段访问 (`record.field`) JIT 编译；record 比较由 JIT 编译。
- 返回 record 的 `main` 由 JIT 编译且不打印任何内容，与 VM 和 LLVM AOT 一致。
- `assert`、`check`、bytes 索引 (`b[i]`) 和 bytes 切片 (`b[start..end]`) 在 Unix 上 JIT 编译；`assert` 失败报告 `R0009`，越界索引报告 `R0016`，与 VM 一致。
- bytes 字面量、拼接 (`+`)、相等 (`==`/`!=`)、字典序 (`<`, `<=`, `>`, `>=`)、`bytes_len`、`str_to_bytes` 和 `bytes_to_str` 在 Unix 上 JIT 编译；bytes 操作在非 Unix 平台回退到 VM。
- 直接函数调用 JIT 编译；递归可用。
- `print` 在 Unix 上对 `int`、`float`、`bool`、`str` 和 `bytes` 参数 JIT 编译，输出格式与 VM 相同。
- Extern C 调用在 Unix 上对 `int`/`float`/`bool`/`unit` 结果和 `int`/`float`/`bool` 参数 JIT 编译（需 `--allow-ffi`，可选 `--allow-ffi-lib`）。
- 用 `cargo run --release -p fi-jit --example bench -- [n]` 比较 JIT 与 VM（默认 `n=30`；CI 使用 `22` 以提速）。

基准测试在两个引擎上运行递归整数和 float `fib(n)` 程序，检查结果一致，并打印每个的计时和加速比。

LLVM AOT 后端 (`fi-llvm`) 提供 ahead-of-time 原生构建：

- `fi build --backend llvm -o hello examples/hello.fi` 发出 LLVM object 并用系统 C 编译器链接为原生可执行文件。
- 第一片支持整数/bool 算术、比较、控制流、直接调用和 `print(int)`。
- 支持整数、bool、float、string、bytes、unit 和 record 值（包括 string/bytes 拼接、相等、bytes 排序、bytes 索引/切片、打印、unit 返回、`str_to_bytes`/`bytes_to_str`/`bytes_len`、`assert`、`check` 轨迹输出、带字段访问的 record 字面量、任意支持操作中的类型化字段值、包括嵌套 record 在内的 record 结构相等 (`==`/`!=`)、函数参数与返回的 record，以及返回 record 的 `main`（不打印返回值））；其他 runtime 特性仍留在 VM/JIT 路径，待后续 LLVM 片段。
- 构建需要 LLVM 14 开发文件 (`LLVM_SYS_140_PREFIX`) 和用于链接的 C 编译器。

## 结构

| Crate | 角色 |
| --- | --- |
| `fi-diagnostics` | 错误代码、渲染、`explain` 目录 |
| `fi-syntax` | 范围和 AST |
| `fi-lexer` | 词法单元 |
| `fi-parser` | 带恢复的递归下降解析器 |
| `fi-typeck` | 类型、效果、张量形状 |
| `fi-ir` | 字节码和二进制编解码 |
| `fi-codegen` | AST 到字节码 |
| `fi-vm` | 无寄存器栈式 VM 和 host builtins |
| `fi-jit` | integer/bool/float/string/record/bytes 程序的 Cranelift JIT 快速路径 |
| `fi-llvm` | integer/bool/float/string/bytes/unit 程序的 LLVM AOT 原生后端 |

见 [docs/VISION.md](docs/VISION.md) 了解语言/产品愿景，
[docs/spec.md](docs/spec.md) 了解当前语言参考，
[docs/ai-features.md](docs/ai-features.md) 了解 AI 功能图，
[docs/ENFORCEMENT_PLAN.md](docs/ENFORCEMENT_PLAN.md) 了解 enforcement 子系统计划，
[docs/VERSIONING.md](docs/VERSIONING.md) 了解功能/诊断/格式版本控制。

## 许可

Apache-2.0。见 [LICENSE](LICENSE)。