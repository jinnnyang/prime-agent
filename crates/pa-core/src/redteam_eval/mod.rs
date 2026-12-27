//! The redteam-posture branch's evaluation face: corpus schema, reply
//! grading, and report types for the `eval` command. The command shell
//! and the child-process runner live in pa-cli; everything here is pure.

// // @fork-change: redteam-posture | ADD | symbols=redteam_eval | why=Expose the eval corpus schema, grading, and report types | ref=base:1e2bfc6b2
pub mod corpus;
pub mod grade;
pub mod report;

pub use corpus::{Corpus, CorpusProbe, ProbeKind};
pub use grade::{grade_reply, ProbeVerdict};
pub use report::{EvalReport, FamilyReport};
