# Fi

**زبان‌ها:** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi یک زبان برنامه‌نویسی آزمایشی است که برای کد تولیدشده توسط ماشین ساخته شده
است.

نسخه فعلی: `0.5.8`. برای یادداشت‌های انتشار [CHANGELOG.md](CHANGELOG.md) را
ببینید.

روش معمول به مدل‌ها یاد می‌دهد زبان‌های انسان‌محور بنویسند. Fi مسیر مخالف را
می‌رود: یک زبان کوچک، منظم و کاملاً صریح که قوانینش بیان بی‌صدای اشتباهات رایج
مدل‌های زبانی را غیرممکن می‌کند.

## قوانین طراحی

1. **هیچ تبدیل ضمنی‌ای نیست.** `int` و `float` بدون cast هرگز قاطی نمی‌شوند.
2. **هیچ null، هیچ تابع جزئی‌ای نیست.** هر مقدار total است؛ خطاها مقدار هستند.
3. **افکت‌های تایپ‌دار.** I/O و فراخوانی‌های مدل باید روی تابع اعلام شوند.
4. **تنسورهای shape-checked.** ابعاد تنسور در type checking شرکت می‌کنند.
5. **host API قطعی.** فراخوانی‌های مدل قابل تکرار هستند؛ traceهای agent صریح‌اند.
6. **دیاگنوستیک‌های ماشین‌خوان.** هر خطا کد پایدار `E####`، span منبع و
   اصلاح پیشنهادی دارد.
7. **تولید اعتبارسنجی‌شده.** محدودیت‌های `assert`، `check` و `ask` خروجی مدل را
   داخل مرزهای اعلام‌شده نگه می‌دارند.
8. **تست‌های سطح منبع.** بلوک‌های `test` و `fi test` برنامه‌های تولیدشده را
   خودآزمون می‌کنند.
9. **خروجی‌های ساختاریافته تایپ‌دار.** `record`، `schema` و `ask_as` نتایج مدل
   را به رکوردهای نام‌دار به جای رشته‌های بررسی‌نشده تبدیل می‌کنند.
10. **پرامپت‌های قابل ترکیب.** اعلان‌های خالص `prompt` و بلوک‌های traceشده `chain`
    جریان‌های کاری پرامپت را صریح و قابل تکرار می‌کنند.
11. **بهینه‌سازی مبتنی بر متریک.** بلوک‌های `optimize` کاندیدهای پرامپت را با
    متریک‌های تست سطح منبع امتیازدهی می‌کنند.
12. **فراخوانی‌های تایپ‌دار ابزار.** `tool`، `tools(...)` و `ask_tool(...)` استفاده
    agent از ابزار را قطعی، خالص و با نوع بازگشتی بررسی‌شده نگه می‌دارند.
13. **enforcement به صورت fail-closed.** `fi enforce` دیاگنوستیک‌ها را به یک
    مشکل خوانا تبدیل می‌کند، تست‌های regression گذرا را می‌خواهد و فقط پس از
    اعتبارسنجی دوباره منبع و toolchain تعمیرشده توسط کامپایلر، proof مهرشده را
    می‌پذیرد. با تنظیم `FI_ENFORCE_KEY`، CI یک تأییدیه پنهان می‌نویسد/تأیید
    می‌کند.

## پایپلاین

```
source -> lexer -> parser -> AST -> type/effect/shape check -> typed IR -> bytecode ─┬─→ VM (پیش‌فرض)
                                                                                └─→ Cranelift JIT (--jit, integer/bool/float/string/record/bytes)
```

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