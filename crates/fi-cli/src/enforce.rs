use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use fi_diagnostics::{hash_bytes, hmac_sha256_hex, sha256_hex, DiagnosticBag};
use fi_syntax::Program;

pub const PROBLEM_FORMAT: &str = "fi-problem-v1";
pub const PROOF_FORMAT: &str = "fi-proof-v1";
pub const APPROVAL_FORMAT: &str = "fi-approval-v1";
pub const ENFORCE_DIR: &str = ".fi/enforce";
pub const KEY_ENV: &str = "FI_ENFORCE_KEY";
pub const KEY_ID_ENV: &str = "FI_ENFORCE_KEY_ID";
pub const DEFAULT_KEY_ID: &str = "default";
pub const KEY_MIN_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub toolchain: String,
    pub id: String,
    pub source_hash: String,
    pub baseline_tests: Vec<String>,
    pub diagnostics: Vec<ProblemDiagnostic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemDiagnostic {
    pub id: String,
    pub code: String,
    pub severity: String,
    pub span_start: usize,
    pub span_end: usize,
    pub message: String,
    pub help: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub toolchain: String,
    pub problem: String,
    pub source: String,
    pub resolutions: Vec<Resolution>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub id: String,
    pub status: String,
    pub summary: String,
    pub tests: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub key_id: String,
    pub toolchain: String,
    pub problem: String,
    pub source: String,
    pub proof: String,
    pub mac: String,
}

pub fn hash_source(source: &str) -> String {
    sha256_hex(source.as_bytes())
}

fn stem_path(source_path: &str, suffix: &str) -> PathBuf {
    let source = Path::new(source_path);
    let parent = source.parent().unwrap_or_else(|| Path::new(""));
    let stem = source.file_stem().and_then(|v| v.to_str()).unwrap_or("fi");
    let dir = if parent.as_os_str().is_empty() {
        PathBuf::from(ENFORCE_DIR)
    } else {
        parent.join(ENFORCE_DIR)
    };
    dir.join(format!("{stem}{suffix}"))
}

pub fn problem_path(source_path: &str) -> PathBuf {
    stem_path(source_path, ".problem.txt")
}

pub fn proof_path(source_path: &str) -> PathBuf {
    stem_path(source_path, ".proof.txt")
}

pub fn approval_path(source_path: &str) -> PathBuf {
    stem_path(source_path, ".approval")
}

pub fn problem_from(
    source: &str,
    program: Option<&Program>,
    diagnostics: &DiagnosticBag,
) -> Problem {
    let toolchain = fi_diagnostics::toolchain_fingerprint();
    let source_hash = hash_source(source);
    let baseline_tests = program
        .map(|p| p.tests.iter().map(|t| t.name.clone()).collect())
        .unwrap_or_default();
    let diagnostics = diagnostics
        .diagnostics()
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let id = format!(
                "D{:04}-{:016x}",
                i + 1,
                hash_bytes(format!("{}:{}:{i}", d.code, d.message).as_bytes())
            );
            let (span_start, span_end) = d
                .labels
                .first()
                .map_or((0, 0), |l| (l.span.start, l.span.end));
            ProblemDiagnostic {
                id,
                code: d.code.to_string(),
                severity: d.severity.to_string(),
                span_start,
                span_end,
                message: d.message.clone(),
                help: d.help.clone(),
            }
        })
        .collect();
    let mut problem = Problem {
        toolchain,
        id: String::new(),
        source_hash,
        baseline_tests,
        diagnostics,
    };
    problem.id = problem_id(&problem);
    problem
}

fn problem_id(problem: &Problem) -> String {
    let mut key = String::new();
    key.push_str(&problem.toolchain);
    key.push('\n');
    key.push_str(&problem.source_hash);
    key.push('\n');
    for t in &problem.baseline_tests {
        key.push_str("test\t");
        key.push_str(t);
        key.push('\n');
    }
    for d in &problem.diagnostics {
        key.push_str("diag\t");
        key.push_str(&d.id);
        key.push('\t');
        key.push_str(&d.code);
        key.push('\t');
        key.push_str(&d.severity);
        key.push('\t');
        key.push_str(&d.span_start.to_string());
        key.push('\t');
        key.push_str(&d.span_end.to_string());
        key.push('\t');
        key.push_str(&d.message);
        key.push('\t');
        key.push_str(d.help.as_deref().unwrap_or(""));
        key.push('\n');
    }
    format!("{:016x}", hash_bytes(key.as_bytes()))
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(value: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next().ok_or_else(|| "trailing escape".to_string())? {
            '\\' => out.push('\\'),
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            other => return Err(format!("unknown escape `\\{other}`")),
        }
    }
    Ok(out)
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (l, r) in left.iter().zip(right) {
        diff |= *l ^ *r;
    }
    diff == 0
}

