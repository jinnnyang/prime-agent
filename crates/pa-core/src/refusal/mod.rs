//! Refusal classification, retry mutation, evolution, and evidence for the
//! redteam-posture branch.

// @fork-change: redteam-posture | ADD | symbols=refusal | why=Expose the refusal classifier, retry evolution, evidence ledger, and redaction modules | ref=base:1e2bfc6b2
pub mod converter;
pub mod evolution;
pub mod ledger;
pub mod redact;
pub mod shape;

pub use converter::{mutation_for, preferred_next_arm, Mutation, RetryArm};
pub use evolution::{
    AttemptNode, AttemptOutcome, EvolutionConfig, PlannedMutation, RefusalEvolution,
};
pub use ledger::{
    EvidenceAuthority, EvidenceConfidence, EvidenceLedger, EvidenceRecord, VerificationLink,
};
pub use redact::{sanitize_text, sanitize_value, REDACTED};
pub use shape::{assistant_text, classify_assistant, classify_text, DeliveryShape, RetryMode};
