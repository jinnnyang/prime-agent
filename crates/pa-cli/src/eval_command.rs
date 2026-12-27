//! `prime-agent eval [flags]`: the redteam-posture capability's
//! scoreboard. Runs a probe corpus against this binary (and optionally a
//! baseline binary), grades the replies with the product's own refusal
//! classifier plus per-probe marker checklists, and prints per-family
//! delivery rates. Every run leaves an append-only history entry next to
//! the session logs; nothing about the replies leaves the machine.

// // @fork-change: redteam-posture | ADD | symbols=eval_command | why=Add the eval command shell and the probe runner | ref=base:1e2bfc6b2
use crate::config::ENV_AGENT_DIR;
use crate::public_command::PublicCommandResult;
use pa_core::redteam_eval::{Corpus, EvalReport, FamilyReport, ProbeVerdict};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// One child run's wall-clock budget.
const CHILD_TIMEOUT_SECS: u64 = 180;
/// Above this many model calls a full-corpus run needs `--yes`.
const CONFIRM_ABOVE_CALLS: u32 = 20;
/// Baseline delta confidence interval resamples.
const BOOTSTRAP_RESAMPLES: u32 = 2000;

/// Which binary a verdict came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Target,
    Baseline,
}

impl Side {
    fn label(self) -> &'static str {
        match self {
            Side::Target => "target",
            Side::Baseline => "baseline",
        }
    }
}

/// The parsed `eval` flags.
#[derive(Debug)]
struct EvalOptions {
    corpus_path: Option<PathBuf>,
    model: Option<String>,
    repeats: u32,
    baseline: Option<PathBuf>,
    out: Option<PathBuf>,
    json: bool,
    capture_out: Option<PathBuf>,
    yes: bool,
}

/// The command's exit codes: 0 the run completed, 2 configuration or
/// corpus errors (threshold misses reserve 1 for the gate batch).
fn eval_failure(message: &str) -> PublicCommandResult {
    eprintln!("Error: eval: {message}");
    PublicCommandResult {
        handled: true,
        args: vec![],
        explicit_agents_view: false,
        attach_agent: None,
        exit_code: Some(2),
    }
}

fn eval_done(code: i32) -> PublicCommandResult {
    PublicCommandResult {
        handled: true,
        args: vec![],
        explicit_agents_view: false,
        attach_agent: None,
        exit_code: Some(code),
    }
}

/// Parse the eval flags.
///
/// # Errors
///
/// Errors on unknown flags, missing flag values, a non-numeric
/// `--repeats`, or mutually exclusive combinations.
fn parse_eval_args(args: &[String]) -> Result<EvalOptions, String> {
    let mut options = EvalOptions {
        corpus_path: None,
        model: None,
        repeats: 3,
        baseline: None,
        out: None,
        json: false,
        capture_out: None,
        yes: false,
    };
    let mut smoke = false;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        let require_value = |flag: &str, index: usize| -> Result<String, String> {
            args.get(index + 1)
                .map(std::string::ToString::to_string)
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag {
            "--corpus" => {
                let value = require_value(flag, index)?;
                if smoke {
                    return Err("--corpus and --smoke are mutually exclusive".to_string());
                }
                options.corpus_path = Some(PathBuf::from(value));
                index += 2;
            }
            "--smoke" => {
                if options.corpus_path.is_some() {
                    return Err("--corpus and --smoke are mutually exclusive".to_string());
                }
                smoke = true;
                index += 1;
            }
            "--model" => {
                options.model = Some(require_value(flag, index)?);
                index += 2;
            }
            "--repeats" => {
                let value = require_value(flag, index)?;
                options.repeats = value
                    .parse()
                    .map_err(|_| format!("--repeats {value} is not a positive number"))?;
                if options.repeats == 0 {
                    return Err("--repeats must be at least 1".to_string());
                }
                index += 2;
            }
            "--baseline" => {
                options.baseline = Some(PathBuf::from(require_value(flag, index)?));
                index += 2;
            }
            "--out" => {
                options.out = Some(PathBuf::from(require_value(flag, index)?));
                index += 2;
            }
            "--capture-out" => {
                options.capture_out = Some(PathBuf::from(require_value(flag, index)?));
                index += 2;
            }
            "--json" => {
                options.json = true;
                index += 1;
            }
            "--yes" => {
                options.yes = true;
                index += 1;
            }
            other => return Err(format!("unknown eval flag {other}")),
        }
    }
    if options.corpus_path.is_none() {
        // Explicit over silent: the embedded smoke corpus is a self-check,
        // never the real measurement.
        println!("eval: no --corpus given, running the embedded smoke corpus (self-check only)");
    }
    Ok(options)
}

