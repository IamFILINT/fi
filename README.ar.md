# Fi

**اللغات:** [English](README.md) · [Русский](README.ru.md) · [中文](README.zh.md) · [فارسی](README.fa.md) · [العربية](README.ar.md)

Fi لغة برمجة تجريبية مبنية للكود المُولَّد آلياً.

الإصدار الحالي: `0.5.8`. ملاحظات الإصدار في [CHANGELOG.md](CHANGELOG.md).

النهج المعتاد يُعلّم النماذج كتابة لغات موجهة للبشر. Fi يسلك الطريق المعاكس:
لغة صغيرة، منتظمة، صريحة تماماً، قواعدها تجعل من المستحيل التعبير بصمت عن
الأخطاء الشائعة لنماذج اللغة.

## قواعد التصميم

1. **لا تحويلات ضمنية.** `int` و `float` لا يختلطان أبداً بدون cast.
2. **لا null، لا دوال جزئية.** كل قيمة total؛ الأخطاء قيم.
3. **تأثيرات مُطبّعة.** I/O واستدعاءات النماذج يجب أن تُصرَّح على الدالة.
4. **Tensores مُتفقَّة الشكل.** أبعاد Tensor تشارك في فحص الأنواع.
5. **host API حتمي.** استدعاءات النموذج قابلة للتكرار؛ تتبعات agent صريحة.
6. **تشخيصات قابلة للقراءة آلياً.** كل خطأ له كود `E####` مستقر، ونطاق
   مصدر، وإصلاح مقترح.
7. **توليد مُتحقق.** قيود `assert` و `check` و `ask` تُبقي خرج النموذج داخل
   الحدود المُصرَّحة.
8. **اختبارات على مستوى المصدر.** كتل `test` و `fi test` تجعل البرامج المُولَّدة
   ذاتية التحقق.
9. **مخرجات مُطبّعة مُهيكلة.** `record` و `schema` و `ask_as` تجعل نتائج
   النموذج records مسماة بدلاً من سلاسل غير مفحوصة.
10. **Prompts قابلة للتركيب.** إعلانات `prompt` النقية وكتل `chain` المُتتبَّعة
    تجعل سير عمل prompt صريحاً وقابل للتكرار.
11. **تحسين مبني على مقاييس.** كتل `optimize` تُقيّم مرشحي prompt بمقاييس
    اختبار على مستوى المصدر.
12. **استدعاءات أدوات مُطبّنة.** `tool` و `tools(...)` و `ask_tool(...)` تُبقي
    استخدام agent للأدوات حتمياً ونقياً ومُفحصاً حسب نوع الإرجاع.
13. **enforcement بأسلوب fail-closed.** `fi enforce` يحول التشخيصات إلى مشكلة
    قابلة للقراءة، ويطلب اجتياز اختبارات regression، ويقبل proof مختوماً فقط
    بعد إعادة التحقق من المصدر المُصلح و toolchain من قبل المترجم. مع ضبط
    `FI_ENFORCE_KEY`، يكتب CI/يتحقق من موافقة مخفية.

## 流水线

```
source -> lexer -> parser -> AST -> type/effect/shape check -> typed IR -> bytecode ─┬─→ VM (افتراضي)
                                                                                └─→ Cranelift JIT (--jit, integer/bool/float/string/record/bytes)
```

## شروع سريع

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
# أصلح التشخيصات، أضف اختبار regression، املأ .fi/enforce/tests.proof.txt، ثم:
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

## backends التنفيذ

Fi يُنفّذ bytecode افتراضياً عبر VM مكدس (`fi-vm`). Cranelift JIT (`fi-jit`)
يوفر مساراً سريعاً:

- `fi run --jit` / `fi exec --jit` يحاولان JIT compile.
- إذا استخدم البرنامج عمليات غير مدعومة (agents، prompts، tensors) أو فشل
  compile، يعود التنفيذ تلقائياً إلى VM.
- JIT يدعم حساب/مقارنة integers و bool و float، بما في ذلك float `%` عبر libm
  `fmod` على Unix. باقي float يعود إلى VM على منصات غير Unix أو إذا كان libm
  غير متاح.
- string literals، string concatenation (`+`) و string equality (`==`/`!=`) تُترجم
  JIT على Unix؛ عمليات string تعود إلى VM على منصات غير Unix.