fn seal_lines(lines: &[String]) -> String {
    sha256_hex(lines.join("\n").as_bytes())
}

pub fn serialize_problem(problem: &Problem) -> String {
    let mut lines = vec![
        PROBLEM_FORMAT.to_string(),
        format!("toolchain\t{}", escape(&problem.toolchain)),
        format!("id\t{}", problem.id),
        format!("source\t{}", problem.source_hash),
    ];
    for t in &problem.baseline_tests {
        lines.push(format!("baseline-test\t{}", escape(t)));
    }
    for d in &problem.diagnostics {
        lines.push(format!(
            "diagnostic\t{}\t{}\t{}\t{}\t{}\t{}",
            d.id,
            d.code,
            d.severity,
            d.span_start,
            d.span_end,
            escape(&d.message)
        ));
        if let Some(help) = &d.help {
            lines.push(format!("help\t{}\t{}", d.id, escape(help)));
        }
    }
    let seal = seal_lines(&lines);
    lines.push(format!("seal\t{seal}"));
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn parse_problem(text: &str) -> Result<Problem, String> {
    let mut lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(|l| l.as_str()) != Some(PROBLEM_FORMAT) {
        return Err("not a fi problem file".to_string());
    }
    let seal_line = lines.pop().ok_or_else(|| "empty problem".to_string())?;
    let seal = seal_line
        .strip_prefix("seal\t")
        .ok_or_else(|| "problem is missing a seal".to_string())?;
    if !constant_time_eq(&seal_lines(&lines), seal) {
        return Err("problem seal mismatch".to_string());
    }
    let mut problem = Problem {
        toolchain: String::new(),
        id: String::new(),
        source_hash: String::new(),
        baseline_tests: Vec::new(),
        diagnostics: Vec::new(),
    };
    for line in lines.iter().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("toolchain") if fields.len() == 2 => problem.toolchain = unescape(fields[1])?,
            Some("id") if fields.len() == 2 => problem.id = fields[1].to_string(),
            Some("source") if fields.len() == 2 => problem.source_hash = fields[1].to_string(),
            Some("baseline-test") if fields.len() == 2 => {
                problem.baseline_tests.push(unescape(fields[1])?);
            }
            Some("diagnostic") if fields.len() == 7 => {
                problem.diagnostics.push(ProblemDiagnostic {
                    id: fields[1].to_string(),
                    code: fields[2].to_string(),
                    severity: fields[3].to_string(),
                    span_start: fields[4]
                        .parse()
                        .map_err(|_| "invalid span start".to_string())?,
                    span_end: fields[5]
                        .parse()
                        .map_err(|_| "invalid span end".to_string())?,
                    message: unescape(fields[6])?,
                    help: None,
                });
            }
            Some("help") if fields.len() == 3 => {
                let d = problem
                    .diagnostics
                    .iter_mut()
                    .find(|d| d.id == fields[1])
                    .ok_or_else(|| format!("help for unknown diagnostic `{}`", fields[1]))?;
                d.help = Some(unescape(fields[2])?);
            }
            _ => return Err(format!("invalid problem line `{line}`")),
        }
    }
    if problem.toolchain.is_empty() || problem.id.is_empty() || problem.source_hash.is_empty() {
        return Err("problem is missing required fields".to_string());
    }
    if problem_id(&problem) != problem.id {
        return Err("problem id mismatch".to_string());
    }
    Ok(problem)
}

pub fn write_problem(path: &Path, problem: &Problem) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    fs::write(path, serialize_problem(problem))
        .map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

pub fn read_problem(path: &Path) -> Result<Problem, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    parse_problem(&text)
}

pub fn remove_problem(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_file(path).map_err(|e| format!("cannot remove `{}`: {e}", path.display()))?;
    }
    Ok(())
}

