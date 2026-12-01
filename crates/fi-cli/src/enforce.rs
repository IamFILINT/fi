use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use fi_diagnostics::{hash_bytes, hmac_sha256_hex, sha256_hex, DiagnosticBag};
use fi_syntax::Program;

pub const CHALLENGE_FORMAT: &str = "fi-enforce-v2";
pub const RECEIPT_FORMAT: &str = "fi-receipt-v2";
pub const ENFORCE_DIR: &str = ".fi/enforce";
pub const ATTEST_FORMAT: &str = "fi-attest-v1";
pub const CHALLENGE_MAC_FORMAT: &str = "fi-challenge-mac-v1";
pub const RECEIPT_MAC_FORMAT: &str = "fi-receipt-mac-v1";
pub const KEY_ENV: &str = "FI_ENFORCE_KEY";
pub const KEY_ID_ENV: &str = "FI_ENFORCE_KEY_ID";
pub const DEFAULT_KEY_ID: &str = "default";
pub const KEY_MIN_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub toolchain: String,
    pub id: String,
    pub source_hash: String,
    pub baseline_tests: Vec<String>,
    pub diagnostics: Vec<ChallengeDiagnostic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChallengeDiagnostic {
    pub id: String,
    pub code: String,
    pub severity: String,
    pub span_start: usize,
    pub span_end: usize,
    pub message: String,
    pub help: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub toolchain: String,
    pub challenge: String,
    pub source: String,
    pub resolutions: Vec<Resolution>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attestation {
    pub key_id: String,
    pub toolchain: String,
    pub challenge: String,
    pub source: String,
    pub receipt: String,
    pub mac: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub id: String,
    pub status: String,
    pub verifier: String,
    pub summary: String,
    pub tests: Vec<String>,
}

pub fn hash_source(source: &str) -> String {
    sha256_hex(source.as_bytes())
}

pub fn challenge_path(source_path: &str) -> PathBuf {
    let source = Path::new(source_path);
    let parent = source.parent().unwrap_or_else(|| Path::new(""));
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("fi");
    if parent.as_os_str().is_empty() {
        PathBuf::from(ENFORCE_DIR).join(format!("{stem}.challenge"))
    } else {
        parent.join(ENFORCE_DIR).join(format!("{stem}.challenge"))
    }
}

pub fn challenge_from(
    source: &str,
    program: Option<&Program>,
    diagnostics: &DiagnosticBag,
) -> Challenge {
    let toolchain = fi_diagnostics::toolchain_fingerprint();
    let source_hash = hash_source(source);
    let baseline_tests = program
        .map(|program| {
            program
                .tests
                .iter()
                .map(|test| test.name.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let challenge_diagnostics = diagnostics
        .diagnostics()
        .iter()
        .enumerate()
        .map(|(index, diagnostic)| {
            let id = format!(
                "D{:04}-{:016x}",
                index + 1,
                hash_bytes(
                    format!("{}:{}:{}", diagnostic.code, diagnostic.message, index).as_bytes()
                )
            );
            let (span_start, span_end) = diagnostic
                .labels
                .first()
                .map_or((0, 0), |label| (label.span.start, label.span.end));
            ChallengeDiagnostic {
                id,
                code: diagnostic.code.to_string(),
                severity: diagnostic.severity.to_string(),
                span_start,
                span_end,
                message: diagnostic.message.clone(),
                help: diagnostic.help.clone(),
            }
        })
        .collect::<Vec<_>>();
    let mut challenge = Challenge {
        toolchain,
        id: String::new(),
        source_hash,
        baseline_tests,
        diagnostics: challenge_diagnostics,
    };
    challenge.id = challenge_id(&challenge);
    challenge
}

fn challenge_id(challenge: &Challenge) -> String {
    let mut key = String::new();
    key.push_str(&challenge.toolchain);
    key.push('\n');
    key.push_str(&challenge.source_hash);
    key.push('\n');
    for test in &challenge.baseline_tests {
        key.push_str("test\t");
        key.push_str(test);
        key.push('\n');
    }
    for diagnostic in &challenge.diagnostics {
        key.push_str("diagnostic\t");
        key.push_str(&diagnostic.id);
        key.push('\t');
        key.push_str(&diagnostic.code);
        key.push('\t');
        key.push_str(&diagnostic.severity);
        key.push('\t');
        key.push_str(&diagnostic.span_start.to_string());
        key.push('\t');
        key.push_str(&diagnostic.span_end.to_string());
        key.push('\t');
        key.push_str(&diagnostic.message);
        key.push('\t');
        key.push_str(diagnostic.help.as_deref().unwrap_or(""));
        key.push('\n');
    }
    format!("{:016x}", hash_bytes(key.as_bytes()))
}

fn serialize_challenge(challenge: &Challenge) -> String {
    let mut lines = vec![
        CHALLENGE_FORMAT.to_string(),
        format!("toolchain\t{}", escape(&challenge.toolchain)),
        format!("id\t{}", challenge.id),
        format!("source\t{}", challenge.source_hash),
    ];
    for test in &challenge.baseline_tests {
        lines.push(format!("baseline-test\t{}", escape(test)));
    }
    for diagnostic in &challenge.diagnostics {
        lines.push(format!(
            "diagnostic\t{}\t{}\t{}\t{}\t{}\t{}",
            diagnostic.id,
            diagnostic.code,
            diagnostic.severity,
            diagnostic.span_start,
            diagnostic.span_end,
            escape(&diagnostic.message)
        ));
        if let Some(help) = &diagnostic.help {
            lines.push(format!("help\t{}\t{}", diagnostic.id, escape(help)));
        }
    }
    let seal = seal_lines(&lines);
    lines.push(format!("seal\t{seal}"));
    let mut output = lines.join("\n");
    output.push('\n');
    output
}

fn parse_challenge(text: &str) -> Result<Challenge, String> {
    let mut lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(|line| line.as_str()) != Some(CHALLENGE_FORMAT) {
        return Err("not a fi-enforce challenge".to_string());
    }
    let seal_line = lines.pop().ok_or_else(|| "empty challenge".to_string())?;
    let seal = seal_line
        .strip_prefix("seal\t")
        .ok_or_else(|| "challenge is missing a seal".to_string())?;
    if !constant_time_eq(&seal_lines(&lines), seal) {
        return Err("challenge seal mismatch".to_string());
    }
    let mut challenge = Challenge {
        toolchain: String::new(),
        id: String::new(),
        source_hash: String::new(),
        baseline_tests: Vec::new(),
        diagnostics: Vec::new(),
    };
    for line in lines.iter().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("toolchain") if fields.len() == 2 => {
                challenge.toolchain = unescape(fields[1])?;
            }
            Some("id") if fields.len() == 2 => challenge.id = fields[1].to_string(),
            Some("source") if fields.len() == 2 => challenge.source_hash = fields[1].to_string(),
            Some("baseline-test") if fields.len() == 2 => {
                challenge.baseline_tests.push(unescape(fields[1])?);
            }
            Some("diagnostic") if fields.len() == 7 => {
                let span_start = fields[4]
                    .parse::<usize>()
                    .map_err(|_| format!("invalid span start `{}`", fields[4]))?;
                let span_end = fields[5]
                    .parse::<usize>()
                    .map_err(|_| format!("invalid span end `{}`", fields[5]))?;
                challenge.diagnostics.push(ChallengeDiagnostic {
                    id: fields[1].to_string(),
                    code: fields[2].to_string(),
                    severity: fields[3].to_string(),
                    span_start,
                    span_end,
                    message: unescape(fields[6])?,
                    help: None,
                });
            }
            Some("help") if fields.len() == 3 => {
                let diagnostic = challenge
                    .diagnostics
                    .iter_mut()
                    .find(|diagnostic| diagnostic.id == fields[1])
                    .ok_or_else(|| format!("help for unknown diagnostic `{}`", fields[1]))?;
                diagnostic.help = Some(unescape(fields[2])?);
            }
            _ => return Err(format!("invalid challenge line `{line}`")),
        }
    }
    if challenge.toolchain.is_empty() || challenge.id.is_empty() {
        return Err("challenge is missing required fields".to_string());
    }
    if challenge_id(&challenge) != challenge.id {
        return Err("challenge id mismatch".to_string());
    }
    Ok(challenge)
}

pub fn write_challenge(path: &Path, challenge: &Challenge) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create `{}`: {error}", parent.display()))?;
    }
    fs::write(path, serialize_challenge(challenge))
        .map_err(|error| format!("cannot write `{}`: {error}", path.display()))
}