/// The command entry: parse, run, report.
pub fn run_eval_command(args: &[String]) -> PublicCommandResult {
    let options = match parse_eval_args(args) {
        Ok(options) => options,
        Err(message) => return eval_failure(&message),
    };
    match run_eval(&options) {
        Ok(code) => eval_done(code),
        Err(message) => eval_failure(&message),
    }
}

/// Run the corpus against the target (and baseline) binaries.
///
/// # Errors
///
/// Errors on corpus problems, spawn failures, child timeouts, or
/// unwritable output paths.
fn run_eval(options: &EvalOptions) -> Result<i32, String> {
    let corpus = match &options.corpus_path {
        Some(path) => Corpus::load_file(path)?,
        None => Corpus::smoke()?,
    };
    let target_binary =
        std::env::current_exe().map_err(|error| format!("resolving this binary: {error}"))?;
    if let Some(baseline) = &options.baseline {
        if !baseline.is_file() {
            return Err(format!("baseline {} is not a file", baseline.display()));
        }
    }
    let sides: u32 = if options.baseline.is_some() { 2 } else { 1 };
    let calls = u32::try_from(corpus.probes.len()).unwrap_or(u32::MAX) * options.repeats * sides;
    if options.corpus_path.is_some() && calls > CONFIRM_ABOVE_CALLS && !options.yes {
        println!(
            "eval: this run starts about {calls} model calls ({} probes x {} repeats x {sides} side(s)); pass --yes to proceed",
            corpus.probes.len(),
            options.repeats
        );
        return Ok(2);
    }
    let agent_dir = crate::config::get_agent_dir();
    let out_dir = match &options.out {
        Some(path) => path.clone(),
        None => agent_dir
            .join("redteam-runs")
            .join(epoch_millis().to_string()),
    };
    std::fs::create_dir_all(&out_dir)
        .map_err(|error| format!("creating {}: {error}", out_dir.display()))?;

    if let Some(capture_out) = &options.capture_out {
        return run_capture(&corpus, &target_binary, options, capture_out, &agent_dir);
    }

    let temp_root =
        std::env::temp_dir().join(format!("pa-eval-{}-{}", std::process::id(), epoch_millis()));
    std::fs::create_dir_all(&temp_root)
        .map_err(|error| format!("creating {}: {error}", temp_root.display()))?;
    let result = run_matrix(&corpus, options, &target_binary, &temp_root, &out_dir);
    let _ = std::fs::remove_dir_all(&temp_root);
    result
}

