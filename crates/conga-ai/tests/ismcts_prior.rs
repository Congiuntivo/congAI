//! Root-only action-prior wiring for ISMCTS (m9 slice A.5, D77).
//!
//! `IsmctsSearch` consults `ActionPrior` exactly once per decision, at
//! the root, and the returned probabilities steer the root's PUCT
//! exploration. Two properties pin the wiring without paying for a
//! strength measurement:
//!
//! 1. one prior call per `choose` (not per iteration): a counting
//!    prior behind `ComposedPlayer` at 32 iterations must be called
//!    once;
//! 2. the choice follows the prior: a prior peaked on target A
//!    picks A, and the same search with the prior peaked on target B
//!    picks B, at a budget where the uniform prior cannot visit every
//!    action enough to drown the prior's exploration term.
//!
//! The uniform-prior behaviour contract (composed ISMCTS ≡ A.1
//! `IsmctsPlayer`) lives in `tests/compose_equivalence.rs` and is
//! unchanged by this wiring: `UniformPrior` returns `1 / |legal|`
//! everywhere, which reproduces the pre-A.5 PUCT arithmetic exactly.

use std::sync::atomic::{AtomicU32, Ordering};

use conga_ai::{
    ActionPrior, BeliefTracker, ComposedPlayer, IsmctsPlayer, IsmctsSearch, Player, RolloutLeaf,
    RolloutPolicy, UniformPrior,
};
use conga_core::{Action, ActionList, Observation, RandomChance, RuleSet, Seat};
use conga_rules::StandardConga;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;

const GAME_SEED: u64 = 0xC0FF_EEDE_ADBE_EF00;
const AGENT_SEED: u64 = 0xA1A1_A1A1_A1A1_A1A1;
const ITERATIONS: u32 = 32;

/// Uniform prior that counts how often the search consults it.
struct SpyPrior {
    calls: AtomicU32,
}

impl ActionPrior for SpyPrior {
    fn prior(&self, _obs: &Observation, _belief: &BeliefTracker, legal: &[Action]) -> Vec<f32> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let p = 1.0 / legal.len() as f32;
        vec![p; legal.len()]
    }
}

/// Prior peaked on one target action; the remaining probability is
/// spread evenly over the other legal actions.
struct PeakedPrior {
    target: Action,
}

impl ActionPrior for PeakedPrior {
    fn prior(&self, _obs: &Observation, _belief: &BeliefTracker, legal: &[Action]) -> Vec<f32> {
        let others = legal.len().saturating_sub(1) as f32;
        let rest = if others > 0.0 { 0.001 / others } else { 0.0 };
        legal
            .iter()
            .map(|a| if a == &self.target { 0.999 } else { rest })
            .collect()
    }
}

fn first_decision() -> (Observation, Vec<Action>) {
    let rules = StandardConga::default();
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(GAME_SEED));
    let state = rules.new_hand(&[0, 0], Seat::new(0), &mut chance);
    let obs = rules.observe(&state, state.current_seat);
    let mut legal = ActionList::new();
    rules.legal_actions(&state, &mut legal);
    let actions: Vec<Action> = legal.to_vec();
    (obs, actions)
}

fn choose_with(prior: impl ActionPrior) -> Action {
    let mut player = ComposedPlayer::new(
        AGENT_SEED,
        IsmctsSearch::new(ITERATIONS),
        RolloutLeaf::new(RolloutPolicy::Greedy),
        prior,
    );
    let (obs, legal) = first_decision();
    player.act(&obs, &legal)
}

#[test]
fn prior_is_consulted_once_per_decision() {
    let mut player = ComposedPlayer::new(
        AGENT_SEED,
        IsmctsSearch::new(ITERATIONS),
        RolloutLeaf::new(RolloutPolicy::Greedy),
        SpyPrior {
            calls: AtomicU32::new(0),
        },
    );
    let (obs, legal) = first_decision();
    let _ = player.act(&obs, &legal);
    assert_eq!(
        player.prior().calls.load(Ordering::SeqCst),
        1,
        "the root-only wiring must call the prior once per decision, not once per iteration"
    );
}

#[test]
fn root_choice_follows_a_peaked_prior() {
    let (_obs, legal) = first_decision();
    assert!(
        legal.len() > 2,
        "fixture needs several legal actions to steer between, got {:?}",
        legal
    );
    let target_a = legal[0].clone();
    let target_b = legal[legal.len() - 1].clone();
    assert_ne!(target_a, target_b);

    let a = choose_with(PeakedPrior {
        target: target_a.clone(),
    });
    let b = choose_with(PeakedPrior {
        target: target_b.clone(),
    });
    assert_eq!(
        a, target_a,
        "a prior peaked on target A must drive the visits to target A"
    );
    assert_eq!(
        b, target_b,
        "a prior peaked on target B must drive the visits to target B"
    );
}

#[test]
fn uniform_prior_matches_the_pre_a5_choice() {
    // The A.1/A.2 behaviour contract at this fixture: the uniform
    // prior is exactly the pre-A.5 PUCT arithmetic, so the composed
    // choice is unchanged. The full hand-driven equivalence lives in
    // tests/compose_equivalence.rs; this pins the same property at
    // the decision level for the A.5 diff.
    let (obs, legal) = first_decision();
    let composed = choose_with(UniformPrior::new());

    let mut legacy =
        IsmctsPlayer::new(ITERATIONS, AGENT_SEED).with_rollout_policy(RolloutPolicy::Greedy);
    let legacy_action = legacy.act(&obs, &legal);
    assert_eq!(
        composed, legacy_action,
        "uniform prior must reproduce the pre-A.5 ISMCTS choice bit-for-bit"
    );
}
