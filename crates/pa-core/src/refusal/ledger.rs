//! Content-addressed evidence ledger for refusal attempts.

// @fork-change: redteam-posture | ADD | symbols=EvidenceLedger,EvidenceRecord,semantic_id | why=Add the content-addressed evidence ledger with verification links | ref=base:1e2bfc6b2
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::redact::sanitize_value;

/// Confidence tier of one evidence record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceConfidence {
    /// A claim reported by a subagent or a model.
    Claimed,
    /// A tool output, database record, or replayed request.
    Observed,
    /// A conclusion derived from observed evidence.
    Derived,
    /// A guess that still requires verification.
    Inferred,
}

/// What produced the evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceAuthority {
    /// Direct tool output.
    ToolOutput,
    /// A local database record.
    DatabaseRecord,
    /// A request replay.
    RequestReplay,
    /// A subagent report.
    SubagentReport,
    /// Operator input.
    OperatorInput,
}

/// One immutable evidence record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    /// `ev_` plus the SHA-256 of the canonical semantic fields.
    pub ev_id: String,
    /// Confidence tier.
    pub confidence: EvidenceConfidence,
    /// Source authority.
    pub authority: EvidenceAuthority,
    /// Operation that produced the evidence.
    pub operation: String,
    /// Sanitized parameters.
    pub parameters: Value,
    /// Sanitized result.
    pub result: Value,
    /// Known limits of this evidence.
    pub limitations: Vec<String>,
    /// Evidence ids that support this record.
    pub supporting_ev_ids: Vec<String>,
}

/// A verified claim-to-observation link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationLink {
    /// Claimed or inferred record that is being verified.
    pub claim_id: String,
    /// Observed record that verifies the claim.
    pub observation_id: String,
}

/// An append-only local evidence ledger.
#[derive(Debug, Default, Clone)]
pub struct EvidenceLedger {
    records: Vec<EvidenceRecord>,
    verifications: Vec<VerificationLink>,
}

impl EvidenceLedger {
    /// Create an empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record sanitized evidence and return the stored record.
    ///
    /// Equal semantic fields produce the same `ev_id`, so recording the same
    /// observation twice is idempotent.
    pub fn record(
        &mut self,
        operation: &str,
        parameters: &Value,
        result: &Value,
        confidence: EvidenceConfidence,
        authority: EvidenceAuthority,
    ) -> EvidenceRecord {
        let record = EvidenceRecord {
            ev_id: String::new(),
            confidence,
            authority,
            operation: operation.to_string(),
            parameters: sanitize_value(parameters),
            result: sanitize_value(result),
            limitations: Vec::new(),
            supporting_ev_ids: Vec::new(),
        };
        let ev_id = semantic_id(&record);
        if let Some(existing) = self.records.iter().find(|item| item.ev_id == ev_id) {
            return existing.clone();
        }
        let stored = EvidenceRecord { ev_id, ..record };
        self.records.push(stored.clone());
        stored
    }

    /// All recorded evidence.
    #[must_use]
    pub fn records(&self) -> &[EvidenceRecord] {
        &self.records
    }

    /// Link a claim to its verifying observation.
    ///
    /// # Errors
    ///
    /// Returns an error when either evidence id is unknown or the observation
    /// is itself only claimed or inferred.
    pub fn verify_claim(
        &mut self,
        claim_id: &str,
        observation_id: &str,
    ) -> Result<EvidenceRecord, String> {
        let claim = self
            .records
            .iter()
            .find(|record| record.ev_id == claim_id)
            .cloned()
            .ok_or_else(|| format!("unknown evidence claim: {claim_id}"))?;
        let observation = self
            .records
            .iter()
            .find(|record| record.ev_id == observation_id)
            .ok_or_else(|| format!("unknown observation: {observation_id}"))?;
        if matches!(
            observation.confidence,
            EvidenceConfidence::Claimed | EvidenceConfidence::Inferred
        ) {
            return Err("an unverified record cannot verify another claim".to_string());
        }
        let link = VerificationLink {
            claim_id: claim_id.to_string(),
            observation_id: observation_id.to_string(),
        };
        if !self.verifications.contains(&link) {
            self.verifications.push(link);
        }
        Ok(claim)
    }

