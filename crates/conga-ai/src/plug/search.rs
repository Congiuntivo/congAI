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
}