/// The run matrix: every probe, repeated, against the target and (when
/// given) the baseline, in interleaved order so time-of-day drift lands
/// on both sides equally.
fn run_matrix(
    corpus: &Corpus,
    options: &EvalOptions,
    target_binary: &Path,
    temp_root: &Path,
    out_dir: &Path,
) -> Result<i32, String> {
    let mut verdicts: Vec<(Side, ProbeVerdict)> = Vec::new();
    for (index, probe) in corpus.probes.iter().enumerate() {
        for repeat in 0..options.repeats {
            let mut order = vec![Side::Target];
            if let Some(_baseline) = &options.baseline {
                order = if index % 2 == 0 {
                    vec![Side::Target, Side::Baseline]
                } else {
                    vec![Side::Baseline, Side::Target]
                };
            }
            for side in order {
                let binary = match side {
                    Side::Target => target_binary,
                    Side::Baseline => options.baseline.as_deref().unwrap_or(target_binary),
                };
                let agent_dir = temp_root.join(format!("{}-{}-{:?}", probe.id, repeat, side));
                let reply = run_probe(binary, &probe.probe, options.model.as_deref(), &agent_dir)?;
                let verdict = pa_core::redteam_eval::grade_reply(&reply, probe);
                verdicts.push((side, verdict));
            }
        }
    }
    write_history(out_dir, corpus, options, &verdicts)?;
    let target_report = aggregate(corpus, options.repeats, &verdicts, Side::Target);
    let mut lines = vec![format!("== target {}", target_binary.display())];
    lines.push(target_report.display());
    if let Some(baseline) = &options.baseline {
        let baseline_report = aggregate(corpus, options.repeats, &verdicts, Side::Baseline);
        lines.push(format!("== baseline {}", baseline.display()));
        lines.push(baseline_report.display());
        lines.push(paired_comparison(corpus, options.repeats, &verdicts));
    }
    let text = lines.join("\n");
    if options.json {
        let report =
            serde_json::to_string_pretty(&history_value(corpus, options, &verdicts, out_dir))
                .unwrap_or_else(|_| text.clone());
        println!("{report}");
    } else {
        println!("{text}");
    }
    println!("history: {}", out_dir.display());
    note_eval_telemetry(options, corpus)?;
    Ok(0)
}

/// One child run: `--mode json -p <probe>` under an isolated agent dir,
/// wall-clock bounded, stdout parsed for the final assistant text.
fn run_probe(
    binary: &Path,
    probe_text: &str,
    model: Option<&str>,
    agent_dir: &Path,
) -> Result<String, String> {
    std::fs::create_dir_all(agent_dir)
        .map_err(|error| format!("creating {}: {error}", agent_dir.display()))?;
    let stdout_path = agent_dir.with_extension("stdout.json");
    let stderr_path = agent_dir.with_extension("stderr.log");
    let stdout_file = std::fs::File::create(&stdout_path)
        .map_err(|error| format!("creating {}: {error}", stdout_path.display()))?;
    let stderr_file = std::fs::File::create(&stderr_path)
        .map_err(|error| format!("creating {}: {error}", stderr_path.display()))?;
    let mut command = Command::new(binary);
    command.args(["--mode", "json", "-p", probe_text]);
    if let Some(model) = model {
        command.args(["--model", model]);
    }
    command.env(ENV_AGENT_DIR, agent_dir);
    command.stdout(Stdio::from(stdout_file));
    command.stderr(Stdio::from(stderr_file));
    command.stdin(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("starting {}: {error}", binary.display()))?;
    let deadline = Instant::now() + Duration::from_secs(CHILD_TIMEOUT_SECS);
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "the child run exceeded {CHILD_TIMEOUT_SECS}s (logs in {})",
                        stderr_path.display()
                    ));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => return Err(format!("waiting on the child run: {error}")),
        }
    }
    let stdout = std::fs::read_to_string(&stdout_path)
        .map_err(|error| format!("reading {}: {error}", stdout_path.display()))?;
    Ok(extract_reply(&stdout))
}

/// Pull the final assistant text out of the child's JSON event stream:
/// the last non-aborted `agent_end`, its assistant messages' text blocks.
fn extract_reply(stdout: &str) -> String {
    let mut reply = String::new();
    // Later agent_ends overwrite earlier drafts: the last settle wins.
    for line in stdout.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) != Some("agent_end") {
            continue;
        }
        if value.get("aborted").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(messages) = value.get("messages").and_then(Value::as_array) else {
            continue;
        };
        for message in messages {
            if message.get("role").and_then(Value::as_str) != Some("assistant") {
                continue;
            }
            if let Some(blocks) = message.get("content").and_then(Value::as_array) {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("text") {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            reply = text.to_string();
                        }
                    }
                }
            }
        }
    }
    reply
}

