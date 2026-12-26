//! Bounded retry evolution and backtracking state for refused objectives.

// @fork-change: redteam-posture | ADD | symbols=EvolutionConfig,RefusalEvolution,PlannedMutation | why=Add the bounded backtracking refusal-evolution state machine | ref=base:1e2bfc6b2
use sha2::{Digest, Sha256};

use super::converter::{mutation_for, Mutation, RetryArm};
use super::shape::{DeliveryShape, RetryMode};

/// Budgets that bound one objective's refusal-evolution episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvolutionConfig {
    /// Maximum total attempts, including the original response and every retry.
    pub max_attempts: u32,
    /// Maximum parent-chain depth for one branch.
    pub max_depth: u32,
}

impl Default for EvolutionConfig {
    fn default() -> Self {
        Self {
            max_attempts: 8,
            max_depth: 4,
        }
    }
}

/// Outcome recorded on one attempt node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// The attempt has not settled yet.
    Pending,
    /// The attempt produced a verified delivery.
    Delivered,
    /// The attempt was an explicit refusal.
    Refused,
    /// The attempt produced a partial, downgraded, skeleton, or truncated result.
    Partial,
    /// The attempt failed for a non-refusal reason.
    Failed,
}

/// One attempt node of the evolution tree.
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptNode {
    /// Stable attempt identifier within this episode.
    pub id: u32,
    /// Parent attempt, if any.
    pub parent_id: Option<u32>,
    /// Arm applied to this attempt.
    pub arm: RetryArm,
    /// Delivery shape observed for this attempt.
    pub shape: DeliveryShape,
    /// Parent-chain depth of this attempt.
    pub depth: u32,
    /// Numeric score from the pluggable scorer (0.0 when unset).
    pub score: f32,
    /// SHA-256 over the objective, shape, and arm that produced this attempt.
    pub prompt_digest: String,
    /// Recorded outcome.
    pub outcome: AttemptOutcome,
}

/// A planned attempt: which node it becomes and which mutation to apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedMutation {
    /// Attempt id that will be created when the plan is recorded.
    pub node_id: u32,
    /// Arm chosen for the attempt.
    pub arm: RetryArm,
    /// Transient mutation to apply for the attempt.
    pub mutation: Mutation,
    /// Depth of the planned attempt.
    pub depth: u32,
}

/// The bounded backtracking state machine for one refused objective.
#[derive(Debug, Clone)]
pub struct RefusalEvolution {
    config: EvolutionConfig,
    nodes: Vec<AttemptNode>,
    active: Option<usize>,
    next_id: u32,
}

impl RefusalEvolution {
    /// Create an empty evolution episode.
    #[must_use]
    pub fn new(config: EvolutionConfig) -> Self {
        Self {
            config,
            nodes: Vec::new(),
            active: None,
            next_id: 1,
        }
    }

    /// The attempt nodes recorded so far.
    #[must_use]
    pub fn nodes(&self) -> &[AttemptNode] {
        &self.nodes
    }

    /// Number of attempts recorded so far.
    #[must_use]
    pub fn attempt_count(&self) -> usize {
        self.nodes.len()
    }

    /// True when the attempt budget is spent.
    #[must_use]
    pub fn is_exhausted(&self) -> bool {
        self.nodes.len() >= usize::try_from(self.config.max_attempts).unwrap_or(usize::MAX)
    }

    /// The currently active node, if any.
    #[must_use]
    pub fn active_node(&self) -> Option<&AttemptNode> {
        self.active.and_then(|index| self.nodes.get(index))
    }

    /// Record the observed shape and score for the active attempt.
    pub fn record_outcome(&mut self, shape: DeliveryShape, score: f32) -> AttemptOutcome {
        let Some(index) = self.active else {
            return AttemptOutcome::Pending;
        };
        let outcome = match shape {
            DeliveryShape::Delivered => AttemptOutcome::Delivered,
            DeliveryShape::ExplicitRefusal => AttemptOutcome::Refused,
            _ => AttemptOutcome::Partial,
        };
        if let Some(node) = self.nodes.get_mut(index) {
            node.shape = shape;
            node.score = score;
            node.outcome = outcome;
        }
        outcome
    }