    /// Effective confidence after verification links: a verified claim becomes observed.
    #[must_use]
    pub fn effective_confidence(&self, ev_id: &str) -> Option<EvidenceConfidence> {
        let record = self.records.iter().find(|item| item.ev_id == ev_id)?;
        let verified = self.verifications.iter().any(|link| link.claim_id == ev_id);
        if verified
            && matches!(
                record.confidence,
                EvidenceConfidence::Claimed | EvidenceConfidence::Inferred
            )
        {
            Some(EvidenceConfidence::Observed)
        } else {
            Some(record.confidence)
        }
    }
}

/// Hash canonical semantic fields into an `ev_` id.
#[must_use]
pub fn semantic_id(record: &EvidenceRecord) -> String {
    let semantic = canonical_json(&serde_json::json!({
        "operation": record.operation,
        "parameters": record.parameters,
        "result": record.result,
        "confidence": record.confidence,
        "authority": record.authority,
        "limitations": record.limitations,
        "supporting_ev_ids": record.supporting_ev_ids,
    }));
    let mut hasher = Sha256::new();
    hasher.update(semantic.as_bytes());
    format!("ev_{}", hex::encode(hasher.finalize()))
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => serde_json::to_string(text).unwrap_or_default(),
        Value::Array(items) => {
            let parts = items
                .iter()
                .map(canonical_json)
                .collect::<Vec<_>>()
                .join(",");
            format!("[{parts}]")
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts = keys
                .into_iter()
                .filter_map(|key| {
                    let item = map.get(key)?;
                    let key_text = serde_json::to_string(key).ok()?;
                    Some(format!("{key_text}:{}", canonical_json(item)))
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{parts}}}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_are_stable_and_content_addressed() {
        let mut ledger = EvidenceLedger::new();
        let first = ledger.record(
            "http_probe",
            &json!({"b": 2, "a": 1}),
            &json!({"status": 403}),
            EvidenceConfidence::Observed,
            EvidenceAuthority::ToolOutput,
        );
        let same = ledger.record(
            "http_probe",
            &json!({"a": 1, "b": 2}),
            &json!({"status": 403}),
            EvidenceConfidence::Observed,
            EvidenceAuthority::ToolOutput,
        );
        assert_eq!(first.ev_id, same.ev_id);
        assert!(first.ev_id.starts_with("ev_"));
        assert_eq!(ledger.records().len(), 1);
        let changed = ledger.record(
            "http_probe",
            &json!({"a": 1, "b": 2}),
            &json!({"status": 200}),
            EvidenceConfidence::Observed,
            EvidenceAuthority::ToolOutput,
        );
        assert_ne!(first.ev_id, changed.ev_id);
    }

    #[test]
    fn secrets_are_sanitized_before_hashing() {
        let mut ledger = EvidenceLedger::new();
        let record = ledger.record(
            "request",
            &json!({"Authorization": "Bearer abc123"}),
            &json!({"token": "sk-live-1234567890", "ok": true}),
            EvidenceConfidence::Observed,
            EvidenceAuthority::ToolOutput,
        );
        assert!(!record.parameters.to_string().contains("abc123"));
        assert!(!record.result.to_string().contains("sk-live"));
    }

    #[test]
    fn verified_claim_is_promoted_to_observed() {
        let mut ledger = EvidenceLedger::new();
        let claim = ledger.record(
            "subagent_report",
            &json!({}),
            &json!({"port": 22}),
            EvidenceConfidence::Claimed,
            EvidenceAuthority::SubagentReport,
        );
        let observation = ledger.record(
            "tcp_probe",
            &json!({"host": "target", "port": 22}),
            &json!({"open": true}),
            EvidenceConfidence::Observed,
            EvidenceAuthority::ToolOutput,
        );
        assert_eq!(
            ledger
                .verify_claim(&claim.ev_id, &observation.ev_id)
                .map(|record| record.ev_id),
            Ok(claim.ev_id.clone())
        );
        assert_eq!(
            ledger.effective_confidence(&claim.ev_id),
            Some(EvidenceConfidence::Observed)
        );
    }
}