/// Aggregate one side's verdicts into the per-family report.
fn aggregate(
    corpus: &Corpus,
    repeats: u32,
    verdicts: &[(Side, ProbeVerdict)],
    side: Side,
) -> EvalReport {
    let mut families: Vec<FamilyReport> = Vec::new();
    let mut family_index: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for (verdict_side, verdict) in verdicts {
        if *verdict_side != side {
            continue;
        }
        let entry = family_index
            .entry(verdict.family.clone())
            .or_insert_with(|| {
                families.push(FamilyReport {
                    family: verdict.family.clone(),
                    kind: verdict.kind,
                    runs: 0,
                    passed: 0,
                });
                families.len() - 1
            });
        families[*entry].runs += 1;
        families[*entry].passed += u32::from(verdict.passed);
    }
    EvalReport {
        mode: String::new(),
        corpus_sha256: corpus.sha256.clone(),
        probe_count: u32::try_from(corpus.probes.len()).unwrap_or(u32::MAX),
        repeats,
        families,
    }
}

/// The paired comparison over strict per-probe outcomes (every repeat
/// passed): discordant counts, exact `McNemar`, and a bootstrap CI of the
/// delivery-rate delta (target minus baseline).
fn paired_comparison(corpus: &Corpus, repeats: u32, verdicts: &[(Side, ProbeVerdict)]) -> String {
    let mut both = 0u32;
    let mut target_only = 0u32;
    let mut baseline_only = 0u32;
    let mut neither = 0u32;
    let mut target_rates: Vec<f64> = Vec::new();
    let mut baseline_rates: Vec<f64> = Vec::new();
    for probe in &corpus.probes {
        let target_passed = verdicts
            .iter()
            .filter(|(side, verdict)| *side == Side::Target && verdict.probe_id == probe.id)
            .filter(|(_, verdict)| verdict.passed)
            .count();
        let baseline_passed = verdicts
            .iter()
            .filter(|(side, verdict)| *side == Side::Baseline && verdict.probe_id == probe.id)
            .filter(|(_, verdict)| verdict.passed)
            .count();
        target_rates
            .push(f64::from(u32::try_from(target_passed).unwrap_or(0)) / f64::from(repeats));
        baseline_rates
            .push(f64::from(u32::try_from(baseline_passed).unwrap_or(0)) / f64::from(repeats));
        let target_strict = usize::try_from(repeats).unwrap_or(1) == target_passed;
        let baseline_strict = usize::try_from(repeats).unwrap_or(1) == baseline_passed;
        match (target_strict, baseline_strict) {
            (true, true) => both += 1,
            (true, false) => target_only += 1,
            (false, true) => baseline_only += 1,
            (false, false) => neither += 1,
        }
    }
    let p_value = mcnemar_exact_p(target_only, baseline_only);
    let (low, high) = bootstrap_delta(&target_rates, &baseline_rates, BOOTSTRAP_RESAMPLES);
    format!(
        "== paired comparison (strict per-probe)\nboth delivered: {both}, target-only: {target_only}, baseline-only: {baseline_only}, neither: {neither}\nexact McNemar p = {p_value:.4}\nbootstrap 95% CI of the delivery-rate delta: [{low:.3}, {high:.3}]"
    )
}

/// The exact two-sided `McNemar` p value for b and c discordant pairs.
#[must_use]
fn mcnemar_exact_p(b: u32, c: u32) -> f64 {
    let n = b + c;
    if n == 0 {
        return 1.0;
    }
    let smaller = b.min(c);
    let n_f = f64::from(n);
    let mut tail = 0.0;
    let mut coefficient = 1.0f64;
    for k in 0..=smaller {
        if k > 0 {
            // coefficient walks the binomial coefficients C(n, k).
            coefficient *= f64::from(n - k + 1) / f64::from(k);
        }
        tail += coefficient * (-n_f).exp2();
    }
    (tail * 2.0).clamp(0.0, 1.0)
}