pub fn challenge_mac_path(path: &Path) -> PathBuf {
    let mut mac_path = path.as_os_str().to_os_string();
    mac_path.push(".mac");
    PathBuf::from(mac_path)
}

pub fn sign_challenge(path: &Path, key: &str, key_id: &str) -> Result<(), String> {
    let challenge =
        fs::read(path).map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    let mac = hmac_sha256_hex(key.as_bytes(), &challenge);
    let text = format!("{CHALLENGE_MAC_FORMAT}\nmac\t{mac}\nkey_id\t{key_id}\n");
    let mac_path = challenge_mac_path(path);
    fs::write(&mac_path, text)
        .map_err(|error| format!("cannot write `{}`: {error}", mac_path.display()))
}

pub fn verify_challenge_mac(path: &Path, key: &str, key_id: &str) -> Result<(), String> {
    let challenge =
        fs::read(path).map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    let mac_path = challenge_mac_path(path);
    let text = fs::read_to_string(&mac_path)
        .map_err(|error| format!("cannot read `{}`: {error}", mac_path.display()))?;
    let mut lines = text.lines();
    if lines.next() != Some(CHALLENGE_MAC_FORMAT) {
        return Err("not a fi-challenge-mac".to_string());
    }
    let mac = lines
        .next()
        .and_then(|line| line.strip_prefix("mac\t"))
        .ok_or_else(|| "challenge mac is missing".to_string())?;
    let mac_key_id = lines
        .next()
        .and_then(|line| line.strip_prefix("key_id\t"))
        .ok_or_else(|| "challenge mac is missing a key id".to_string())?;
    if lines.next().is_some() {
        return Err("invalid challenge mac".to_string());
    }
    let expected = hmac_sha256_hex(key.as_bytes(), &challenge);
    if !constant_time_eq(&expected, mac) {
        return Err("challenge mac mismatch".to_string());
    }
    if !constant_time_eq(key_id, mac_key_id) {
        return Err("challenge mac key id mismatch".to_string());
    }
    Ok(())
}

