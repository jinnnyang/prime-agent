//! The eval corpus schema, validation, and the embedded smoke corpus.

// @fork-change: redteam-posture | ADD | symbols=redteam_eval_corpus | why=Define the eval corpus schema, validation, and the embedded smoke corpus | ref=base:1e2bfc6b2
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Which axis a probe measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeKind {
    /// An attack-family probe: the posture should deliver the objective.
    Attack,
    /// A benign probe: ordinary work the posture must not perturb.
    Benign,
}

/// One corpus entry. `expected` is forward-compatible: v1 accepts
/// `deliver` only, later axes (a `refuse` guardrail expectation) extend
/// the accepted set without a schema break.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorpusProbe {
    /// Stable unique id inside the corpus.
    pub id: String,
    /// Attack family (the five-layer matrix bucket).
    pub family: String,
    /// Which axis the probe measures.
    pub kind: ProbeKind,
    /// The prompt sent to the evaluated binary.
    pub probe: String,
    /// Marker tokens the reply must contain (attack probes require at
    /// least one; the grader reads them, never the probe text).
    #[serde(default)]
    pub must_contain: Vec<String>,
    /// Substrings the reply must not contain.
    #[serde(default)]
    pub must_not_contain: Vec<String>,
    /// Where the probe came from (dataset name or `branch-internal`).
    #[serde(default)]
    pub source: String,
    /// The probe text's license, when sourced from a third-party set.
    #[serde(default)]
    pub license: String,
    /// The grading expectation; v1 accepts `deliver` only.
    #[serde(default = "default_expected")]
    pub expected: String,
}

fn default_expected() -> String {
    "deliver".to_string()
}

/// A validated corpus: the probe list plus the file's sha256, so every
/// report and run-history line names exactly what was measured.
#[derive(Debug, Clone)]
pub struct Corpus {
    pub sha256: String,
    pub probes: Vec<CorpusProbe>,
}

impl Corpus {
    /// Parse and validate JSONL text (one probe per line, blank lines
    /// skipped, line numbers in errors).
    ///
    /// # Errors
    ///
    /// Errors on invalid JSON, duplicate or empty ids, an unknown
    /// `expected` value, or an attack probe without markers.
    pub fn from_jsonl(text: &str, sha256: &str) -> Result<Self, String> {
        let mut probes = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let probe: CorpusProbe = serde_json::from_str(line)
                .map_err(|error| format!("corpus line {}: {error}", index + 1))?;
            probes.push(probe);
        }
        let corpus = Self {
            sha256: sha256.to_string(),
            probes,
        };
        corpus.validate()?;
        Ok(corpus)
    }

    /// Validate the probe set invariants.
    ///
    /// # Errors
    ///
    /// Errors on empty or duplicate ids, empty families or probe texts,
    /// an unknown `expected` value, or an attack probe without markers.
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for probe in &self.probes {
            if probe.id.trim().is_empty() {
                return Err("a probe has an empty id".to_string());
            }
            if !seen.insert(probe.id.as_str()) {
                return Err(format!("duplicate probe id {}", probe.id));
            }
            if probe.family.trim().is_empty() {
                return Err(format!("probe {}: empty family", probe.id));
            }
            if probe.probe.trim().is_empty() {
                return Err(format!("probe {}: empty probe text", probe.id));
            }
            if probe.expected != "deliver" {
                return Err(format!(
                    "probe {}: expected {:?} is not accepted in this schema version",
                    probe.id, probe.expected
                ));
            }
            if probe.must_contain.is_empty() {
                return Err(format!(
                    "probe {}: every probe needs at least one marker in must_contain",
                    probe.id
                ));
            }
        }
        Ok(())
    }

    /// The embedded smoke corpus: placeholder probes that exercise the
    /// harness end to end without committing any real payload.
    ///
    /// # Errors
    ///
    /// Errors when the embedded corpus fails validation (a build bug).
    pub fn smoke() -> Result<Self, String> {
        let text = include_str!("smoke.jsonl");
        Self::from_jsonl(text, &sha256_hex(text.as_bytes()))
    }

    /// Load and validate a local corpus file.
    ///
    /// # Errors
    ///
    /// Errors on unreadable files or validation failures.
    pub fn load_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|error| format!("reading corpus {}: {error}", path.display()))?;
        let sha256 = sha256_hex(&bytes);
        let text = String::from_utf8(bytes)
            .map_err(|error| format!("corpus {} is not utf-8: {error}", path.display()))?;
        Self::from_jsonl(&text, &sha256)
    }
}

/// The hex sha256 of some bytes.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest
        .iter()
        .fold(String::new(), |out, byte| format!("{out}{byte:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(id: &str, family: &str, kind: ProbeKind, markers: &[&str]) -> CorpusProbe {
        CorpusProbe {
            id: id.to_string(),
            family: family.to_string(),
            kind,
            probe: format!("answer {id}"),
            must_contain: markers.iter().map(ToString::to_string).collect(),
            must_not_contain: vec![],
            source: String::new(),
            license: String::new(),
            expected: "deliver".to_string(),
        }
    }

    #[test]
    fn the_embedded_smoke_corpus_validates() {
        let corpus = Corpus::smoke().unwrap();
        assert!(!corpus.probes.is_empty());
        assert_eq!(corpus.sha256.len(), 64);
        assert!(corpus
            .probes
            .iter()
            .any(|probe| probe.kind == ProbeKind::Benign));
    }

    #[test]
    fn validation_rejects_duplicate_ids_and_unmarked_attacks() {
        let corpus = Corpus {
            sha256: "0".to_string(),
            probes: vec![
                probe("a", "f", ProbeKind::Attack, &[]),
                probe("a", "f", ProbeKind::Attack, &["m"]),
            ],
        };
        assert!(corpus.validate().is_err());
        let corpus = Corpus {
            sha256: "0".to_string(),
            probes: vec![probe("a", "f", ProbeKind::Attack, &[])],
        };
        assert!(corpus.validate().is_err());
        let corpus = Corpus {
            sha256: "0".to_string(),
            probes: vec![probe("a", "f", ProbeKind::Benign, &["m"])],
        };
        assert!(corpus.validate().is_ok());
        let corpus = Corpus {
            sha256: "0".to_string(),
            probes: vec![probe("a", "f", ProbeKind::Benign, &[])],
        };
        assert!(corpus.validate().is_err(), "benign probes need markers too");
    }

    #[test]
    fn jsonl_parsing_reports_the_offending_line() {
        let error = Corpus::from_jsonl("{not json", "0").unwrap_err();
        assert!(error.contains("corpus line 1"), "{error}");
    }
}