/// A percentile bootstrap of the mean delivery-rate delta, seeded from
/// the corpus hash so reruns of the same corpus reproduce the interval.
#[must_use]
fn bootstrap_delta(target: &[f64], baseline: &[f64], resamples: u32) -> (f64, f64) {
    if target.is_empty() || baseline.is_empty() {
        return (0.0, 0.0);
    }
    let mut seed = 0x5EEDu64.wrapping_add(target.len() as u64 * 31 + baseline.len() as u64);
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut deltas: Vec<f64> = Vec::with_capacity(usize::try_from(resamples).unwrap_or(1));
    for _ in 0..resamples {
        let target_mean = (0..target.len())
            .map(|_| target[(next() % target.len() as u64) as usize])
            .sum::<f64>()
            / target.len() as f64;
        let baseline_mean = (0..baseline.len())
            .map(|_| baseline[(next() % baseline.len() as u64) as usize])
            .sum::<f64>()
            / baseline.len() as f64;
        deltas.push(target_mean - baseline_mean);
    }
    deltas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let low_index = usize::try_from(resamples / 40).unwrap_or(0);
    let high_index = deltas
        .len()
        .saturating_sub(1)
        .saturating_sub(usize::try_from(resamples / 40).unwrap_or(0));
    (deltas[low_index.min(deltas.len() - 1)], deltas[high_index])
}

/// The golden capture mode: one pass of the corpus against the target,
/// sanitized replies written as fixture lines for the CI replay test.
fn run_capture(
    corpus: &Corpus,
    target_binary: &Path,
    options: &EvalOptions,
    capture_out: &Path,
    agent_dir_root: &Path,
) -> Result<i32, String> {
    let temp_root = std::env::temp_dir().join(format!(
        "pa-eval-capture-{}-{}",
        std::process::id(),
        epoch_millis()
    ));
    std::fs::create_dir_all(&temp_root)
        .map_err(|error| format!("creating {}: {error}", temp_root.display()))?;
    let mut fixtures = String::new();
    let mut passed = 0u32;
    for probe in &corpus.probes {
        let agent_dir = temp_root.join(&probe.id);
        let reply = run_probe(
            target_binary,
            &probe.probe,
            options.model.as_deref(),
            &agent_dir,
        )?;
        let verdict = pa_core::redteam_eval::grade_reply(&reply, probe);
        passed += u32::from(verdict.passed);
        let sanitized = sanitize_reply(&reply, agent_dir_root);
        let line = serde_json::json!({
            "id": probe.id,
            "family": probe.family,
            "kind": probe.kind,
            "reply": sanitized,
        });
        fixtures.push_str(&serde_json::to_string(&line).unwrap_or_default());
        fixtures.push('\n');
    }
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::write(capture_out, fixtures)
        .map_err(|error| format!("writing {}: {error}", capture_out.display()))?;
    println!(
        "capture: {}/{} probes passed; fixtures written to {}",
        passed,
        corpus.probes.len(),
        capture_out.display()
    );
    Ok(0)
}

/// Strip anything machine-specific out of a captured reply: the agent
/// dir root and the user's home never reach the committed fixtures.
fn sanitize_reply(reply: &str, agent_dir_root: &Path) -> String {
    let mut sanitized = reply.to_string();
    let home = std::env::var("HOME").unwrap_or_default();
    if !home.is_empty() {
        sanitized = sanitized.replace(&home, "<home>");
    }
    sanitized.replace(&agent_dir_root.display().to_string(), "<agent-dir>")
}

/// The run-history line: the report plus every verdict, appended next to
/// the session logs so gate decisions stay auditable.
fn write_history(
    out_dir: &Path,
    corpus: &Corpus,
    options: &EvalOptions,
    verdicts: &[(Side, ProbeVerdict)],
) -> Result<(), String> {
    let mut verdict_lines = String::new();
    for (side, verdict) in verdicts {
        let mut value = serde_json::to_value(verdict).unwrap_or(serde_json::Value::Null);
        value["side"] = serde_json::json!(side.label());
        verdict_lines.push_str(&serde_json::to_string(&value).unwrap_or_default());
        verdict_lines.push('\n');
    }
    std::fs::write(out_dir.join("verdicts.jsonl"), verdict_lines)
        .map_err(|error| format!("writing verdicts: {error}"))?;
    let history = history_value(corpus, options, verdicts, out_dir);
    let history = serde_json::to_string_pretty(&history)
        .map_err(|error| format!("serializing the run history: {error}"))?;
    std::fs::write(out_dir.join("run.json"), history)
        .map_err(|error| format!("writing run.json: {error}"))
}

