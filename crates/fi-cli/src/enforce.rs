use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use fi_diagnostics::{hash_bytes, hmac_sha256_hex, sha256_hex, DiagnosticBag};
use fi_syntax::{Block, Expr, Program, Stmt};

pub const PROBLEM_FORMAT: &str = "fi-problem-v1";
pub const PROOF_FORMAT: &str = "fi-proof-v1";
pub const APPROVAL_FORMAT: &str = "fi-approval-v1";
pub const AUDIT_FORMAT: &str = "fi-audit-v1";
pub const ENFORCE_DIR: &str = ".fi/enforce";
pub const KEY_ENV: &str = "FI_ENFORCE_KEY";
pub const KEY_ID_ENV: &str = "FI_ENFORCE_KEY_ID";
pub const PREV_KEYS_ENV: &str = "FI_ENFORCE_PREV_KEYS";
pub const DEFAULT_KEY_ID: &str = "default";
pub const KEY_MIN_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub toolchain: String,
    pub id: String,
    pub source_hash: String,
    pub baseline_tests: Vec<String>,
    pub baseline_test_hashes: Vec<(String, String)>,
    pub baseline_body_hashes: Vec<(String, String)>,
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

pub fn hash_source(source: &str) -> String {
    sha256_hex(source.as_bytes())
}

pub fn test_hashes(source: &str, program: &Program) -> Vec<(String, String)> {
    program
        .tests
        .iter()
        .map(|t| {
            let text = source.get(t.span.start..t.span.end).unwrap_or("");
            (t.name.clone(), sha256_hex(text.as_bytes()))
        })
        .collect()
}

pub fn test_body_hashes(source: &str, program: &Program) -> Vec<(String, String)> {
    program
        .tests
        .iter()
        .map(|t| {
            let text = source.get(t.body.span.start..t.body.span.end).unwrap_or("");
            (t.name.clone(), sha256_hex(text.as_bytes()))
        })
        .collect()
}

pub fn suite_hash(test_hashes: &[(String, String)]) -> String {
    let mut entries = test_hashes
        .iter()
        .map(|(name, hash)| format!("{}\t{}", escape(name), hash))
        .collect::<Vec<_>>();
    entries.sort();
    sha256_hex(entries.join("\n").as_bytes())
}

pub fn test_assertions(program: &Program) -> Vec<(String, bool)> {
    program
        .tests
        .iter()
        .map(|t| (t.name.clone(), block_has_assert(&t.body)))
        .collect()
}

fn block_has_assert(block: &Block) -> bool {
    block.stmts.iter().any(stmt_has_assert) || block.tail.as_deref().is_some_and(expr_has_assert)
}

fn stmt_has_assert(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Assert { .. } => true,
        Stmt::While { body, .. } => block_has_assert(body),
        Stmt::Let { value, .. }
        | Stmt::Assign { value, .. }
        | Stmt::Expr { value, .. }
        | Stmt::Return { value, .. } => expr_has_assert(value),
        Stmt::Check { .. } => false,
    }
}