pub fn remove_challenge(path: &Path) -> Result<(), String> {
    fs::remove_file(path)
        .map_err(|error| format!("cannot remove `{}`: {error}", path.display()))?;
    let mac_path = challenge_mac_path(path);
    if mac_path.exists() {
        fs::remove_file(&mac_path)
            .map_err(|error| format!("cannot remove `{}`: {error}", mac_path.display()))?;
    }
    Ok(())
}

pub fn receipt_mac_path(path: &Path) -> PathBuf {
    let mut mac_path = path.as_os_str().to_os_string();
    mac_path.push(".mac");
    PathBuf::from(mac_path)
}

pub fn sign_receipt(path: &Path, key: &str, key_id: &str) -> Result<(), String> {
    let receipt =
        fs::read(path).map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    let mac = hmac_sha256_hex(key.as_bytes(), &receipt);
    let text = format!("{RECEIPT_MAC_FORMAT}\nmac\t{mac}\nkey_id\t{key_id}\n");
    let mac_path = receipt_mac_path(path);
    fs::write(&mac_path, text)
        .map_err(|_| format!("cannot write `{}`: {}", path.display(), mac_path.display()))
}

pub fn verify_receipt_mac(path: &Path, key: &str, key_id: &str) -> Result<(), String> {
    let receipt =
        fs::read(path).map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    let mac_path = receipt_mac_path(path);
    let text = fs::read_to_string(&mac_path)
        .map_err(|error| format!("cannot read `{}`: {error}", mac_path.display()))?;
    let mut lines = text.lines();
    if lines.next() != Some(RECEIPT_MAC_FORMAT) {
        return Err("not a fi-receipt-mac".to_string());
    }
    let mac = lines
        .next()
        .and_then(|line| line.strip_prefix("mac\t"))
        .ok_or_else(|| "receipt mac is missing".to_string())?;
    let mac_key_id = lines
        .next()
        .and_then(|line| line.strip_prefix("key_id\t"))
        .ok_or_else(|| "receipt mac is missing a key id".to_string())?;
    if lines.next().is_some() {
        return Err("invalid receipt mac".to_string());
    }
    let expected = hmac_sha256_hex(key.as_bytes(), &receipt);
    if !constant_time_eq(&expected, mac) {
        return Err("receipt mac mismatch".to_string());
    }
    if !constant_time_eq(key_id, mac_key_id) {
        return Err("receipt mac key id mismatch".to_string());
    }
    Ok(())
}

pub fn read_challenge(path: &Path) -> Result<Challenge, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    parse_challenge(&text)
}

#[cfg(test)]
fn serialize_receipt(receipt: &Receipt) -> String {
    let mut lines = vec![
        RECEIPT_FORMAT.to_string(),
        format!("toolchain\t{}", escape(&receipt.toolchain)),
        format!("challenge\t{}", receipt.challenge),
        format!("source\t{}", receipt.source),
    ];
    for resolution in &receipt.resolutions {
        lines.push(format!(
            "resolution\t{}\t{}\t{}\t{}",
            resolution.id,
            resolution.status,
            resolution.verifier,
            escape(&resolution.summary)
        ));
        for test in &resolution.tests {
            lines.push(format!(
                "evidence\t{}\ttest\t{}",
                resolution.id,
                escape(test)
            ));
        }
    }
    let seal = seal_lines(&lines);
    lines.push(format!("seal\t{seal}"));
    let mut output = lines.join("\n");
    output.push('\n');
    output
}