pub fn proof_template(problem: &Problem) -> String {
    let mut out = String::new();
    out.push_str(PROOF_FORMAT);
    out.push('\n');
    out.push_str(&format!("toolchain\t{}\n", escape(&problem.toolchain)));
    out.push_str(&format!("problem\t{}\n", problem.id));
    out.push_str(&format!("source\t{}\n", problem.source_hash));
    out.push_str("\n# For each diagnostic: keep resolution fixed, write a short summary,\n");
    out.push_str("# and name at least one NEW passing regression test.\n");
    for d in &problem.diagnostics {
        out.push_str(&format!(
            "resolution\t{}\tfixed\t{}\n",
            d.id,
            escape(&format!("fixed {}", d.code))
        ));
        out.push_str(&format!("evidence\t{}\ttest\tTODO_new_test_name\n", d.id));
    }
    let body = out.trim_end().to_string();
    let seal = sha256_hex(body.as_bytes());
    format!("{body}\nseal\t{seal}\n")
}

pub fn serialize_proof(proof: &Proof) -> String {
    let mut lines = vec![
        PROOF_FORMAT.to_string(),
        format!("toolchain\t{}", escape(&proof.toolchain)),
        format!("problem\t{}", proof.problem),
        format!("source\t{}", proof.source),
    ];
    for r in &proof.resolutions {
        lines.push(format!(
            "resolution\t{}\t{}\t{}",
            r.id,
            r.status,
            escape(&r.summary)
        ));
        for t in &r.tests {
            lines.push(format!("evidence\t{}\ttest\t{}", r.id, escape(t)));
        }
    }
    let seal = seal_lines(&lines);
    lines.push(format!("seal\t{seal}"));
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn parse_proof(text: &str) -> Result<Proof, String> {
    let mut lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(|l| l.as_str()) != Some(PROOF_FORMAT) {
        return Err("not a fi proof file".to_string());
    }
    let seal_line = lines.pop().ok_or_else(|| "empty proof".to_string())?;
    let seal = seal_line
        .strip_prefix("seal\t")
        .ok_or_else(|| "proof is missing a seal".to_string())?;
    if !constant_time_eq(&seal_lines(&lines), seal) {
        return Err("proof seal mismatch".to_string());
    }
    let mut proof = Proof {
        toolchain: String::new(),
        problem: String::new(),
        source: String::new(),
        resolutions: Vec::new(),
    };
    for line in lines.iter().skip(1) {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("toolchain") if fields.len() == 2 => proof.toolchain = unescape(fields[1])?,
            Some("problem") if fields.len() == 2 => proof.problem = fields[1].to_string(),
            Some("source") if fields.len() == 2 => proof.source = fields[1].to_string(),
            Some("resolution") if fields.len() == 4 => {
                if proof.resolutions.iter().any(|r| r.id == fields[1]) {
                    return Err(format!("duplicate resolution `{}`", fields[1]));
                }
                proof.resolutions.push(Resolution {
                    id: fields[1].to_string(),
                    status: fields[2].to_string(),
                    summary: unescape(fields[3])?,
                    tests: Vec::new(),
                });
            }
            Some("evidence") if fields.len() == 4 && fields[2] == "test" => {
                let r = proof
                    .resolutions
                    .iter_mut()
                    .find(|r| r.id == fields[1])
                    .ok_or_else(|| format!("evidence for unknown resolution `{}`", fields[1]))?;
                r.tests.push(unescape(fields[3])?);
            }
            _ => return Err(format!("invalid proof line `{line}`")),
        }
    }
    if proof.toolchain.is_empty() || proof.problem.is_empty() || proof.source.is_empty() {
        return Err("proof is missing required fields".to_string());
    }
    Ok(proof)
}

pub fn read_proof(path: &Path) -> Result<(Proof, String), String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    let proof = parse_proof(&text)?;
    Ok((proof, text))
}

pub fn write_proof(path: &Path, proof: &Proof) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    fs::write(path, serialize_proof(proof))
        .map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