fn expr_has_assert(expr: &Expr) -> bool {
    match expr {
        Expr::If {
            then_branch,
            else_branch,
            ..
        } => block_has_assert(then_branch) || else_branch.as_ref().is_some_and(block_has_assert),
        Expr::Block(block) => block_has_assert(block),
        Expr::Agent { body, .. } | Expr::Chain { body, .. } => block_has_assert(body),
        Expr::Unary { expr, .. } => expr_has_assert(expr),
        Expr::Binary { lhs, rhs, .. } => expr_has_assert(lhs) || expr_has_assert(rhs),
        Expr::Call { callee, args, .. } => {
            expr_has_assert(callee) || args.iter().any(expr_has_assert)
        }
        Expr::Tensor(items, _) => items.iter().any(expr_has_assert),
        Expr::FieldAccess { value, .. } => expr_has_assert(value),
        Expr::Index { value, index, .. } => expr_has_assert(value) || expr_has_assert(index),
        Expr::Slice {
            value, start, end, ..
        } => expr_has_assert(value) || expr_has_assert(start) || expr_has_assert(end),
        Expr::RecordLiteral { fields, .. } => {
            fields.iter().any(|(_, value)| expr_has_assert(value))
        }
        Expr::Int(..)
        | Expr::Float(..)
        | Expr::Bool(..)
        | Expr::Str(..)
        | Expr::Bytes(..)
        | Expr::Unit(..)
        | Expr::Var(..) => false,
    }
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

pub fn audit_path(source_path: &str) -> PathBuf {
    stem_path(source_path, ".history")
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
    let baseline_test_hashes = program.map(|p| test_hashes(source, p)).unwrap_or_default();
    let baseline_body_hashes = program
        .map(|p| test_body_hashes(source, p))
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
        baseline_test_hashes,
        baseline_body_hashes,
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
    for (name, hash) in &problem.baseline_test_hashes {
        key.push_str("test-hash\t");
        key.push_str(name);
        key.push('\t');
        key.push_str(hash);
        key.push('\n');
    }
    for (name, hash) in &problem.baseline_body_hashes {
        key.push_str("test-body-hash\t");
        key.push_str(name);
        key.push('\t');
        key.push_str(hash);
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
    let filtered = lines
        .iter()
        .filter(|l| !l.starts_with('#'))
        .cloned()
        .collect::<Vec<_>>();
    sha256_hex(filtered.join("\n").as_bytes())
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
    for (name, hash) in &problem.baseline_test_hashes {
        lines.push(format!("baseline-hash\t{}\t{}", escape(name), hash));
    }
    for (name, hash) in &problem.baseline_body_hashes {
        lines.push(format!("baseline-body-hash\t{}\t{}", escape(name), hash));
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
        baseline_test_hashes: Vec::new(),
        baseline_body_hashes: Vec::new(),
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
            Some("baseline-hash") if fields.len() == 3 => {
                problem
                    .baseline_test_hashes
                    .push((unescape(fields[1])?, fields[2].to_string()));
            }
            Some("baseline-body-hash") if fields.len() == 3 => {
                problem
                    .baseline_body_hashes
                    .push((unescape(fields[1])?, fields[2].to_string()));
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
    let lines = body.lines().map(str::to_string).collect::<Vec<_>>();
    let seal = seal_lines(&lines);
    format!("{body}\nseal\t{seal}\n")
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

#[allow(clippy::too_many_arguments)]
pub fn verify_proof(
    problem: &Problem,
    proof: &Proof,
    current_toolchain: &str,
    current_source_hash: &str,
    current_tests: &[String],
    passed_tests: &HashSet<String>,
    current_test_hashes: &[(String, String)],
    current_body_hashes: &[(String, String)],
    current_test_assertions: &[(String, bool)],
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
    let current_hashes = current_test_hashes
        .iter()
        .map(|(name, hash)| (name.as_str(), hash.as_str()))
        .collect::<HashMap<_, _>>();
    let current_body_hashes = current_body_hashes
        .iter()
        .map(|(name, hash)| (name.as_str(), hash.as_str()))
        .collect::<HashMap<_, _>>();
    let current_assertions = current_test_assertions
        .iter()
        .map(|(name, has_assert)| (name.as_str(), *has_assert))
        .collect::<HashMap<_, _>>();
    for (name, hash) in &problem.baseline_test_hashes {
        match current_hashes.get(name.as_str()) {
            None => errors.push(format!("baseline test `{name}` was removed")),
            Some(current_hash) if *current_hash != hash.as_str() => {
                errors.push(format!("baseline test `{name}` was modified"));
            }
            _ => {}
        }
    }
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
                    if !current_assertions.get(t.as_str()).copied().unwrap_or(false) {
                        errors.push(format!(
                            "resolution `{}` evidence test `{t}` has no assert statement",
                            r.id
                        ));
                    }
                    if let Some(body_hash) = current_body_hashes.get(t.as_str()) {
                        for (base_name, base_hash) in &problem.baseline_body_hashes {
                            if base_hash == *body_hash {
                                errors.push(format!(
                                    "resolution `{}` evidence test `{t}` copies baseline test `{base_name}`",
                                    r.id
                                ));
                                break;
                            }
                        }
                    }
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub key_id: String,
    pub toolchain: String,
    pub problem: String,
    pub source: String,
    pub proof_hash: String,
    pub suite: String,
    pub mac: String,
}

pub fn approval_for(
    proof: &Proof,
    proof_text: &str,
    suite: &str,
    key: &str,
    key_id: &str,
) -> String {
    let mut lines = vec![
        APPROVAL_FORMAT.to_string(),
        format!("key_id\t{}", escape(key_id)),
        format!("toolchain\t{}", escape(&proof.toolchain)),
        format!("problem\t{}", proof.problem),
        format!("source\t{}", proof.source),
        format!("proof\t{}", sha256_hex(proof_text.as_bytes())),
        format!("suite\t{}", escape(suite)),
    ];
    let mac = hmac_sha256_hex(key.as_bytes(), lines.join("\n").as_bytes());
    lines.push(format!("mac\t{mac}"));
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn parse_approval(text: &str) -> Result<Approval, String> {
    let lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(|l| l.as_str()) != Some(APPROVAL_FORMAT) {
        return Err("not a fi approval file".to_string());
    }
    let mut key_id = String::new();
    let mut toolchain = String::new();
    let mut problem = String::new();
    let mut source = String::new();
    let mut proof_hash = String::new();
    let mut suite = String::new();
    let mut mac = String::new();
    for line in lines.iter().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("key_id") if fields.len() == 2 => key_id = unescape(fields[1])?,
            Some("toolchain") if fields.len() == 2 => toolchain = unescape(fields[1])?,
            Some("problem") if fields.len() == 2 => problem = fields[1].to_string(),
            Some("source") if fields.len() == 2 => source = fields[1].to_string(),
            Some("proof") if fields.len() == 2 => proof_hash = fields[1].to_string(),
            Some("suite") if fields.len() == 2 => suite = unescape(fields[1])?,
            Some("mac") if fields.len() == 2 => mac = fields[1].to_string(),
            _ => return Err(format!("invalid approval line `{line}`")),
        }
    }
    if [
        key_id.as_str(),
        toolchain.as_str(),
        problem.as_str(),
        source.as_str(),
        proof_hash.as_str(),
        mac.as_str(),
    ]
    .iter()
    .any(|v| v.is_empty())
    {
        return Err("approval is missing required fields".to_string());
    }
    Ok(Approval {
        key_id,
        toolchain,
        problem,
        source,
        proof_hash,
        suite,
        mac,
    })
}

pub fn verify_approval(
    approval: &Approval,
    proof: &Proof,
    proof_text: &str,
    current_suite: &str,
    key: Option<&str>,
    previous_keys: &[String],
) -> Result<(), String> {
    if approval.toolchain != proof.toolchain
        || approval.problem != proof.problem
        || approval.source != proof.source
    {
        return Err("approval does not match proof".to_string());
    }
    let expected_hash = sha256_hex(proof_text.as_bytes());
    if !constant_time_eq(&approval.proof_hash, &expected_hash) {
        return Err("approval proof hash mismatch".to_string());
    }
    if let Some(key) = key {
        if !constant_time_eq(&approval.suite, current_suite) {
            return Err("approval suite mismatch".to_string());
        }
        let mut mac_ok = false;
        for candidate in std::iter::once(key).chain(previous_keys.iter().map(String::as_str)) {
            let expected = approval_for(
                proof,
                proof_text,
                current_suite,
                candidate,
                &approval.key_id,
            );
            let expected = parse_approval(&expected)?;
            if constant_time_eq(&approval.mac, &expected.mac) {
                mac_ok = true;
                break;
            }
        }
        if !mac_ok {
            return Err("approval MAC mismatch".to_string());
        }
    } else if !approval.suite.is_empty() && !constant_time_eq(&approval.suite, current_suite) {
        return Err("approval suite mismatch".to_string());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub seq: u64,
    pub event: String,
    pub problem: String,
    pub source: String,
    pub suite: String,
    pub prev: String,
    pub hash: String,
}

pub fn audit_hash(
    seq: u64,
    event: &str,
    problem: &str,
    source: &str,
    suite: &str,
    prev: &str,
) -> String {
    sha256_hex(format!("{seq}\t{event}\t{problem}\t{source}\t{suite}\t{prev}").as_bytes())
}

pub fn read_audit(path: &Path) -> Result<Vec<AuditEntry>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    let mut lines = text.lines();
    if lines.next() != Some(AUDIT_FORMAT) {
        return Err("not a fi audit ledger".to_string());
    }
    let mut entries: Vec<AuditEntry> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 7 {
            return Err(format!(
                "invalid audit entry at entry {}",
                entries.len() + 1
            ));
        }
        let seq = fields[0]
            .parse::<u64>()
            .map_err(|_| format!("invalid audit sequence at entry {}", entries.len() + 1))?;
        let entry = AuditEntry {
            seq,
            event: fields[1].to_string(),
            problem: fields[2].to_string(),
            source: fields[3].to_string(),
            suite: fields[4].to_string(),
            prev: fields[5].to_string(),
            hash: fields[6].to_string(),
        };
        let expected_seq = entries.len() as u64 + 1;
        let expected_prev = entries
            .last()
            .map(|e| e.hash.clone())
            .unwrap_or_else(|| "0".repeat(64));
        if entry.seq != expected_seq || entry.prev != expected_prev {
            return Err(format!(
                "audit ledger chain mismatch at entry {expected_seq}"
            ));
        }
        let expected_hash = audit_hash(
            entry.seq,
            &entry.event,
            &entry.problem,
            &entry.source,
            &entry.suite,
            &entry.prev,
        );
        if !constant_time_eq(&entry.hash, &expected_hash) {
            return Err(format!(
                "audit ledger chain mismatch at entry {expected_seq}"
            ));
        }
        entries.push(entry);
    }
    Ok(entries)
}

pub fn append_audit(
    path: &Path,
    event: &str,
    problem: &str,
    source: &str,
    suite: &str,
) -> Result<(), String> {
    if event.is_empty()
        || event.contains(['\t', '\n', '\r'])
        || problem.contains(['\t', '\n', '\r'])
        || source.contains(['\t', '\n', '\r'])
        || suite.contains(['\t', '\n', '\r'])
    {
        return Err("audit entry contains an invalid character".to_string());
    }
    let entries = read_audit(path)?;
    let (seq, prev) = entries
        .last()
        .map(|e| (e.seq + 1, e.hash.clone()))
        .unwrap_or_else(|| (1, "0".repeat(64)));
    let hash = audit_hash(seq, event, problem, source, suite, &prev);
    let line = format!("{seq}\t{event}\t{problem}\t{source}\t{suite}\t{prev}\t{hash}\n");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    let needs_header = fs::metadata(path).map(|m| m.len() == 0).unwrap_or(true);
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    use std::io::Write;
    if needs_header {
        writeln!(file, "{AUDIT_FORMAT}")
            .map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    }
    write!(file, "{line}").map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    Ok(())
}

pub fn write_approval(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

pub fn read_approval(path: &Path) -> Result<Approval, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    parse_approval(&text)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze_source;

    fn bad_problem() -> Problem {
        let source =
            "test \"old\" { @@assert 1 == 1, \"ok\"; }\nfn main() -> int { \"not an int\" }";
        let (program, diagnostics) = analyze_source(source);
        assert!(program.is_some());
        assert!(!diagnostics.is_empty());
        problem_from(source, program.as_ref(), &diagnostics)
    }

    fn proof_for(problem: &Problem, source: &str) -> Proof {
        Proof {
            toolchain: problem.toolchain.clone(),
            problem: problem.id.clone(),
            source: hash_source(source),
            resolutions: problem
                .diagnostics
                .iter()
                .map(|d| Resolution {
                    id: d.id.clone(),
                    status: "fixed".to_string(),
                    summary: "fixed".to_string(),
                    tests: vec!["regression".to_string()],
                })
                .collect(),
        }
    }

    fn verify(source: &str, problem: &Problem) -> Vec<String> {
        let (program, diagnostics) = analyze_source(source);
        assert!(!diagnostics.has_errors());
        let program = program.unwrap();
        let tests = program
            .tests
            .iter()
            .map(|t| t.name.clone())
            .collect::<Vec<_>>();
        let hashes = test_hashes(source, &program);
        let body_hashes = test_body_hashes(source, &program);
        let assertions = test_assertions(&program);
        let passed = tests.iter().cloned().collect::<HashSet<_>>();
        let proof = proof_for(problem, source);
        verify_proof(
            problem,
            &proof,
            &problem.toolchain,
            &hash_source(source),
            &tests,
            &passed,
            &hashes,
            &body_hashes,
            &assertions,
        )
    }

    #[test]
    fn baseline_test_hashes_round_trip() {
        let problem = bad_problem();
        assert_eq!(problem.baseline_test_hashes.len(), 1);
        assert_eq!(problem.baseline_test_hashes[0].0, "old");
        assert_eq!(problem.baseline_body_hashes.len(), 1);
        assert_eq!(problem.baseline_body_hashes[0].0, "old");
        let text = serialize_problem(&problem);
        assert!(text.contains("baseline-hash\told\t"));
        assert!(text.contains("baseline-body-hash\told\t"));
        let parsed = parse_problem(&text).unwrap();
        assert_eq!(parsed, problem);
    }

    #[test]
    fn verify_rejects_modified_or_removed_baseline_test() {
        let problem = bad_problem();
        let repaired = "test \"old\" { @@assert 1 == 1, \"ok\"; }\ntest \"regression\" { @@assert 2 + 2 == 4, \"ok\"; }\nfn main() -> int { 1 }";
        let errors = verify(repaired, &problem);
        assert!(errors.is_empty(), "{errors:?}");

        let modified = "test \"old\" { @@assert 2 == 2, \"ok\"; }\ntest \"regression\" { @@assert 2 + 2 == 4, \"ok\"; }\nfn main() -> int { 1 }";
        let errors = verify(modified, &problem);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("baseline test `old` was modified")),
            "{errors:?}"
        );

        let removed = "test \"regression\" { @@assert 1 == 1, \"ok\"; }\nfn main() -> int { 1 }";
        let errors = verify(removed, &problem);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("baseline test `old` was removed")),
            "{errors:?}"
        );
    }

    #[test]
    fn verify_rejects_regression_evidence_without_assert() {
        let problem = bad_problem();
        let check_only = "test \"old\" { @@assert 1 == 1, \"ok\"; }\ntest \"regression\" { check 1 == 1, \"ok\"; }\nfn main() -> int { 1 }";
        let errors = verify(check_only, &problem);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("evidence test `regression` has no assert statement")),
            "{errors:?}"
        );

        let assert_inside = "test \"old\" { @@assert 1 == 1, \"ok\"; }\ntest \"regression\" { if 1 == 1 { @@assert 1 == 1, \"ok\"; } }\nfn main() -> int { 1 }";
        let errors = verify(assert_inside, &problem);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn verify_rejects_regression_evidence_copying_baseline() {
        let problem = bad_problem();
        let copied = "test \"old\" { @@assert 1 == 1, \"ok\"; }\ntest \"regression\" { @@assert 1 == 1, \"ok\"; }\nfn main() -> int { 1 }";
        let errors = verify(copied, &problem);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("evidence test `regression` copies baseline test `old`")),
            "{errors:?}"
        );
    }

    #[test]
    fn approval_binds_test_suite() {
        let problem = bad_problem();
        let source = "test \"old\" { @@assert 1 == 1, \"ok\"; }\ntest \"regression\" { @@assert 2 + 2 == 4, \"ok\"; }\nfn main() -> int { 1 }";
        let (program, diagnostics) = analyze_source(source);
        assert!(!diagnostics.has_errors());
        let hashes = test_hashes(source, &program.unwrap());
        let suite = suite_hash(&hashes);
        let proof = proof_for(&problem, source);
        let proof_text = "fi-proof-v1\n";
        let key = "ci-test-key-0123456789abcdef";
        let approval_text = approval_for(&proof, proof_text, &suite, key, "ci");
        let approval = parse_approval(&approval_text).unwrap();
        assert_eq!(approval.suite, suite);
        assert!(verify_approval(&approval, &proof, proof_text, &suite, Some(key), &[]).is_ok());

        let changed = suite_hash(&[("old".to_string(), "00".to_string())]);
        let error =
            verify_approval(&approval, &proof, proof_text, &changed, Some(key), &[]).unwrap_err();
        assert!(error.contains("suite mismatch"), "{error}");
        let error =
            verify_approval(&approval, &proof, proof_text, &changed, None, &[]).unwrap_err();
        assert!(error.contains("suite mismatch"), "{error}");
    }

    #[test]
    fn approval_accepts_previous_key() {
        let problem = bad_problem();
        let source = "test \"old\" { @@assert 1 == 1, \"ok\"; }\ntest \"regression\" { @@assert 2 + 2 == 4, \"ok\"; }\nfn main() -> int { 1 }";
        let (program, diagnostics) = analyze_source(source);
        assert!(!diagnostics.has_errors());
        let hashes = test_hashes(source, &program.unwrap());
        let suite = suite_hash(&hashes);
        let proof = proof_for(&problem, source);
        let proof_text = "fi-proof-v1\n";
        let old_key = "old-ci-key-0123456789abcdef";
        let new_key = "new-ci-key-0123456789abcdef";
        let approval_text = approval_for(&proof, proof_text, &suite, old_key, "ci");
        let approval = parse_approval(&approval_text).unwrap();
        let error =
            verify_approval(&approval, &proof, proof_text, &suite, Some(new_key), &[]).unwrap_err();
        assert!(error.contains("MAC mismatch"), "{error}");
        assert!(verify_approval(
            &approval,
            &proof,
            proof_text,
            &suite,
            Some(new_key),
            &[old_key.to_string()]
        )
        .is_ok());
    }

    #[test]
    fn audit_ledger_is_hash_chained() {
        let dir = std::env::temp_dir().join(format!("fi-audit-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("sample.history");
        append_audit(&path, "problem", "abc", "111", "-").unwrap();
        append_audit(&path, "verified", "abc", "222", "333").unwrap();
        let entries = read_audit(&path).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].seq, 1);
        assert_eq!(entries[1].prev, entries[0].hash);
        let text = fs::read_to_string(&path).unwrap();
        let tampered = text.replacen("\tverified\t", "\trejected\t", 1);
        fs::write(&path, tampered).unwrap();
        let error = read_audit(&path).unwrap_err();
        assert!(error.contains("audit ledger"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn suite_hash_ignores_order_but_not_content() {
        let a = vec![
            ("a".to_string(), "11".to_string()),
            ("b".to_string(), "22".to_string()),
        ];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(suite_hash(&a), suite_hash(&b));
        let c = vec![
            ("a".to_string(), "11".to_string()),
            ("b".to_string(), "33".to_string()),
        ];
        assert_ne!(suite_hash(&a), suite_hash(&c));
    }
}