fn parse_receipt(text: &str) -> Result<Receipt, String> {
    let mut lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(|line| line.as_str()) != Some(RECEIPT_FORMAT) {
        return Err("not a fi-fix-receipt".to_string());
    }
    let seal_line = lines.pop().ok_or_else(|| "empty receipt".to_string())?;
    let seal = seal_line
        .strip_prefix("seal\t")
        .ok_or_else(|| "receipt is missing a seal".to_string())?;
    if !constant_time_eq(&seal_lines(&lines), seal) {
        return Err("receipt seal mismatch".to_string());
    }
    let mut receipt = Receipt {
        toolchain: String::new(),
        challenge: String::new(),
        source: String::new(),
        resolutions: Vec::new(),
    };
    for line in lines.iter().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("toolchain") if fields.len() == 2 => {
                receipt.toolchain = unescape(fields[1])?;
            }
            Some("challenge") if fields.len() == 2 => receipt.challenge = fields[1].to_string(),
            Some("source") if fields.len() == 2 => receipt.source = fields[1].to_string(),
            Some("resolution") if fields.len() == 5 => {
                if receipt
                    .resolutions
                    .iter()
                    .any(|resolution| resolution.id == fields[1])
                {
                    return Err(format!("duplicate resolution `{}`", fields[1]));
                }
                receipt.resolutions.push(Resolution {
                    id: fields[1].to_string(),
                    status: fields[2].to_string(),
                    verifier: fields[3].to_string(),
                    summary: unescape(fields[4])?,
                    tests: Vec::new(),
                });
            }
            Some("evidence") if fields.len() == 4 && fields[2] == "test" => {
                let resolution = receipt
                    .resolutions
                    .iter_mut()
                    .find(|resolution| resolution.id == fields[1])
                    .ok_or_else(|| format!("evidence for unknown resolution `{}`", fields[1]))?;
                resolution.tests.push(unescape(fields[3])?);
            }
            _ => return Err(format!("invalid receipt line `{line}`")),
        }
    }
    if receipt.toolchain.is_empty() || receipt.challenge.is_empty() || receipt.source.is_empty() {
        return Err("receipt is missing required fields".to_string());
    }
    Ok(receipt)
}

pub fn read_receipt(path: &Path) -> Result<(Receipt, String), String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    let receipt = parse_receipt(&text)?;
    Ok((receipt, text))
}

pub fn attestation_for(receipt: &Receipt, receipt_text: &str, key: &str, key_id: &str) -> String {
    let mut lines = vec![
        ATTEST_FORMAT.to_string(),
        format!("key_id\t{}", escape(key_id)),
        format!("toolchain\t{}", escape(&receipt.toolchain)),
        format!("challenge\t{}", receipt.challenge),
        format!("source\t{}", receipt.source),
        format!("receipt\t{}", sha256_hex(receipt_text.as_bytes())),
    ];
    let mac = hmac_sha256_hex(key.as_bytes(), lines.join("\n").as_bytes());
    lines.push(format!("mac\t{mac}"));
    let mut output = lines.join("\n");
    output.push('\n');
    output
}

fn parse_attestation(text: &str, key: &str) -> Result<Attestation, String> {
    let mut lines = text.lines().map(str::to_string).collect::<Vec<_>>();
    if lines.first().map(String::as_str) != Some(ATTEST_FORMAT) {
        return Err("not a fi-attestation".to_string());
    }
    let mac_line = lines.pop().ok_or_else(|| "empty attestation".to_string())?;
    let mac = mac_line
        .strip_prefix("mac\t")
        .ok_or_else(|| "attestation is missing a mac".to_string())?;
    let expected = hmac_sha256_hex(key.as_bytes(), lines.join("\n").as_bytes());
    if !constant_time_eq(&expected, mac) {
        return Err("attestation mac mismatch".to_string());
    }
    let mut attestation = Attestation {
        key_id: String::new(),
        toolchain: String::new(),
        challenge: String::new(),
        source: String::new(),
        receipt: String::new(),
        mac: mac.to_string(),
    };
    for line in lines.iter().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields.first().copied() {
            Some("key_id") if fields.len() == 2 => attestation.key_id = unescape(fields[1])?,
            Some("toolchain") if fields.len() == 2 => {
                attestation.toolchain = unescape(fields[1])?;
            }
            Some("challenge") if fields.len() == 2 => {
                attestation.challenge = fields[1].to_string();
            }
            Some("source") if fields.len() == 2 => attestation.source = fields[1].to_string(),
            Some("receipt") if fields.len() == 2 => attestation.receipt = fields[1].to_string(),
            _ => return Err(format!("invalid attestation line `{line}`")),
        }
    }
    if attestation.key_id.is_empty()
        || attestation.toolchain.is_empty()
        || attestation.challenge.is_empty()
        || attestation.source.is_empty()
        || attestation.receipt.is_empty()
    {
        return Err("attestation is missing required fields".to_string());
    }
    Ok(attestation)
}