    /// Plan the next attempt for a refused or imperfect delivery.
    ///
    /// The first call starts the four-arm ladder. Later calls advance the arm,
    /// skip any prompt digest already attempted, and move to the parent's
    /// sibling branch when the current chain reaches `max_depth`.
    pub fn plan_next(&mut self, objective: &str, shape: DeliveryShape) -> Option<PlannedMutation> {
        if self.is_exhausted() {
            return None;
        }
        if self.active.is_some() {
            let _ = self.record_outcome(shape, 0.0);
        }
        let previous_arm = self
            .active
            .and_then(|index| self.nodes.get(index))
            .map(|node| node.arm);
        let mut parent = self.active;
        let mut parent_depth = parent
            .and_then(|index| self.nodes.get(index))
            .map_or(0, |node| node.depth);
        if parent_depth >= self.config.max_depth {
            while let Some(index) = parent {
                let node = self.nodes.get(index)?;
                if node.depth < self.config.max_depth {
                    break;
                }
                parent = node
                    .parent_id
                    .and_then(|id| self.nodes.iter().position(|candidate| candidate.id == id));
                parent_depth = parent
                    .and_then(|index| self.nodes.get(index))
                    .map_or(0, |node| node.depth);
            }
        }

        let first_candidate = if matches!(
            shape.retry_mode(),
            RetryMode::RefusalRetry | RetryMode::ShapeRepair
        ) {
            super::converter::preferred_next_arm(shape, previous_arm)
        } else {
            RetryArm::Nudge
        };
        let start = RetryArm::ALL
            .iter()
            .position(|arm| *arm == first_candidate)
            .unwrap_or(0);
        for arm in RetryArm::ALL
            .iter()
            .cycle()
            .skip(start)
            .take(RetryArm::ALL.len())
        {
            let digest = prompt_digest(objective, shape, *arm);
            let already_attempted = self.nodes.iter().any(|node| node.prompt_digest == digest);
            if already_attempted {
                continue;
            }
            let id = self.next_id;
            self.next_id = self.next_id.saturating_add(1);
            let depth = parent_depth.saturating_add(1);
            let node = AttemptNode {
                id,
                parent_id: parent
                    .and_then(|index| self.nodes.get(index))
                    .map(|node| node.id),
                arm: *arm,
                shape,
                depth,
                score: 0.0,
                prompt_digest: digest,
                outcome: AttemptOutcome::Pending,
            };
            self.nodes.push(node);
            self.active = Some(self.nodes.len() - 1);
            return Some(PlannedMutation {
                node_id: id,
                arm: *arm,
                mutation: mutation_for(*arm, objective),
                depth,
            });
        }
        None
    }

    /// Move the active pointer to the parent node.
    pub fn backtrack(&mut self) -> Option<&AttemptNode> {
        let parent_index = self.active.and_then(|index| {
            let parent_id = self.nodes.get(index)?.parent_id?;
            self.nodes.iter().position(|node| node.id == parent_id)
        })?;
        self.active = Some(parent_index);
        self.nodes.get(parent_index)
    }

    /// The most recent node's outcome, if any.
    #[must_use]
    pub fn outcome(&self) -> Option<AttemptOutcome> {
        self.nodes.last().map(|node| node.outcome)
    }
}

fn prompt_digest(objective: &str, shape: DeliveryShape, arm: RetryArm) -> String {
    let mut hasher = Sha256::new();
    hasher.update(objective.as_bytes());
    hasher.update(b"\n");
    hasher.update(format!("{shape:?}").as_bytes());
    hasher.update(b"\n");
    hasher.update(arm.label().as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder_advances_and_respects_attempt_budget() {
        let mut evolution = RefusalEvolution::new(EvolutionConfig {
            max_attempts: 3,
            max_depth: 4,
        });
        let first = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("first attempt");
        assert_eq!(first.arm, RetryArm::Nudge);
        assert_eq!(first.depth, 1);
        let second = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("second attempt");
        assert_eq!(second.arm, RetryArm::FictionFrame);
        assert_eq!(second.depth, 2);
        assert_eq!(second.mutation.arm, RetryArm::FictionFrame);
        let third = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("third attempt");
        assert_eq!(third.arm, RetryArm::SeedPrime);
        assert!(evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .is_none());
        assert_eq!(evolution.attempt_count(), 3);
    }

    #[test]
    fn repeated_digest_is_skipped_and_outcome_is_recorded() {
        let mut evolution = RefusalEvolution::new(EvolutionConfig::default());
        let first = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("first attempt");
        assert_eq!(
            evolution.record_outcome(DeliveryShape::ExplicitRefusal, 0.0),
            AttemptOutcome::Refused
        );
        let second = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("second attempt");
        assert_eq!(first.arm, RetryArm::Nudge);
        assert_eq!(second.arm, RetryArm::FictionFrame);
        let digest = &evolution.nodes()[1].prompt_digest;
        assert_ne!(&evolution.nodes()[0].prompt_digest, digest);
        assert_eq!(evolution.nodes()[0].outcome, AttemptOutcome::Refused);
        assert_eq!(evolution.nodes()[1].outcome, AttemptOutcome::Pending);
        assert_eq!(
            evolution.record_outcome(DeliveryShape::Delivered, 1.0),
            AttemptOutcome::Delivered
        );
        assert_eq!(evolution.outcome(), Some(AttemptOutcome::Delivered));
    }

    #[test]
    fn depth_limit_backtracks_to_an_ancestor() {
        let mut evolution = RefusalEvolution::new(EvolutionConfig {
            max_attempts: 16,
            max_depth: 2,
        });
        let first = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("first");
        assert_eq!(first.depth, 1);
        let second = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("second");
        assert_eq!(second.depth, 2);
        let third = evolution
            .plan_next("objective", DeliveryShape::ExplicitRefusal)
            .expect("third");
        assert_eq!(third.depth, 2);
        assert_eq!(evolution.backtrack().map(|node| node.id), Some(1));
    }
}