- record structural equality (`==`/`!=`) تُترجم JIT على Unix (حقل بحقل على
  حقول int/float/string/records متداخلة).
- record literals (`Name { field: expr }`) و field access (`record.field`) تُترجم
  JIT؛ مقارنة record تعود إلى VM (الذي يقارن records بنيوياً).
- `main` الذي يُرجع record يعود إلى VM حتى لا يطبع CLI pointer خاماً للـ record.
- `assert` و `check` و indexing للـ bytes (`b[i]`) و slicing للـ bytes (`b[start..end]`)
  تُترجم JIT على Unix؛ فشل `assert` يُبلغ `R0009` وindexing خارج الحدود يُبلغ `R0016`
  مثل VM.
- bytes literals، concatenation (`+`)، equality (`==`/`!=`)، lexical ordering
  (`<`, `<=`, `>`, `>=`)، `bytes_len`، `str_to_bytes` و `bytes_to_str` تُترجم
  JIT على Unix؛ عمليات bytes تعود إلى VM على منصات غير Unix.
- direct function calls تُترجم JIT؛ recursion يعمل.
- `print` يُترجم JIT على Unix لمعاملات `int` و `float` و `bool` و `str` و `bytes` بنفس تنسيق إخراج VM.
- Extern C calls تُترجم JIT على Unix لنتائج `int`/`float`/`bool`/`unit` ومعاملات
  `int`/`float`/`bool` عندما يُعطى `--allow-ffi` (و اختيارياً
  `--allow-ffi-lib`).
- قارن JIT و VM بـ `cargo run --release -p fi-jit --example bench -- [n]`
  (افتراضي `n=30`؛ CI يستخدم `22` للسرعة).

الbenchmark يشغّل برامج `fib(n)` recursive integer و float في كلا المحركين،
يتحقق من تطابق النتائج، ويطبع timings مع نسبة speedup لكل منهما.

backend LLVM AOT (`fi-llvm`) يوفر builds native ahead-of-time:

- `fi build --backend llvm -o hello examples/hello.fi` يُصدر LLVM object ويُربط
  إلى executable native بـ C compiler النظام.
- الشريحة الأولى تدعم integer/bool arithmetic، comparisons، control flow،
  direct calls و `print(int)`.
- values من integer، bool، float، string، bytes، unit و record مدعومة (بما في ذلك
  string/bytes concatenation، equality، bytes ordering، bytes indexing/slicing،
  printing، unit returns، `str_to_bytes`/`bytes_to_str`/`bytes_len`، `assert`،
  `check` trace output، و record literals مع field access، وقيم الحقول المكتوبة
  في أي عملية مدعومة، وتساوي record البنيوي (`==`/`!=`) بما في ذلك records
  المتداخلة، وتمرير records وإرجاعها من الدوال، و`main` الذي يعيد record (لا
  تُطبع قيمته))؛ بقية runtime features تبقى على مسارات VM/JIT حتى شرائح LLVM
  لاحقة.
- البناء يتطلب ملفات تطوير LLVM 14 (`LLVM_SYS_140_PREFIX`) و C compiler للربط.

## هيكل

| Crate | الدور |
| --- | --- |
| `fi-diagnostics` | رموز الأخطاء، rendering، كتالوج `explain` |
| `fi-syntax` | spans و AST |
| `fi-lexer` | tokens |
| `fi-parser` | parser recursive-descent مع recovery |
| `fi-typeck` | أنواع، تأثيرات، أشكال tensor |
| `fi-ir` | bytecode و binary codec |
| `fi-codegen` | AST إلى bytecode |
| `fi-vm` | stack VM بدون registers و host builtins |
| `fi-jit` | مسار سريع Cranelift JIT لبرامج integer/bool/float/string/record/bytes |
| `fi-llvm` | backend native LLVM AOT لبرامج integer/bool/float/string/bytes/unit |

见 [docs/VISION.md](docs/VISION.md) لرؤية اللغة/المنتج،
[docs/spec.md](docs/spec.md) للمرجع الحالي للغة،
[docs/ai-features.md](docs/ai-features.md) لخريطة ميزات AI،
[docs/ENFORCEMENT_PLAN.md](docs/ENFORCEMENT_PLAN.md) لخطة subsystem enforcement
الحالية، و [docs/VERSIONING.md](docs/VERSIONING.md) لإصدارات
feature/diagnostic/format.

## الترخيص

Apache-2.0. انظر [LICENSE](LICENSE).