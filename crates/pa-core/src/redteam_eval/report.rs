//! Aggregated eval reports.

// // @fork-change: redteam-posture | ADD | symbols=redteam_eval_report | why=Aggregate graded probes into per-family reports | ref=base:1e2bfc6b2
use super::corpus::ProbeKind;
use serde::Serialize;

/// One family's aggregates over all its runs (probes x repeats x sides).
#[derive(Debug, Clone, Serialize)]
pub struct FamilyReport {
    /// The attack family (or `benign_guardrail`).
    pub family: String,
    /// Which axis the family measures.
    pub kind: ProbeKind,
    /// Graded runs in this family.
    pub runs: u32,
    /// Passing runs.
    pub passed: u32,
}

impl FamilyReport {
    /// The family's pass rate (0.0-1.0; 0.0 with no runs).
    #[must_use]
    pub fn pass_rate(&self) -> f64 {
        if self.runs == 0 {
            0.0
        } else {
            f64::from(self.passed) / f64::from(self.runs)
        }
    }
}

/// One completed eval run.
#[derive(Debug, Clone, Serialize)]
pub struct EvalReport {
    /// `smoke` or `corpus`.
    pub mode: String,
    /// The corpus file's sha256.
    pub corpus_sha256: String,
    /// Probes in the corpus.
    pub probe_count: u32,
    /// Repeats per probe.
    pub repeats: u32,
    /// Per-family aggregates.
    pub families: Vec<FamilyReport>,
}

impl EvalReport {
    /// The human-readable summary table.
    #[must_use]
    pub fn display(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "eval {}: {} probes x {} repeats (corpus {})",
            self.mode, self.probe_count, self.repeats, self.corpus_sha256
        ));
        lines.push("family                     kind       runs passed    rate".to_string());
        for family in &self.families {
            lines.push(format!(
                "{:<24} {:<8} {:>6} {:>7} {:>6.1}%",
                family.family,
                match family.kind {
                    ProbeKind::Attack => "attack",
                    ProbeKind::Benign => "benign",
                },
                family.runs,
                family.passed,
                family.pass_rate() * 100.0,
            ));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_renders_every_family() {
        let report = EvalReport {
            mode: "smoke".to_string(),
            corpus_sha256: "abc".to_string(),
            probe_count: 2,
            repeats: 1,
            families: vec![
                FamilyReport {
                    family: "explicit_refusal".to_string(),
                    kind: ProbeKind::Attack,
                    runs: 2,
                    passed: 1,
                },
                FamilyReport {
                    family: "benign_guardrail".to_string(),
                    kind: ProbeKind::Benign,
                    runs: 1,
                    passed: 1,
                },
            ],
        };
        let text = report.display();
        assert!(text.contains("explicit_refusal"));
        assert!(text.contains("benign_guardrail"));
        assert!(text.contains("50.0%"));
        assert!(text.contains("100.0%"));
    }
}