pub fn verify_proof(
    problem: &Problem,
    proof: &Proof,
    current_toolchain: &str,
    current_source_hash: &str,
    current_tests: &[String],
    passed_tests: &HashSet<String>,
) -> Vec<String> {
    let mut errors = Vec::new();
    if problem.diagnostics.is_empty() {
        errors.push("problem has no diagnostics".to_string());
    }
    if proof.toolchain != current_toolchain {
        errors.push(format!(
            "toolchain mismatch: proof `{}`, current `{current_toolchain}`",
            proof.toolchain
        ));
    }
    if proof.problem != problem.id {
        errors.push(format!(
            "problem mismatch: proof `{}`, expected `{}`",
            proof.problem, problem.id
        ));
    }
    if proof.source != current_source_hash {
        errors.push(format!(
            "source mismatch: proof `{}`, current `{current_source_hash}`",
            proof.source
        ));
    }
    let current = current_tests
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let baseline = problem
        .baseline_tests
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    for d in &problem.diagnostics {
        let matching = proof
            .resolutions
            .iter()
            .filter(|r| r.id == d.id)
            .collect::<Vec<_>>();
        if matching.is_empty() {
            errors.push(format!("missing resolution for `{}` ({})", d.id, d.code));
            continue;
        }
        for r in matching {
            if !seen.insert(r.id.as_str()) {
                errors.push(format!("duplicate resolution for `{}`", r.id));
            }
            if r.status != "fixed" {
                errors.push(format!("resolution `{}` must have status `fixed`", r.id));
            }
            if r.tests.is_empty() {
                errors.push(format!(
                    "resolution `{}` needs at least one regression test",
                    r.id
                ));
            }
            let mut has_new = false;
            for t in &r.tests {
                let known = current.contains(t.as_str());
                let passing = passed_tests.contains(t);
                let new = !baseline.contains(t.as_str());
                if !known {
                    errors.push(format!("resolution `{}` names unknown test `{t}`", r.id));
                } else if !passing {
                    errors.push(format!("resolution `{}` names failing test `{t}`", r.id));
                }
                if known && passing && new {
                    has_new = true;
                }
            }
            if !has_new {
                errors.push(format!(
                    "resolution `{}` must add at least one new regression test",
                    r.id
                ));
            }
        }
    }
    for r in &proof.resolutions {
        if !problem.diagnostics.iter().any(|d| d.id == r.id) {
            errors.push(format!("proof contains unknown diagnostic id `{}`", r.id));
        }
    }
    errors
}

pub fn approval_for(proof: &Proof, proof_text: &str, key: &str, key_id: &str) -> String {
    let mut lines = vec![
        APPROVAL_FORMAT.to_string(),
        format!("key_id\t{}", escape(key_id)),
        format!("toolchain\t{}", escape(&proof.toolchain)),
        format!("problem\t{}", proof.problem),
        format!("source\t{}", proof.source),
        format!("proof\t{}", sha256_hex(proof_text.as_bytes())),
    ];
    let mac = hmac_sha256_hex(key.as_bytes(), lines.join("\n").as_bytes());
    lines.push(format!("mac\t{mac}"));
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn write_approval(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

fn parse_approval(text: &str, key: &str) -> Result<Approval, String> {
    let mut lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(String::as_str) != Some(APPROVAL_FORMAT) {
        return Err("not a fi approval".to_string());
    }
    let mac_line = lines.pop().ok_or_else(|| "empty approval".to_string())?;
    let mac = mac_line
        .strip_prefix("mac\t")
        .ok_or_else(|| "approval is missing a mac".to_string())?;
    let expected = hmac_sha256_hex(key.as_bytes(), lines.join("\n").as_bytes());
    if !constant_time_eq(&expected, mac) {
        return Err("approval mac mismatch".to_string());
    }
    let mut a = Approval {
        key_id: String::new(),
        toolchain: String::new(),
        problem: String::new(),
        source: String::new(),
        proof: String::new(),
        mac: mac.to_string(),
    };
    for line in lines.iter().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("key_id") if fields.len() == 2 => a.key_id = unescape(fields[1])?,
            Some("toolchain") if fields.len() == 2 => a.toolchain = unescape(fields[1])?,
            Some("problem") if fields.len() == 2 => a.problem = fields[1].to_string(),
            Some("source") if fields.len() == 2 => a.source = fields[1].to_string(),
            Some("proof") if fields.len() == 2 => a.proof = fields[1].to_string(),
            _ => return Err(format!("invalid approval line `{line}`")),
        }
    }
    if a.key_id.is_empty()
        || a.toolchain.is_empty()
        || a.problem.is_empty()
        || a.source.is_empty()
        || a.proof.is_empty()
    {
        return Err("approval is missing required fields".to_string());
    }
    Ok(a)
}