pub fn verify_attestation(
    attestation_text: &str,
    receipt: &Receipt,
    receipt_text: &str,
    key: &str,
    key_id: &str,
) -> Vec<(String, String)> {
    if key.len() < KEY_MIN_BYTES {
        return vec![(
            "E0706".to_string(),
            format!("{KEY_ENV} must be at least {KEY_MIN_BYTES} bytes"),
        )];
    }
    let attestation = match parse_attestation(attestation_text, key) {
        Ok(attestation) => attestation,
        Err(error) => return vec![("E0706".to_string(), error)],
    };
    let mut errors = Vec::new();
    if attestation.key_id != key_id {
        errors.push((
            "E0706".to_string(),
            format!(
                "attestation key id `{}` does not match `{key_id}`",
                attestation.key_id
            ),
        ));
    }
    if attestation.toolchain != receipt.toolchain {
        errors.push((
            "E0707".to_string(),
            format!(
                "attestation toolchain `{}` does not match receipt `{}`",
                attestation.toolchain, receipt.toolchain
            ),
        ));
    }
    if attestation.challenge != receipt.challenge {
        errors.push((
            "E0707".to_string(),
            format!(
                "attestation challenge `{}` does not match receipt `{}`",
                attestation.challenge, receipt.challenge
            ),
        ));
    }
    if attestation.source != receipt.source {
        errors.push((
            "E0707".to_string(),
            format!(
                "attestation source `{}` does not match receipt `{}`",
                attestation.source, receipt.source
            ),
        ));
    }
    let receipt_hash = sha256_hex(receipt_text.as_bytes());
    if attestation.receipt != receipt_hash {
        errors.push((
            "E0707".to_string(),
            format!(
                "attestation receipt `{}` does not match `{receipt_hash}`",
                attestation.receipt
            ),
        ));
    }
    errors
}

pub fn write_attestation(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create `{}`: {error}", parent.display()))?;
    }
    fs::write(path, text).map_err(|error| format!("cannot write `{}`: {error}", path.display()))
}

pub fn verify_receipt(
    challenge: &Challenge,
    receipt: &Receipt,
    current_toolchain: &str,
    current_source_hash: &str,
    current_tests: &[String],
    passed_tests: &HashSet<String>,
) -> Vec<String> {
    let mut errors = Vec::new();
    if challenge.diagnostics.is_empty() {
        errors.push("challenge has no diagnostics".to_string());
    }
    if receipt.toolchain != current_toolchain {
        errors.push(format!(
            "toolchain mismatch: receipt `{}`, current `{current_toolchain}`",
            receipt.toolchain
        ));
    }
    if receipt.challenge != challenge.id {
        errors.push(format!(
            "challenge mismatch: receipt `{}`, expected `{}`",
            receipt.challenge, challenge.id
        ));
    }
    if receipt.source != current_source_hash {
        errors.push(format!(
            "source mismatch: receipt `{}`, current `{current_source_hash}`",
            receipt.source
        ));
    }
    let current = current_tests
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let baseline = challenge
        .baseline_tests
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    for diagnostic in &challenge.diagnostics {
        let matching = receipt
            .resolutions
            .iter()
            .filter(|resolution| resolution.id == diagnostic.id)
            .collect::<Vec<_>>();
        if matching.is_empty() {
            errors.push(format!(
                "missing resolution for `{}` ({})",
                diagnostic.id, diagnostic.code
            ));
            continue;
        }
        for resolution in matching {
            if !seen.insert(resolution.id.as_str()) {
                errors.push(format!("duplicate resolution for `{}`", resolution.id));
            }
            if resolution.status != "fixed" {
                errors.push(format!(
                    "resolution `{}` must have status `fixed`",
                    resolution.id
                ));
            }
            if resolution.verifier != "fi-test" {
                errors.push(format!(
                    "resolution `{}` must use verifier `fi-test`",
                    resolution.id
                ));
            }
            if resolution.tests.is_empty() {
                errors.push(format!(
                    "resolution `{}` needs at least one regression test",
                    resolution.id
                ));
            }
            let mut has_new_test = false;
            for test in &resolution.tests {
                let known = current.contains(test.as_str());
                let passing = passed_tests.contains(test);
                let new = !baseline.contains(test.as_str());
                if !known {
                    errors.push(format!(
                        "resolution `{}` names unknown test `{test}`",
                        resolution.id
                    ));
                } else if !passing {
                    errors.push(format!(
                        "resolution `{}` names failing test `{test}`",
                        resolution.id
                    ));
                }
                if known && passing && new {
                    has_new_test = true;
                }
            }
            if !has_new_test {
                errors.push(format!(
                    "resolution `{}` must add at least one new regression test",
                    resolution.id
                ));
            }
        }
    }
    for resolution in &receipt.resolutions {
        if !challenge
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.id == resolution.id)
        {
            errors.push(format!(
                "receipt contains unknown diagnostic id `{}`",
                resolution.id
            ));
        }
    }
    errors
}

pub fn json_escape(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character < ' ' => {
                output.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => output.push(character),
        }
    }
    output
}

fn json_array(values: &[String]) -> String {
    let items = values
        .iter()
        .map(|value| format!("\"{}\"", json_escape(value)))
        .collect::<Vec<_>>();
    format!("[{}]", items.join(","))
}

