# Fi

**语言：** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi 是一门实验性的系统编程语言，设计强调清晰、明确和可预测。当前版本也在探索如何更可靠地检查机器生成的程序。

**当前版本：`0.6.4`。** 版本变化请参阅 [CHANGELOG.md](CHANGELOG.md)。

## Fi 想解决什么问题？

Fi 希望让程序行为更容易理解、检查和复现。

- 不进行隐式数值转换；`int` 和 `float` 之间的转换必须明确写出。
- 语言中没有 `null`；缺失值和错误需要通过明确的类型和值来表达。
- I/O 和模型调用等副作用必须在函数声明中说明。
- Tensor 的维度会参与类型检查。
- 每个错误都有稳定的错误代码、源码位置和修复建议。
- 可以直接在源码中编写测试，并使用 `fi test` 运行。
- `record` 和 `schema` 用于定义带类型的结构化数据。
- Prompt 工作流和工具调用都有明确、可检查的声明。
- `fi enforce` 可以要求先修复错误、通过回归测试并验证修复证明，才接受修复结果。

以上是当前已经实现的功能。Fi 的长期系统编程目标见 [docs/VISION.md](docs/VISION.md)，请不要把规划中的目标当成已经完成的功能。

## Fi 如何编译和运行程序？

Fi 使用同一套前端处理源代码，之后可以通过三种路径执行：

```text
Fi 源代码 -> lexer -> parser -> type checker -> bytecode (FIBC)
                                                   /      |      \\
                                                  VM   Cranelift   LLVM
                                                 默认     JIT      AOT
```

- **VM（默认）：** 执行 Fi 字节码，目前支持的语言功能最广。
- **Cranelift JIT：** 在运行时把受支持的代码编译成机器码。使用 `fi run --jit` 或 `fi exec --jit`；不支持的操作会交给 VM。
- **LLVM AOT：** 在运行前编译受支持的代码，并生成原生可执行文件。使用 `fi build --backend llvm`。构建需要 LLVM 14 开发文件和用于链接的 C 编译器。

三条路径目前支持的功能并不完全相同。部分 JIT 操作仅支持 Unix；agent、prompt 和 tensor 功能仍通过 VM 执行。

## 快速开始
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