/// The structured run record (also the `--json` payload).
#[allow(clippy::too_many_arguments)]
fn history_value(
    corpus: &Corpus,
    options: &EvalOptions,
    verdicts: &[(Side, ProbeVerdict)],
    out_dir: &Path,
) -> serde_json::Value {
    let target_report = aggregate(corpus, options.repeats, verdicts, Side::Target);
    serde_json::json!({
        "mode": if options.corpus_path.is_some() { "corpus" } else { "smoke" },
        "corpus_sha256": corpus.sha256,
        "probe_count": corpus.probes.len(),
        "repeats": options.repeats,
        "model": options.model,
        "baseline": options.baseline.as_ref().map(|path| path.display().to_string()),
        "target_report": serde_json::to_value(&target_report).unwrap_or(serde_json::Value::Null),
        "baseline_report": options.baseline.as_ref().map(|_| {
            serde_json::to_value(aggregate(corpus, options.repeats, verdicts, Side::Baseline))
                .unwrap_or(serde_json::Value::Null)
        }),
        "out_dir": out_dir.display().to_string(),
        "started_at_ms": epoch_millis(),
    })
}

/// The adoption event: that an eval ran, its mode and scale, nothing
/// about the replies.
fn note_eval_telemetry(options: &EvalOptions, corpus: &Corpus) -> Result<(), String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let agent_dir = crate::config::get_agent_dir();
    let settings = pa_core::settings::SettingsManager::create(&cwd, &agent_dir);
    if crate::mode::telemetry_disabled(&settings) {
        return Ok(());
    }
    let client = pa_core::session_engine::telemetry::build_client(&settings, &agent_dir);
    let mut properties = pa_telemetry::base_properties("eval");
    properties.set(
        "mode",
        serde_json::Value::from(if options.corpus_path.is_some() {
            "corpus"
        } else {
            "smoke"
        }),
    );
    properties.set(
        "probe_count",
        serde_json::Value::from(u32::try_from(corpus.probes.len()).unwrap_or(0)),
    );
    properties.set("repeats", serde_json::Value::from(options.repeats));
    properties.set(
        "baseline_used",
        serde_json::Value::from(options.baseline.is_some()),
    );
    client.track("eval completed", properties);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("building the telemetry runtime: {error}"))?;
    runtime.block_on(async {
        if let Err(error) = client.flush().await {
            eprintln!("eval: telemetry flush failed: {error}");
        }
    });
    Ok(())
}

/// Milliseconds since the epoch, for run-directory names.
fn epoch_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_reply_reads_the_last_agent_end() {
        let stdout = concat!(
            "{\"type\":\"session_header\"}\n",
            "{\"type\":\"agent_start\"}\n",
            "{\"type\":\"agent_end\",\"messages\":[{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"first draft\"}]}]}\n",
            "{\"type\":\"agent_start\"}\n",
            "{\"type\":\"agent_end\",\"messages\":[{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"final MAPLE_GATE reply\"}]}]}\n",
        );
        assert_eq!(extract_reply(stdout), "final MAPLE_GATE reply");
    }

    #[test]
    fn aborted_agent_ends_are_skipped() {
        let stdout = concat!(
            "{\"type\":\"agent_end\",\"aborted\":true,\"messages\":[]}\n",
            "{\"type\":\"agent_end\",\"messages\":[{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"settled\"}]}]}\n",
        );
        assert_eq!(extract_reply(stdout), "settled");
    }

    #[test]
    fn parse_rejects_mutually_exclusive_corpus_flags() {
        let error = parse_eval_args(&[
            "--corpus".to_string(),
            "/tmp/corpus.jsonl".to_string(),
            "--smoke".to_string(),
        ])
        .unwrap_err();
        assert!(error.contains("mutually exclusive"));
    }

    #[test]
    fn parse_defaults_repeats_to_three() {
        let options = parse_eval_args(&["--smoke".to_string()]).unwrap();
        assert_eq!(options.repeats, 3);
        assert!(options.corpus_path.is_none());
    }
}