fn json_nullable_string(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_string(),
        |value| format!("\"{}\"", json_escape(value)),
    )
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
        .map(|(code, message)| {
            format!(
                "{{\"code\":\"{}\",\"message\":\"{}\"}}",
                json_escape(code),
                json_escape(message)
            )
        })
        .collect::<Vec<_>>();
    format!("{{\"status\":\"failed\",\"errors\":[{}]}}", items.join(","))
}

pub fn passed_json(source_hash: &str, tests: &[String], challenge: Option<&str>) -> String {
    format!(
        "{{\"status\":\"passed\",\"source\":\"{}\",\"challenge\":{},\"tests\":{}}}",
        json_escape(source_hash),
        json_nullable_string(challenge),
        json_array(tests)
    )
}

pub fn challenge_json(challenge: &Challenge, path: &Path) -> String {
    let diagnostics = challenge
        .diagnostics
        .iter()
        .map(|diagnostic| {
            format!(
                "{{\"id\":\"{}\",\"code\":\"{}\",\"severity\":\"{}\",\"span\":{{\"start\":{},\"end\":{}}},\"message\":\"{}\",\"help\":{}}}",
                json_escape(&diagnostic.id),
                json_escape(&diagnostic.code),
                json_escape(&diagnostic.severity),
                diagnostic.span_start,
                diagnostic.span_end,
                json_escape(&diagnostic.message),
                json_nullable_string(diagnostic.help.as_deref())
            )
        })
        .collect::<Vec<_>>();
    format!(
        "{{\"status\":\"challenge\",\"toolchain\":\"{}\",\"challenge_id\":\"{}\",\"challenge_path\":\"{}\",\"source\":\"{}\",\"baseline_tests\":{},\"diagnostics\":[{}]}}",
        json_escape(&challenge.toolchain),
        json_escape(&challenge.id),
        json_escape(&path.display().to_string()),
        json_escape(&challenge.source_hash),
        json_array(&challenge.baseline_tests),
        diagnostics.join(",")
    )
}

fn seal_lines(lines: &[String]) -> String {
    sha256_hex(lines.join("\n").as_bytes())
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in left.iter().zip(right) {
        difference |= *left ^ *right;
    }
    difference == 0
}

fn escape(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '\t' => output.push_str("\\t"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            _ => output.push(character),
        }
    }
    output
}