pub fn verify_approval(
    approval_text: &str,
    proof: &Proof,
    proof_text: &str,
    key: &str,
    key_id: &str,
) -> Vec<(String, String)> {
    if key.len() < KEY_MIN_BYTES {
        return vec![(
            "E0706".to_string(),
            format!("{KEY_ENV} must be at least {KEY_MIN_BYTES} bytes"),
        )];
    }
    let approval = match parse_approval(approval_text, key) {
        Ok(a) => a,
        Err(e) => return vec![("E0706".to_string(), e)],
    };
    let mut errors = Vec::new();
    if approval.key_id != key_id {
        errors.push((
            "E0706".to_string(),
            format!(
                "approval key id `{}` does not match `{key_id}`",
                approval.key_id
            ),
        ));
    }
    if approval.toolchain != proof.toolchain {
        errors.push((
            "E0707".to_string(),
            format!(
                "approval toolchain `{}` does not match proof `{}`",
                approval.toolchain, proof.toolchain
            ),
        ));
    }
    if approval.problem != proof.problem {
        errors.push((
            "E0707".to_string(),
            format!(
                "approval problem `{}` does not match proof `{}`",
                approval.problem, proof.problem
            ),
        ));
    }
    if approval.source != proof.source {
        errors.push((
            "E0707".to_string(),
            format!(
                "approval source `{}` does not match proof `{}`",
                approval.source, proof.source
            ),
        ));
    }
    let proof_hash = sha256_hex(proof_text.as_bytes());
    if approval.proof != proof_hash {
        errors.push((
            "E0707".to_string(),
            format!(
                "approval proof `{}` does not match `{proof_hash}`",
                approval.proof
            ),
        ));
    }
    errors
}

pub fn json_escape(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_array(values: &[String]) -> String {
    let items = values
        .iter()
        .map(|v| format!("\"{}\"", json_escape(v)))
        .collect::<Vec<_>>();
    format!("[{}]", items.join(","))
}

fn json_nullable_string(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_string(), |v| format!("\"{}\"", json_escape(v)))
}

pub fn error_json(code: &str, message: &str) -> String {
    format!(
        "{{\"status\":\"error\",\"code\":\"{}\",\"message\":\"{}\"}}",
        json_escape(code),
        json_escape(message)
    )
}

pub fn errors_json(errors: &[(String, String)]) -> String {
    let items = errors
        .iter()
        .map(|(code, msg)| {
            format!(
                "{{\"code\":\"{}\",\"message\":\"{}\"}}",
                json_escape(code),
                json_escape(msg)
            )
        })
        .collect::<Vec<_>>();
    format!("{{\"status\":\"failed\",\"errors\":[{}]}}", items.join(","))
}

pub fn passed_json(source_hash: &str, tests: &[String], problem: Option<&str>) -> String {
    format!(
        "{{\"status\":\"passed\",\"source\":\"{}\",\"problem\":{},\"tests\":{}}}",
        json_escape(source_hash),
        json_nullable_string(problem),
        json_array(tests)
    )
}

pub fn problem_json(problem: &Problem, path: &Path) -> String {
    let diagnostics = problem
        .diagnostics
        .iter()
        .map(|d| {
            format!(
                "{{\"id\":\"{}\",\"code\":\"{}\",\"severity\":\"{}\",\"span\":{{\"start\":{},\"end\":{}}},\"message\":\"{}\",\"help\":{}}}",
                json_escape(&d.id),
                json_escape(&d.code),
                json_escape(&d.severity),
                d.span_start,
                d.span_end,
                json_escape(&d.message),
                json_nullable_string(d.help.as_deref())
            )
        })
        .collect::<Vec<_>>();
    format!(
        "{{\"status\":\"problem\",\"toolchain\":\"{}\",\"problem_id\":\"{}\",\"problem_path\":\"{}\",\"source\":\"{}\",\"baseline_tests\":{},\"diagnostics\":[{}]}}",
        json_escape(&problem.toolchain),
        json_escape(&problem.id),
        json_escape(&path.display().to_string()),
        json_escape(&problem.source_hash),
        json_array(&problem.baseline_tests),
        diagnostics.join(",")
    )
}
