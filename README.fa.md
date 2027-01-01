# Fi

**زبان‌ها:** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi یک زبان برنامه‌نویسی آزمایشی در حوزهٔ برنامه‌نویسی سیستمی است. طراحی آن بر صراحت و قابل‌پیش‌بینی بودن رفتار برنامه تمرکز دارد. در نسخهٔ فعلی، ابزارهایی برای بررسی مطمئن برنامه‌های تولیدشده توسط ماشین هم در حال توسعه‌اند.

**نسخهٔ فعلی: `0.5.8`.** جزئیات تغییرات در [CHANGELOG.md](CHANGELOG.md) آمده است.

## هدف Fi چیست؟

می‌خواهیم رفتار برنامه روشن باشد، خطاها زودتر پیدا شوند و اجرای برنامه تا حد ممکن قابل‌تکرار و قابل‌بررسی باشد.

- تبدیل خودکار و پنهانی بین نوع‌های عددی نداریم؛ تبدیل `int` به `float` باید صریح باشد.
- در زبان `null` نداریم؛ نبودن مقدار و خطا باید با نوع‌ها و مقدارهای مشخص نمایش داده شوند.
- کارهایی مثل ورودی‌وخروجی و فراخوانی مدل باید در تعریف تابع اعلام شوند.
- ابعاد Tensor در بررسی نوع آن نقش دارند.
- هر خطا کد مشخص، محل دقیق در کد منبع و پیشنهاد اصلاح دارد.
- می‌توان داخل برنامه تست نوشت و با `fi test` اجرا کرد.
- `record` و `schema` برای تعریف داده‌های ساختاریافته و نوع‌دار هستند.
- پرامپت‌ها و فراخوانی ابزارها ساختار مشخص و قابل‌بررسی دارند.
- دستور `fi enforce` می‌تواند پذیرش یک اصلاح را به رفع خطاها، موفقیت تست‌های بازگشتی و بررسی مدرک اصلاح وابسته کند.

این‌ها قابلیت‌های نسخهٔ فعلی‌اند. هدف‌های بلندمدت Fi به‌عنوان یک زبان سیستمی در [docs/VISION.md](docs/VISION.md) آمده‌اند؛ آن هدف‌ها را نباید با قابلیت‌های تکمیل‌شده اشتباه گرفت.

## Fi کد را چطور کامپایل و اجرا می‌کند؟

Fi یک مسیر مشترک برای خواندن و بررسی کد دارد. بعد از آن، برنامه می‌تواند از سه مسیر اجرا شود:

```text
                 کد منبع Fi
                      |
        lexer -> parser -> type checker
                      |
                bytecode (FIBC)
                /     |      \\
               VM  Cranelift  LLVM
             پیش‌فرض   JIT     AOT
```

- **VM یا ماشین مجازی (روش پیش‌فرض):** بایت‌کد Fi را اجرا می‌کند و فعلاً بیشترین تعداد قابلیت‌های زبان را پشتیبانی می‌کند.
- **Cranelift JIT:** بخش‌های پشتیبانی‌شدهٔ برنامه را هنگام اجرا به کد ماشین تبدیل می‌کند. با `fi run --jit` یا `fi exec --jit` فعال می‌شود. اگر به عملیاتی برسد که پشتیبانی نمی‌کند، اجرا به VM برمی‌گردد.
- **LLVM AOT:** بخش‌های پشتیبانی‌شده را پیش از اجرا کامپایل می‌کند و یک فایل اجرایی بومی می‌سازد. دستور آن `fi build --backend llvm` است. برای ساخت، فایل‌های توسعهٔ LLVM 14 و یک کامپایلر C جهت لینک کردن لازم است.

این سه مسیر هنوز همهٔ قابلیت‌ها را به یک اندازه پشتیبانی نمی‌کنند. پشتیبانی JIT از بعضی عملیات فعلاً فقط روی Unix وجود دارد و قابلیت‌هایی مثل agent، prompt و tensor همچنان از مسیر VM اجرا می‌شوند.

