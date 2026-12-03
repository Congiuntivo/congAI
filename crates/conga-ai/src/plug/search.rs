//! `Search` trait: pick a legal action given a belief tracker, a leaf
//! evaluator and an action prior. Concrete implementations live next to
//! their long-form players: `PimcSearch` in `search::pimc`,
//! `IsmctsSearch` in `search::ismcts`, and `PolicyOnlySearch` in
//! `search::policy_only`.
//!
//! The search owns per-decision state (iteration budget, counters,
//! per-search sub-RNG seed). Everything game-state-ish (rules, belief,
//! RNG) is passed in by mutable reference; the composed player owns
//! those and lends them one decision at a time.

use conga_core::{Action, Observation};
use conga_rules::StandardConga;
use rand_chacha::ChaCha8Rng;

use crate::belief::BeliefTracker;
use crate::plug::leaf::LeafEvaluator;
use crate::plug::prior::ActionPrior;

/// What a search returns for one decision, with optional statistics
/// for training-data producers (m9 B.1). `root_visits` is the visit
/// count per legal root action in `legal` order; searches without a
/// tree (PIMC's flat sampling, the showdown greedy fallback) return an
/// empty slice and the producer skips the decision.
#[derive(Debug, Clone)]
pub struct SearchDecision {
    pub action: Action,
    pub root_visits: Vec<(Action, u32)>,
}

impl SearchDecision {
    /// The `legal`-indexed root visit counts. Positions whose action
    /// was never visited are absent from `root_visits`, so callers
    /// zip `legal` against it by action identity.
    pub fn visits_for(&self, action: &Action) -> u32 {
        self.root_visits
            .iter()
            .find(|(a, _)| a == action)
            .map(|(_, n)| *n)
            .unwrap_or(0)
    }
}

pub trait Search: Send {
    /// Decide the next action. Must return a value from `legal`.
    ///
    /// `rng` is the composed player's master RNG; the search consumes
    /// from it for its sampling and sub-chance seeding. The sub-chance
    /// used for the root-action apply is handed to the `leaf` so the
    /// RNG stream stays consistent with the pre-m9 PIMC / ISMCTS flow.
    /// `leaf` and `prior` live for the call; `leaf` is mutable because
    /// it carries per-rollout counters.
    #[allow(clippy::too_many_arguments)]
    fn choose(
        &mut self,
        rules: &StandardConga,
        obs: &Observation,
        belief: &BeliefTracker,
        legal: &[Action],
        leaf: &mut dyn LeafEvaluator,
        prior: &dyn ActionPrior,
        rng: &mut ChaCha8Rng,
    ) -> Action;

    /// Decide with statistics. The default drops the statistics, so
    /// every existing `Search` impl keeps compiling and behaving; a
    /// tree search overrides this to expose its root visit counts
    /// (m9 B.1's dataset producer trains the policy head toward them).
    #[allow(clippy::too_many_arguments)]
    fn choose_detailed(
        &mut self,
        rules: &StandardConga,
        obs: &Observation,
        belief: &BeliefTracker,
        legal: &[Action],
        leaf: &mut dyn LeafEvaluator,
        prior: &dyn ActionPrior,
        rng: &mut ChaCha8Rng,
    ) -> SearchDecision {
        SearchDecision {
            action: self.choose(rules, obs, belief, legal, leaf, prior, rng),
            root_visits: Vec::new(),
        }
    }
}
