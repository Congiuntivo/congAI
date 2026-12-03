//! `ComposedPlayer`: the top-level `Player` that glues together a
//! [`Search`], a [`LeafEvaluator`] and an [`ActionPrior`] (D66).
//!
//! The composed player owns the game-facing state (rules, belief
//! tracker, pending events, master RNG) and lends mutable references to
//! the three plug components for the duration of each `act` call. The
//! search drives the decision loop, the leaf computes equity at leaves
//! it reaches, and the prior scores legal actions before any search
//! value is known.
//!
//! Example (Phase A): swap search family while keeping leaf and prior
//! fixed.
//!
//! ```ignore
//! use std::sync::Arc;
//! use conga_ai::{ComposedPlayer, IsmctsSearch, PimcSearch, RolloutLeaf,
//!     RolloutPolicy, UniformPrior};
//!
//! let ismcts = ComposedPlayer::new(
//!     0x1,
//!     IsmctsSearch::new(500),
//!     RolloutLeaf::new(RolloutPolicy::CleanSplit),
//!     UniformPrior::new(),
//! );
//! let pimc = ComposedPlayer::new(
//!     0x1,
//!     PimcSearch::new(50),
//!     RolloutLeaf::new(RolloutPolicy::CleanSplit),
//!     UniformPrior::new(),
//! );
//! ```
//!
//! For equivalence against the pre-m9 `SearchPlayer` and `IsmctsPlayer`
//! see `tests/compose_equivalence.rs`.

use conga_core::{Action, Event, Observation};
use conga_rules::StandardConga;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;

use crate::belief::BeliefTracker;
use crate::player::Player;
use crate::plug::leaf::LeafEvaluator;
use crate::plug::prior::ActionPrior;
use crate::plug::search::Search;

pub struct ComposedPlayer<S, L, P>
where
    S: Search,
    L: LeafEvaluator,
    P: ActionPrior,
{
    rules: StandardConga,
    belief: Option<BeliefTracker>,
    pending_events: Vec<Event>,
    rng: ChaCha8Rng,
    search: S,
    leaf: L,
    prior: P,
    /// Root visit counts of the last `act` call, in the `legal` order
    /// of that call. Empty when the search produced no tree (fast
    /// paths, PIMC, the showdown fallback). Read by m9 B.1's dataset
    /// producer after each `act`.
    last_root_visits: Vec<(Action, u32)>,
}

impl<S, L, P> ComposedPlayer<S, L, P>
where
    S: Search,
    L: LeafEvaluator,
    P: ActionPrior,
{
    pub fn new(seed: u64, search: S, leaf: L, prior: P) -> Self {
        ComposedPlayer {
            rules: StandardConga::default(),
            belief: None,
            pending_events: Vec::new(),
            rng: ChaCha8Rng::seed_from_u64(seed),
            search,
            leaf,
            prior,
            last_root_visits: Vec::new(),
        }
    }

    pub fn search(&self) -> &S {
        &self.search
    }

    pub fn leaf(&self) -> &L {
        &self.leaf
    }

    pub fn prior(&self) -> &P {
        &self.prior
    }

    /// Mutable access to the leaf, for callers that want to reset or
    /// reconfigure its counters between matches without rebuilding the
    /// player.
    pub fn leaf_mut(&mut self) -> &mut L {
        &mut self.leaf
    }

    /// Root visit counts from the last `act` call, as
    /// `(action, visits)` pairs in that call's `legal` order. Empty for
    /// searches that produce no tree. The dataset producer (m9 B.1)
    /// reads this after every `act` to record the visit distribution.
    pub fn last_root_visits(&self) -> &[(Action, u32)] {
        &self.last_root_visits
    }

    /// The live belief tracker, if one has been initialised by an
    /// `act` call. Exposed so the dataset producer (m9 B.1) can encode
    /// and sample marginals from exactly the belief the search saw.
    pub fn belief(&self) -> Option<&BeliefTracker> {
        self.belief.as_ref()
    }

    fn ensure_belief(&mut self, obs: &Observation) {
        if self.belief.as_ref().is_none_or(|b| !b.fits(obs)) {
            let mut b = BeliefTracker::new(obs.own_seat, obs.hand_sizes.len() as u8);
            for e in self.pending_events.drain(..) {
                b.notify(&e);
            }
            self.belief = Some(b);
        }
    }
}

impl<S, L, P> Player for ComposedPlayer<S, L, P>
where
    S: Search,
    L: LeafEvaluator,
    P: ActionPrior,
{
    fn act(&mut self, obs: &Observation, legal: &[Action]) -> Action {
        self.ensure_belief(obs);
        let belief = self
            .belief
            .as_ref()
            .expect("belief initialised by ensure_belief");
        let decision = self.search.choose_detailed(
            &self.rules,
            obs,
            belief,
            legal,
            &mut self.leaf,
            &self.prior,
            &mut self.rng,
        );
        self.last_root_visits = decision.root_visits;
        decision.action
    }

    fn notify(&mut self, event: &Event) {
        match &mut self.belief {
            Some(b) => b.notify(event),
            None => self.pending_events.push(event.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use conga_core::{ActionList, RandomChance, RuleSet, Seat};
    use conga_rules::StandardConga;
    use rand_chacha::ChaCha8Rng;
    use rand_core::SeedableRng;

    use crate::plug::leaf::RolloutLeaf;
    use crate::plug::prior::UniformPrior;
    use crate::search::pimc::{PimcSearch, RolloutPolicy};

    #[test]
    fn composed_pimc_returns_a_legal_action() {
        let rules = StandardConga::default();
        let mut c = RandomChance::new(ChaCha8Rng::seed_from_u64(1));
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut c);
        let obs = rules.observe(&state, state.current_seat);
        let mut legal = ActionList::new();
        rules.legal_actions(&state, &mut legal);

        let mut player = ComposedPlayer::new(
            0x1234,
            PimcSearch::new(2),
            RolloutLeaf::new(RolloutPolicy::Greedy),
            UniformPrior::new(),
        );
        let action = player.act(&obs, &legal);
        assert!(
            legal.iter().any(|a| a == &action),
            "composed+pimc returned non-legal action {action:?}"
        );
    }
}