## وضعیت پشتیبانی در نسخهٔ 0.5.8

| قابلیت | VM | Cranelift JIT | LLVM AOT |
|---|---:|---:|---:|
| عملیات عددی، bool و float | بله | بله | بله |
| فراخوانی مستقیم تابع و بازگشت بازگشتی | بله | بله | بله |
| رشته و عملیات رشته‌ای | بله | Unix | بله |
| عملیات bytes | بله | Unix | بله |
| Record و دسترسی به فیلدها | بله | Unix | بله |
| Record تو در تو و مقایسهٔ ساختاری | بله | Unix | بله |
| `assert` و `check` | بله | Unix | بله |
| ارتباط با C (FFI) | بله، با مجوز | Unix، با مجوز | بخش پشتیبانی‌شده، با مجوز |
| قابلیت‌های agent، prompt و tensor | بله | بازگشت به VM | مسیر VM |

این جدول وضعیت مستندشده در نسخهٔ `0.5.8` را خلاصه می‌کند؛ به معنی یکسان بودن رفتار یا سرعت همهٔ عملیات در تمام سیستم‌عامل‌ها نیست. جزئیات هر نسخه را در [CHANGELOG.md](CHANGELOG.md) ببینید.
## شروع سریع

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
# دیاگنوستیک‌ها را رفع کنید، تست regression اضافه کنید، .fi/enforce/tests.proof.txt را پر کنید، سپس:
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

## بک‌اندهای اجرا

Fi به صورت پیش‌فرض bytecode را از طریق یک stack VM (`fi-vm`) اجرا می‌کند.
یک Cranelift JIT (`fi-jit`) مسیر سریع را فراهم می‌کند:

- `fi run --jit` / `fi exec --jit` کامپایل JIT را امتحان می‌کنند.
- اگر برنامه از عملیات پشتیبانی‌نشده (agentها، promptها، tensorها) استفاده کند
  یا کامپایل شکست بخورد، اجرا به صورت خودکار به VM برمی‌گردد.
- JIT از حساب/مقایسه integer، bool و float پشتیبانی می‌کند، از جمله float `%`
  از طریق libm `fmod` روی Unix. باقیمانده float روی پلتفرم‌های غیر Unix یا اگر
  libm موجود نباشد به VM برمی‌گردد.
- literalهای رشته، الحاق رشته (`+`) و برابری رشته (`==`/`!=`) روی Unix
  JIT-کامپایل می‌شوند؛ عملیات رشته روی پلتفرم‌های غیر Unix به VM برمی‌گردند.
- برابری ساختاری رکورد (`==`/`!=`) روی Unix JIT-کامپایل می‌شود (فیلد به فیلد
  روی فیلدهای int/float/string/رکورد تو در تو).
- literalهای رکورد (`Name { field: expr }`) و دسترسی فیلد (`record.field`)
  JIT-کامپایل می‌شوند؛ مقایسه رکورد به VM برمی‌گردد (که رکوردها را ساختاری
  مقایسه می‌کند).
- `main` که رکورد برمی‌گرداند به VM برمی‌گردد تا CLI اشاره‌گر خام رکورد چاپ نکند.
- `assert`، `check`، نمایه‌سازی bytes (`b[i]`) و برش bytes (`b[start..end]`) روی
  Unix JIT-کامپایل می‌شوند؛ خطای `assert` کد `R0009` و نمایه‌سازی خارج از محدوده
  کد `R0016` را مثل VM گزارش می‌دهد.
- literalهای bytes، الحاق (`+`)، برابری (`==`/`!=`)، ترتیب واژه‌نامه‌ای
  (`<`, `<=`, `>`, `>=`)، `bytes_len`، `str_to_bytes` و `bytes_to_str` روی Unix
  JIT-کامپایل می‌شوند؛ عملیات bytes روی پلتفرم‌های غیر Unix به VM برمی‌گردند.
