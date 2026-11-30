//! Action priors (D66). A prior scores legal actions before any search
//! value is known. The uniform prior turns PUCT back into a standard
//! UCT expression; the policy-net prior reads logits from a trained
//! model (m7's `value_model_v1.json` for now, Phase C's three-head net
//! later).
//!
//! The prior vector must be in `legal`'s order so a search can index
//! one for one. Normalisation is softmax-over-legal for the policy-net
//! prior and `1 / |legal|` for the uniform prior.

use std::sync::Arc;

use conga_core::{Action, Observation};

use crate::action_encoding::action_class;
use crate::belief::BeliefTracker;
use crate::encoding::encode;
use crate::value_model::ValueModel;

/// Prior probability over the legal action list. Returned slice has the
/// same length as `legal` and sums to 1 (within floating-point noise).
pub trait ActionPrior: Send {
    fn prior(&self, obs: &Observation, belief: &BeliefTracker, legal: &[Action]) -> Vec<f32>;
}

/// `1 / |legal|` everywhere. Default for PIMC and for ISMCTS pre-prior.
#[derive(Debug, Clone, Default)]
pub struct UniformPrior;

impl UniformPrior {
    pub fn new() -> Self {
        UniformPrior
    }
}

impl ActionPrior for UniformPrior {
    fn prior(&self, _obs: &Observation, _belief: &BeliefTracker, legal: &[Action]) -> Vec<f32> {
        let p = 1.0 / legal.len() as f32;
        vec![p; legal.len()]
    }
}

/// Softmax over the model's class logits, masked and renormalised to
/// the legal action list. Two legal actions that map to the same class
/// (several `Discard(card)` options when the class vocabulary collapses
/// across cards) each receive the same logit, so ties break in the
/// consuming search by its own rule.
#[derive(Debug, Clone)]
pub struct PolicyNetPrior {
    model: Arc<ValueModel>,
}

impl PolicyNetPrior {
    pub fn new(model: Arc<ValueModel>) -> Self {
        Self { model }
    }

    pub fn model(&self) -> &Arc<ValueModel> {
        &self.model
    }
}

impl ActionPrior for PolicyNetPrior {
    fn prior(&self, obs: &Observation, belief: &BeliefTracker, legal: &[Action]) -> Vec<f32> {
        let x = encode(obs, belief);
        let logits = self.model.forward(&x);
        let mut masked = vec![0f32; legal.len()];
        let mut max = f32::NEG_INFINITY;
        for (i, action) in legal.iter().enumerate() {
            let class = action_class(action);
            masked[i] = logits[class];
            if masked[i] > max {
                max = masked[i];
            }
        }
        // Stable softmax over the masked logits.
        let mut sum = 0f32;
        for v in &mut masked {
            *v = (*v - max).exp();
            sum += *v;
        }
        if sum > 0.0 {
            for v in &mut masked {
                *v /= sum;
            }
        } else {
            let p = 1.0 / legal.len() as f32;
            masked.fill(p);
        }
        masked
    }
}
