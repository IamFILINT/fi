# Fi

**Языки:** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi — экспериментальный язык системного программирования. Его дизайн делает акцент на ясности и предсказуемом поведении. В текущей версии также развиваются инструменты для проверки программ, созданных автоматически.

**Текущая версия: `0.5.8`.** История изменений: [CHANGELOG.md](CHANGELOG.md).

## Для чего нужен Fi?

Цель Fi — сделать поведение программы понятным, проверяемым и воспроизводимым.

- Неявных числовых преобразований нет: переход между `int` и `float` должен быть явным.
- В языке нет `null`; отсутствие значения и ошибки представляются явно.
- Побочные эффекты, например ввод-вывод и вызовы моделей, объявляются в функциях.
- Размерности тензоров участвуют в проверке типов.
- У каждой ошибки есть код, место в исходном файле и предложение по исправлению.
- Тесты можно писать прямо в исходном коде и запускать командой `fi test`.
- `record` и `schema` позволяют описывать структурированные данные с типами.
- Промпты и вызовы инструментов имеют явную, проверяемую структуру.
- `fi enforce` может требовать устранения ошибок, успешных регрессионных тестов и проверки доказательства исправления.

Это возможности текущей реализации. Долгосрочные цели Fi описаны в [docs/VISION.md](docs/VISION.md); не следует путать их с уже готовыми функциями.

## Как Fi компилирует и запускает программы

У Fi общий этап обработки исходного кода, после которого доступны три пути выполнения:

```text
исходный код -> lexer -> parser -> type checker -> bytecode (FIBC)
                                                   /      |      \\
                                                  VM   Cranelift  LLVM
                                               по умолч.   JIT     AOT
```

- **VM (по умолчанию):** выполняет байткод и сейчас поддерживает самый широкий набор возможностей языка.
- **Cranelift JIT:** компилирует поддерживаемые части программы в машинный код во время выполнения. Используйте `fi run --jit` или `fi exec --jit`. Неподдерживаемые операции передаются VM.
- **LLVM AOT:** заранее компилирует поддерживаемые части программы в нативный исполняемый файл. Используйте `fi build --backend llvm`. Нужны файлы разработки LLVM 14 и C-компилятор для линковки.

Эти пути пока поддерживают разные наборы возможностей. Некоторые операции JIT доступны только в Unix; agent, prompt и tensor пока выполняются через VM.

## Быстрый старт
## Быстрый старт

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
# Исправьте диагностики, добавьте регрессионный тест, заполните .fi/enforce/tests.proof.txt, затем:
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

## Бэкенды выполнения

Fi выполняет байткод через стековую VM (`fi-vm`) по умолчанию. Cranelift JIT
(`fi-jit`) даёт быстрый путь:

- `fi run --jit` / `fi exec --jit` пытаются JIT-компиляцию.
- Если программа использует неподдерживаемые операции (агенты, промпты, тензоры)
  или компиляция падает, выполнение автоматически откатывается на VM.
- JIT поддерживает арифметику/сравнения целых, bool и float, включая float `%`
  через libm `fmod` на Unix. Остаток от деления float откатывается на VM на
  не-Unix платформах или если libm недоступен.
- Строковые литералы, конкатенация строк (`+`) и равенство строк (`==`/`!=`)
  JIT-компилируются на Unix; строковые операции откатываются на VM на не-Unix
  платформах.
- Структурное равенство записей (`==`/`!=`) JIT-компилируется на Unix
  (поле за полем для полей int/float/string/вложенных записей).
- Литералы записей (`Name { field: expr }`) и доступ к полям (`record.field`)
  JIT-компилируются; сравнение записей откатывается на VM (который сравнивает
  записи структурно).
- `main`, возвращающий запись, откатывается на VM, чтобы CLI не печатал
  сырой указатель на запись.
- `assert`, `check`, индексация bytes (`b[i]`) и срезы bytes (`b[start..end]`)
  JIT-компилируются на Unix; ошибка `assert` сообщает `R0009`, выход за границы
  индексации — `R0016`, как в VM.
- Байтовые литералы, конкатенация (`+`), равенство (`==`/`!=`), лексикографический
  порядок (`<`, `<=`, `>`, `>=`), `bytes_len`, `str_to_bytes` и `bytes_to_str`
  JIT-компилируются на Unix; байтовые операции откатываются на VM на не-Unix
  платформах.
- Прямые вызовы функций JIT-компилируются; рекурсия работает.
- `print` JIT-компилируется на Unix для аргументов `int`, `float`, `bool`, `str` и `bytes` с тем же форматом вывода, что и в VM.
- Extern C вызовы JIT-компилируются на Unix для результатов `int`/`float`/
  `bool`/`unit` и параметров `int`/`float`/`bool` при указании `--allow-ffi`
  (и опционально `--allow-ffi-lib`).
- Сравнить JIT и VM можно через `cargo run --release -p fi-jit --example bench -- [n]`
  (по умолчанию `n=30`; CI использует `22` для скорости).

Бенчмарк запускает рекурсивные программы `fib(n)` с целыми и float в обоих
движках, проверяет совпадение результатов и печатает тайминги плюс коэффициент
ускорения для каждого.

LLVM AOT бэкенд (`fi-llvm`) даёт ahead-of-time нативные сборки:

- `fi build --backend llvm -o hello examples/hello.fi` эмитит LLVM object и
  линкует его в нативный исполняемый файл системным C-компилятором.
- Первая часть поддерживает целочисленную/bool арифметику, сравнения, управление
  потоком, прямые вызовы и `print(int)`.
- Поддерживаются значения целых, bool, float, string, bytes, unit и record
  (включая конкатенацию string/bytes, равенство, упорядочивание bytes,
  индексирование/срезы bytes, печать, возврат unit, `str_to_bytes`/
  `bytes_to_str`/`bytes_len`, `assert`, вывод трассы `check`, литералы записей
  с доступом к полям, типизированные значения полей в любых поддерживаемых
  операциях, структурное равенство записей (`==`/`!=`), включая вложенные
  записи, передачу и возврат записей функциями и `main`, возвращающий запись
  (значение не печатается)); остальные runtime-возможности остаются на путях
  VM/JIT до следующих частей LLVM.
- Для сборки нужны файлы разработки LLVM 14 (`LLVM_SYS_140_PREFIX`) и
  C-компилятор для линковки.

## Структура

| Крейт | Роль |
| --- | --- |
| `fi-diagnostics` | коды ошибок, рендеринг, каталог `explain` |
| `fi-syntax` | диапазоны и AST |
| `fi-lexer` | токены |
| `fi-parser` | рекурсивный нисходящий парсер с восстановлением |
| `fi-typeck` | типы, эффекты, формы тензоров |
| `fi-ir` | байткод и бинарный кодек |
| `fi-codegen` | AST в байткод |
| `fi-vm` | стековая VM без регистров и host builtins |
| `fi-jit` | Cranelift JIT быстрый путь для программ integer/bool/float/string/record/bytes |
| `fi-llvm` | LLVM AOT нативный бэкенд для программ integer/bool/float/string/bytes/unit |

См. [docs/VISION.md](docs/VISION.md) для видения языка/продукта,
[docs/spec.md](docs/spec.md) для текущей справки по языку,
[docs/ai-features.md](docs/ai-features.md) для карты AI-возможностей,
[docs/ENFORCEMENT_PLAN.md](docs/ENFORCEMENT_PLAN.md) для текущего плана
подсистемы enforcement и [docs/VERSIONING.md](docs/VERSIONING.md) для
версионирования возможностей/диагностик/формата.

## Лицензия

Apache-2.0. См. [LICENSE](LICENSE).