- فراخوانی‌های مستقیم تابع JIT-کامپایل می‌شوند؛ بازگشت کار می‌کند.
- `print` روی Unix برای آرگومان‌های `int`، `float`، `bool`، `str` و `bytes` JIT-کامپایل می‌شود و همان قالب خروجی VM را دارد.
- فراخوانی‌های Extern C روی Unix برای نتایج `int`/`float`/`bool`/`unit` و
  پارامترهای `int`/`float`/`bool` وقتی `--allow-ffi` (و اختیاری
  `--allow-ffi-lib`) داده شود JIT-کامپایل می‌شوند.
- JIT و VM را با `cargo run --release -p fi-jit --example bench -- [n]` مقایسه
  کنید (پیش‌فرض `n=30`؛ CI برای سرعت از `22` استفاده می‌کند).

بنچمارک برنامه‌های بازگشتی `fib(n)` با integer و float را در هر دو موتور اجرا
می‌کند، تطابق نتایج را بررسی می‌کند و زمان‌ها به‌همراه نسبت سرعت را برای هر کدام
چاپ می‌کند.

بک‌اند LLVM AOT (`fi-llvm`) بیلدهای native ahead-of-time را فراهم می‌کند:

- `fi build --backend llvm -o hello examples/hello.fi` یک LLVM object تولید
  می‌کند و آن را با کامپایلر C سیستم به یک فایل اجرایی native لینک می‌کند.
- اولین slice از حساب integer/bool، مقایسه‌ها، کنترل جریان، فراخوانی‌های مستقیم
  و `print(int)` پشتیبانی می‌کند.
- مقادیر integer، bool، float، string، bytes، unit و record پشتیبانی می‌شوند
  (از جمله الحاق string/bytes، برابری، ترتیب bytes، indexing/slicing bytes،
  چاپ، بازگشت unit، `str_to_bytes`/`bytes_to_str`/`bytes_len`، `assert`، خروجی
  trace `check`، literalهای record با دسترسی فیلد، مقادیر نوع‌دار فیلدها در هر
  عملیات پشتیبانی‌شده، برابری ساختاری record (`==`/`!=`) شامل recordهای تو در تو،
  ارسال و بازگشت record توسط تابع‌ها و `main`ی که record برمی‌گرداند (مقدار چاپ
  نمی‌شود))؛ سایر امکانات runtime تا sliceهای بعدی LLVM روی مسیرهای VM/JIT
  می‌مانند.
- بیلد به فایل‌های توسعه LLVM 14 (`LLVM_SYS_140_PREFIX`) و یک کامپایلر C برای
  لینک نیاز دارد.

## ساختار

| Crate | نقش |
| --- | --- |
| `fi-diagnostics` | کدهای خطا، رندر، کاتالوگ `explain` |
| `fi-syntax` | spanها و AST |
| `fi-lexer` | توکن‌ها |
| `fi-parser` | پارسر بازگشتی نزولی با recovery |
| `fi-typeck` | تایپ‌ها، افکت‌ها، شکل تنسورها |
| `fi-ir` | bytecode و کدک باینری |
| `fi-codegen` | AST به bytecode |
| `fi-vm` | stack VM بدون رجیستر و host builtinها |
| `fi-jit` | مسیر سریع Cranelift JIT برای برنامه‌های integer/bool/float/string/record/bytes |
| `fi-llvm` | بک‌اند native LLVM AOT برای برنامه‌های integer/bool/float/string/bytes/unit |

برای چشم‌انداز زبان/محصول [docs/VISION.md](docs/VISION.md)، برای مرجع فعلی
زبان [docs/spec.md](docs/spec.md)، برای نقشه امکانات AI
[docs/ai-features.md](docs/ai-features.md)، برای طرح فعلی زیرسیستم enforcement
[docs/ENFORCEMENT_PLAN.md](docs/ENFORCEMENT_PLAN.md) و برای نسخه‌بندی
feature/diagnostic/format [docs/VERSIONING.md](docs/VERSIONING.md) را ببینید.

## مجوز

Apache-2.0. [LICENSE](LICENSE) را ببینید.