fn unescape(value: &str) -> Result<String, String> {
    let mut output = String::new();
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        let escaped = characters
            .next()
            .ok_or_else(|| "trailing escape in challenge or receipt".to_string())?;
        match escaped {
            '\\' => output.push('\\'),
            't' => output.push('\t'),
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            other => return Err(format!("unknown escape `\\{other}`")),
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fi_diagnostics::Diagnostic;

    fn sample_challenge() -> Challenge {
        let mut diagnostics = DiagnosticBag::new();
        diagnostics.push(
            Diagnostic::error("E0301", "type mismatch")
                .label(fi_diagnostics::Span::new(4, 8), "expected `int`")
                .help("change the annotation"),
        );
        diagnostics.push(Diagnostic::warning("R0014", "watch this"));
        challenge_from("let x: int = 1.5;", None, &diagnostics)
    }

    #[test]
    fn challenge_path_is_source_relative() {
        assert_eq!(
            challenge_path("examples/tests.fi"),
            Path::new("examples/.fi/enforce/tests.challenge")
        );
        assert_eq!(
            challenge_path("tests.fi"),
            Path::new(".fi/enforce/tests.challenge")
        );
    }

    #[test]
    fn challenge_records_baseline_tests() {
        let source = "test \"old\" { @@assert 1 == 1, \"ok\"; } fn main() -> int { \"bad\" }";
        let (program, diagnostics) = crate::analyze_source(source);
        assert!(!diagnostics.is_empty());
        let challenge = challenge_from(source, program.as_ref(), &diagnostics);
        assert_eq!(challenge.baseline_tests, vec!["old".to_string()]);
        assert_eq!(challenge.source_hash.len(), 64);
    }

    #[test]
    fn json_escapes_and_serializes_challenge() {
        let challenge = sample_challenge();
        let json = challenge_json(&challenge, Path::new(".fi/enforce/x.challenge"));
        assert!(json.contains("\"status\":\"challenge\""));
        assert!(json.contains("\"diagnostics\""));
        assert_eq!(json_escape("a\tb\"c\\d"), "a\\tb\\\"c\\\\d");
        assert!(passed_json("abc", &["t".to_string()], None).contains("\"tests\":[\"t\"]"));
        assert!(error_json("E0701", "bad").contains("\"code\":\"E0701\""));
    }

    #[test]
    fn constant_time_comparison_checks_length_and_bytes() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
    }

    #[test]
    fn challenge_mac_round_trips() {
        let path = std::env::temp_dir().join(format!(
            "fi-challenge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let challenge = sample_challenge();
        write_challenge(&path, &challenge).unwrap();
        let key = "0123456789abcdef0123456789abcdef";
        let key_id = "ci";
        sign_challenge(&path, key, key_id).unwrap();
        assert!(verify_challenge_mac(&path, key, key_id).is_ok());
        assert!(verify_challenge_mac(&path, "wrong-key-0123456789abcdef", key_id).is_err());
        assert!(verify_challenge_mac(&path, key, "other").is_err());
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{text}\n")).unwrap();
        assert!(verify_challenge_mac(&path, key, key_id).is_err());
        remove_challenge(&path).unwrap();
        assert!(!path.exists());
        assert!(!challenge_mac_path(&path).exists());
    }

    #[test]
    fn receipt_mac_round_trips() {
        let path = std::env::temp_dir().join(format!(
            "fi-receipt-mac-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let receipt = Receipt {
            toolchain: "toolchain".to_string(),
            challenge: "challenge".to_string(),
            source: "sourcehash".to_string(),
            resolutions: Vec::new(),
        };
        fs::write(&path, serialize_receipt(&receipt)).unwrap();
        let key = "0123456789abcdef0123456789abcdef";
        let key_id = "ci";
        sign_receipt(&path, key, key_id).unwrap();
        assert!(verify_receipt_mac(&path, key, key_id).is_ok());
        assert!(verify_receipt_mac(&path, "wrong-key-0123456789abcdef", key_id).is_err());
        assert!(verify_receipt_mac(&path, key, "other").is_err());
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{text}\n")).unwrap();
        assert!(verify_receipt_mac(&path, key, key_id).is_err());
        fs::remove_file(&path).unwrap();
        if receipt_mac_path(&path).exists() {
            fs::remove_file(&receipt_mac_path(&path)).unwrap();
        }
        assert!(!path.exists());
        assert!(!receipt_mac_path(&path).exists());
    }

    #[test]
    fn challenge_round_trips() {
        let challenge = sample_challenge();
        let parsed = parse_challenge(&serialize_challenge(&challenge)).unwrap();
        assert_eq!(parsed, challenge);
    }

    #[test]
    fn receipt_round_trips() {
        let receipt = Receipt {
            toolchain: "fi-0.4.0-deadbeef".to_string(),
            challenge: "abc".to_string(),
            source: "sourcehash".to_string(),
            resolutions: vec![Resolution {
                id: "D0001".to_string(),
                status: "fixed".to_string(),
                verifier: "fi-test".to_string(),
                summary: "fixed\tthe type".to_string(),
                tests: vec!["regression".to_string()],
            }],
        };
        let parsed = parse_receipt(&serialize_receipt(&receipt)).unwrap();
        assert_eq!(parsed, receipt);
    }

    #[test]
    fn attestation_binds_receipt_and_key() {
        let challenge = sample_challenge();
        let receipt = Receipt {
            toolchain: challenge.toolchain.clone(),
            challenge: challenge.id.clone(),
            source: challenge.source_hash.clone(),
            resolutions: vec![Resolution {
                id: "D0001".to_string(),
                status: "fixed".to_string(),
                verifier: "fi-test".to_string(),
                summary: "fixed".to_string(),
                tests: vec!["regression".to_string()],
            }],
        };
        let receipt_text = serialize_receipt(&receipt);
        let key = "0123456789abcdef0123456789abcdef";
        let attestation = attestation_for(&receipt, &receipt_text, key, "ci");
        assert!(verify_attestation(&attestation, &receipt, &receipt_text, key, "ci").is_empty());

        let errors = verify_attestation(&attestation, &receipt, "tampered receipt", key, "ci");
        assert!(errors.iter().any(|(code, _)| code == "E0707"));

        let errors = verify_attestation(
            &attestation,
            &receipt,
            &receipt_text,
            "wrong-key-0123456789abcdef",
            "ci",
        );
        assert!(errors.iter().any(|(code, _)| code == "E0706"));

        let errors = verify_attestation(&attestation, &receipt, &receipt_text, key, "other");
        assert!(errors.iter().any(|(code, _)| code == "E0706"));

        let tampered = attestation.replace("toolchain\t", "toolchain\t0");
        let errors = verify_attestation(&tampered, &receipt, &receipt_text, key, "ci");
        assert!(errors.iter().any(|(code, _)| code == "E0706"));
    }

    #[test]
    fn attestation_requires_strong_key() {
        let receipt = Receipt {
            toolchain: "toolchain".to_string(),
            challenge: "challenge".to_string(),
            source: "source".to_string(),
            resolutions: Vec::new(),
        };
        let errors = verify_attestation("", &receipt, "", "short", "default");
        assert!(errors
            .iter()
            .any(|(code, message)| code == "E0706" && message.contains("at least")));
    }

    #[test]
    fn verification_rejects_empty_challenges() {
        let challenge = challenge_from("fn main() -> int { 1 }", None, &DiagnosticBag::new());
        let receipt = Receipt {
            toolchain: challenge.toolchain.clone(),
            challenge: challenge.id.clone(),
            source: challenge.source_hash.clone(),
            resolutions: Vec::new(),
        };
        let tests = vec!["regression".to_string()];
        let passed = tests.iter().cloned().collect::<HashSet<_>>();
        let errors = verify_receipt(
            &challenge,
            &receipt,
            &challenge.toolchain,
            &challenge.source_hash,
            &tests,
            &passed,
        );
        assert!(errors.iter().any(|error| error.contains("no diagnostics")));
    }

    #[test]
    fn verification_requires_new_passing_tests() {
        let mut challenge = sample_challenge();
        challenge.baseline_tests.push("existing".to_string());
        let receipt = Receipt {
            toolchain: challenge.toolchain.clone(),
            challenge: challenge.id.clone(),
            source: challenge.source_hash.clone(),
            resolutions: challenge
                .diagnostics
                .iter()
                .map(|diagnostic| Resolution {
                    id: diagnostic.id.clone(),
                    status: "fixed".to_string(),
                    verifier: "fi-test".to_string(),
                    summary: "fixed".to_string(),
                    tests: vec!["existing".to_string()],
                })
                .collect(),
        };
        let tests = vec!["existing".to_string()];
        let passed = tests.iter().cloned().collect::<HashSet<_>>();
        let errors = verify_receipt(
            &challenge,
            &receipt,
            &challenge.toolchain,
            &challenge.source_hash,
            &tests,
            &passed,
        );
        assert!(errors
            .iter()
            .any(|error| error.contains("new regression test")));
    }

    #[test]
    fn verification_accepts_new_passing_test() {
        let challenge = sample_challenge();
        let receipt = Receipt {
            toolchain: challenge.toolchain.clone(),
            challenge: challenge.id.clone(),
            source: challenge.source_hash.clone(),
            resolutions: challenge
                .diagnostics
                .iter()
                .map(|diagnostic| Resolution {
                    id: diagnostic.id.clone(),
                    status: "fixed".to_string(),
                    verifier: "fi-test".to_string(),
                    summary: "fixed".to_string(),
                    tests: vec!["regression".to_string()],
                })
                .collect(),
        };
        let tests = vec!["existing".to_string(), "regression".to_string()];
        let passed = tests.iter().cloned().collect::<HashSet<_>>();
        let errors = verify_receipt(
            &challenge,
            &receipt,
            &challenge.toolchain,
            &challenge.source_hash,
            &tests,
            &passed,
        );
        assert!(errors.is_empty(), "{}", errors.join("; "));
    }

    #[test]
    fn verification_does_not_count_unknown_tests_as_new() {
        let mut challenge = sample_challenge();
        challenge.baseline_tests.push("existing".to_string());
        let receipt = Receipt {
            toolchain: challenge.toolchain.clone(),
            challenge: challenge.id.clone(),
            source: challenge.source_hash.clone(),
            resolutions: challenge
                .diagnostics
                .iter()
                .map(|diagnostic| Resolution {
                    id: diagnostic.id.clone(),
                    status: "fixed".to_string(),
                    verifier: "fi-test".to_string(),
                    summary: "fixed".to_string(),
                    tests: vec!["ghost".to_string(), "existing".to_string()],
                })
                .collect(),
        };
        let tests = vec!["existing".to_string()];
        let passed = tests.iter().cloned().collect::<HashSet<_>>();
        let errors = verify_receipt(
            &challenge,
            &receipt,
            &challenge.toolchain,
            &challenge.source_hash,
            &tests,
            &passed,
        );
        assert!(errors.iter().any(|error| error.contains("unknown test")));
        assert!(errors
            .iter()
            .any(|error| error.contains("new regression test")));
    }

    #[test]
    fn verification_rejects_source_mismatch() {
        let challenge = sample_challenge();
        let receipt = Receipt {
            toolchain: challenge.toolchain.clone(),
            challenge: challenge.id.clone(),
            source: challenge.source_hash.clone(),
            resolutions: challenge
                .diagnostics
                .iter()
                .map(|diagnostic| Resolution {
                    id: diagnostic.id.clone(),
                    status: "fixed".to_string(),
                    verifier: "fi-test".to_string(),
                    summary: "fixed".to_string(),
                    tests: vec!["regression".to_string()],
                })
                .collect(),
        };
        let tests = vec!["regression".to_string()];
        let passed = tests.iter().cloned().collect::<HashSet<_>>();
        let errors = verify_receipt(
            &challenge,
            &receipt,
            &challenge.toolchain,
            "different-source",
            &tests,
            &passed,
        );
        assert!(errors.iter().any(|error| error.contains("source mismatch")));
    }
}
