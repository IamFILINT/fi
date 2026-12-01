use std::fmt;

mod sha256;
pub use sha256::{hmac_sha256_hex, sha256_hex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub fn merge(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => write!(f, "error"),
            Self::Warning => write!(f, "warning"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

impl Label {
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    pub labels: Vec<Label>,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn error(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            message: message.into(),
            labels: Vec::new(),
            help: None,
        }
    }

    pub fn warning(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Warning,
            message: message.into(),
            labels: Vec::new(),
            help: None,
        }
    }

    pub fn label(mut self, span: Span, message: impl Into<String>) -> Self {
        self.labels.push(Label::new(span, message));
        self
    }

    pub fn help(mut self, message: impl Into<String>) -> Self {
        self.help = Some(message.into());
        self
    }

    pub fn render(&self, source: &str, file: &str) -> String {
        let mut out = format!("{}[{}]: {}\n", self.severity, self.code, self.message);
        out.push_str(&format!(
            "  --> {}:{}\n",
            file,
            location(
                source,
                self.labels.first().map(|l| l.span.start).unwrap_or(0)
            )
            .format()
        ));
        for label in &self.labels {
            out.push_str(&render_label(source, label));
        }
        if let Some(help) = &self.help {
            out.push_str(&format!("   = help: {}\n", help));
        }
        out
    }
}

#[derive(Default)]
pub struct DiagnosticBag {
    diagnostics: Vec<Diagnostic>,
}

impl DiagnosticBag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn extend(&mut self, other: DiagnosticBag) {
        self.diagnostics.extend(other.diagnostics);
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    pub fn len(&self) -> usize {
        self.diagnostics.len()
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn into_diagnostics(self) -> Vec<Diagnostic> {
        self.diagnostics
    }

    pub fn render_all(&self, source: &str, file: &str) -> String {
        let mut out = String::new();
        for diagnostic in &self.diagnostics {
            out.push_str(&diagnostic.render(source, file));
            out.push('\n');
        }
        out
    }
}

struct Location {
    line: usize,
    column: usize,
}

impl Location {
    fn format(&self) -> String {
        format!("{}:{}", self.line, self.column)
    }
}

fn location(source: &str, offset: usize) -> Location {
    let offset = offset.min(source.len());
    let before = &source[..offset];
    let line = before.bytes().filter(|b| *b == b'\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(1, |s| s.len() + 1);
    Location { line, column }
}

fn render_label(source: &str, label: &Label) -> String {
    let start = label.span.start.min(source.len());
    let end = label.span.end.max(start).min(source.len());
    let loc = location(source, start);
    let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[end..].find('\n').map_or(source.len(), |i| end + i);
    let line_text = source[line_start..line_end].trim_end_matches('\r');
    let width = source[line_start..start].chars().count().max(1);
    let len = source[start..end].chars().count().max(1);
    let gutter = loc.line.to_string().len();
    let mut out = String::new();
    out.push_str(&" ".repeat(gutter));
    out.push_str(" |\n");
    out.push_str(&format!("{} | {}\n", loc.line, line_text));
    out.push_str(&" ".repeat(gutter));
    out.push_str(" | ");
    out.push_str(&" ".repeat(width - 1));
    out.push_str(&"^".repeat(len));
    out.push(' ');
    out.push_str(&label.message);
    out.push('\n');
    out
}

pub const DIAGNOSTIC_CATALOG: &[(&str, &str)] = &[
    ("E0101", "Unexpected character. Fi only accepts ASCII identifiers, decimal numbers, strings, and the documented operators."),
    ("E0102", "Unterminated string literal. Close the string with a double quote or escape the quote you meant to include."),
    ("E0103", "Invalid string escape. Supported escapes are \\\\, \\\", \\n, \\t, and \\r."),
    ("E0201", "Unexpected token. The parser expected a different token at this position."),
    ("E0202", "Expected token. A required piece of syntax is missing here."),
    ("E0203", "Unterminated block. Every opening brace must have a matching closing brace."),
    ("E0301", "Type mismatch. Fi never converts between types implicitly; add an explicit conversion or fix the annotation."),
    ("E0302", "Unknown variable. Declare it with `let` before use, or check the spelling."),
    ("E0303", "Unknown function. Call a declared function or one of the documented builtins."),
    ("E0304", "Wrong number of arguments. The call must match the declared parameter count exactly."),
    ("E0305", "Invalid call target. Call a declared function or builtin by name; local bindings are not callable."),
    ("E0306", "Both branches of `if` must produce the same type."),
    ("E0307", "Duplicate binding. A name can only be declared once in the same scope."),
    ("E0308", "Unknown type name. Use a built-in type or a declared record."),
    ("E0309", "Invalid record field. Declare the field on the record before accessing it."),
    ("E0310", "Invalid schema. Use `schema(\"RecordName\")` with a declared record."),
    ("E0311", "Invalid optimizer. An `optimize` block must name a declared prompt, provide at least one candidate, and use existing tests as metrics."),
    ("E0312", "Invalid tool call. Declare tools with `tool`, pass existing names to `tools(...)`, and give every listed tool the same return type."),
    ("E0401", "Undeclared effect. Add the effect to the function's `effects` clause."),
    ("E0402", "Unknown effect. Fi effects are `io` and `agent`."),
    ("E0403", "`ask`, `ask_as`, `ask_tool`, and `emit` may only be used inside an `agent` block."),
    ("E0406", "Impure prompt. Prompt and tool declaration bodies must be pure expressions."),
    ("E0501", "Tensor shape mismatch. Elementwise operations require identical shapes."),
    ("E0502", "Tensor dimensions must be integer literals so they can be checked at compile time."),
    ("E0503", "Tensor elements must be float literals or float expressions."),
    ("E0601", "Duplicate test. Give each `test` block a distinct string name."),
    ("E0701", "Open enforcement challenge. Fix every listed diagnostic and provide a receipt before the gate can pass."),
    ("E0702", "Invalid or incomplete fix receipt. Every challenge diagnostic needs a fixed resolution with new passing regression tests."),
    ("E0703", "Toolchain fingerprint mismatch. The receipt was produced by a different compiler or diagnostic catalog."),
    ("E0704", "Enforcement evidence failed. Diagnostics remain, tests failed, or no tests were found."),
    ("E0705", "Missing enforcement challenge. Run `fi enforce <file.fi>` first and keep the generated challenge."),
    ("E0706", "Invalid enforcement attestation key, key id, or MAC. Set `FI_ENFORCE_KEY` to the CI-only value and keep attestations untampered."),
    ("E0707", "Enforcement attestation does not match the receipt. Recreate the attestation from the verified receipt."),
    ("E0708", "Missing or invalid challenge MAC. Let CI create the challenge with `FI_ENFORCE_KEY` set, or unset the key for local checks."),
    ("E0709", "Missing or invalid receipt MAC. Let CI sign the receipt with `FI_ENFORCE_KEY`, or unset the key for local checks."),
    ("E0801", "Unsupported extern ABI. Phase B supports only `extern \"C\" from \"...\" { ... }`."),
    ("E0802", "Unsupported extern type. Phase B extern supports int, float, bool, and unit in C ABI signatures."),
    ("R0001", "Stack underflow inside the Fi VM. This usually indicates a compiler bug."),
    ("R0002", "Invalid runtime operand. A value of the wrong kind reached an operation."),
    ("R0003", "Unknown function in bytecode. Rebuild the program from source."),
    ("R0004", "Runtime argument count mismatch. Rebuild the program from source."),
    ("R0005", "Division by zero. Fi does not produce infinities from integer division."),
    ("R0006", "Tensor shape mismatch at runtime. Rebuild the program so shapes are checked statically."),
    ("R0007", "No `main` function found. Add `fn main() -> int { ... }`."),
    ("R0008", "Instruction limit exceeded. Check loops for a condition that never becomes false."),
    ("R0009", "Assertion failed. The `assert` condition evaluated to false at runtime."),
    ("R0010", "Generation constraint failed. An `ask` constraint rejected the deterministic response, or a `regex`/`decoder` constraint was invalid."),
    ("R0011", "Test function missing from bytecode. Rebuild the program and ensure the test name was preserved."),
    ("R0012", "Invalid schema or field access. Use a declared record schema and an existing field."),
    ("R0013", "Invalid tool call. `ask_tool` expects a valid tool set from `tools(...)`, which must name compiled tool declarations."),
    ("R0014", "Integer overflow. Fi reports overflow from division and remainder instead of wrapping."),
    ("R0101", "Extern library load/symbol lookup failed. Check the library path, ABI, and exported symbol name."),
    ("R0102", "Extern call failed due to unsupported or mismatched signature/types at runtime."),
    ("R0103", "Extern FFI call blocked by capability/policy. Enable FFI explicitly for this run."),
];

pub fn explain(code: &str) -> Option<&'static str> {
    DIAGNOSTIC_CATALOG
        .iter()
        .find(|(candidate, _)| *candidate == code)
        .map(|(_, text)| *text)
}

pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn hash_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    hash_update(FNV_OFFSET, bytes)
}

pub fn catalog_fingerprint() -> u64 {
    let mut hash = FNV_OFFSET;
    for &(code, text) in DIAGNOSTIC_CATALOG {
        hash = hash_update(hash, code.as_bytes());
        hash = hash_update(hash, b"\0");
        hash = hash_update(hash, text.as_bytes());
        hash = hash_update(hash, b"\n");
    }
    hash
}

pub fn rustc_fingerprint() -> String {
    let version = option_env!("FI_RUSTC_VERSION").unwrap_or("unknown");
    sha256_hex(version.as_bytes())[..16].to_string()
}

pub fn toolchain_fingerprint() -> String {
    format!(
        "fi-{}-{}-{:016x}",
        env!("CARGO_PKG_VERSION"),
        rustc_fingerprint(),
        catalog_fingerprint()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_span() {
        let source = "let x: int = 1.5;\n";
        let d = Diagnostic::error("E0301", "type mismatch")
            .label(Span::new(14, 17), "expected `int`, found `float`")
            .help("change the annotation to `float`");
        let rendered = d.render(source, "test.fi");
        assert!(rendered.contains("test.fi:1:15"));
        assert!(rendered.contains("expected `int`, found `float`"));
        assert!(rendered.contains("help: change the annotation"));
    }

    #[test]
    fn fnv_hash_matches_reference() {
        assert_eq!(hash_bytes(b""), FNV_OFFSET);
        assert_eq!(hash_bytes(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert!(toolchain_fingerprint().starts_with("fi-"));
        assert_eq!(rustc_fingerprint().len(), 16);
    }

    #[test]
    fn catalog_covers_codes() {
        assert!(explain("E0301").is_some());
        assert!(explain("E0312").is_some());
        assert!(explain("E0701").is_some());
        assert!(explain("E0801").is_some());
        assert!(explain("E0802").is_some());
        assert!(explain("R0013").is_some());
        assert!(explain("R0014").is_some());
        assert!(explain("R0101").is_some());
        assert!(explain("R0102").is_some());
        assert!(explain("R0103").is_some());
        assert!(explain("Z9999").is_none());
    }
}
