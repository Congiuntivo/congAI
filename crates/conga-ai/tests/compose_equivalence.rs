//! Equivalence tests for the plug surface (m9 slice A.2, D66).
//!
//! `ComposedPlayer<PimcSearch, RolloutLeaf, UniformPrior>` and the
//! pre-m9 `SearchPlayer` must produce bit-identical actions on a
//! seeded game. Same for `ComposedPlayer<IsmctsSearch, RolloutLeaf,
//! UniformPrior>` vs `IsmctsPlayer`. The equivalence pins the RNG
//! discipline: the composed path pulls `sub_seed` and wires the same
//! sub-chance through the root-action `apply` and the leaf, so the
//! two paths traverse the same RNG stream.

use conga_ai::{
    ComposedPlayer, GreedyPlayer, IsmctsPlayer, IsmctsSearch, PimcSearch, Player, RolloutLeaf,
    RolloutPolicy, SearchPlayer, UniformPrior,
};
use conga_core::{ActionList, Event, RandomChance, RuleSet, Seat};
use conga_rules::StandardConga;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;

const GAME_SEED: u64 = 0xC0FF_EEDE_ADBE_EF00;
const AGENT_SEED: u64 = 0xA1A1_A1A1_A1A1_A1A1;

/// Drive two players (on seat 0) through the same seeded hand against a
/// shared greedy opponent on seat 1. Both players must pick the same
/// action at every seat-0 decision, and each decision's result is
/// applied before continuing. Returns the number of seat-0 decisions
/// compared (so the test asserts it's nontrivial).
fn drive_two_players_through_a_hand<A, B>(a: &mut A, b: &mut B, game_seed: u64) -> usize
where
    A: Player,
    B: Player,
{
    let rules = StandardConga::default();
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(game_seed));
    let mut state = rules.new_hand(&[0, 0], Seat::new(0), &mut chance);
    let mut opp = GreedyPlayer;
    let mut legal = ActionList::new();
    let mut events = Vec::new();
    let mut compared = 0usize;

    loop {
        if rules.hand_result(&state).is_some() {
            break;
        }
        legal.clear();
        rules.legal_actions(&state, &mut legal);
        let current = state.current_seat;
        let obs = rules.observe(&state, current);
        let action = if current == Seat::new(0) {
            let obs_b = obs.clone();
            let legal_b = legal.clone();
            let action_a = a.act(&obs, &legal);
            let action_b = b.act(&obs_b, &legal_b);
            assert_eq!(
                action_a, action_b,
                "composed and legacy must pick the same action; diverged at decision {compared}"
            );
            compared += 1;
            action_a
        } else {
            opp.act(&obs, &legal)
        };

        events.clear();
        rules.apply(&mut state, action, &mut chance, &mut events);
        for e in &events {
            a.notify(e);
            b.notify(e);
            if !matches!(e, Event::HandEnded(_)) {
                opp.notify(e);
            }
        }
    }
    compared
}

#[test]
fn composed_pimc_matches_search_player_on_a_seeded_hand() {
    let mut composed = ComposedPlayer::new(
        AGENT_SEED,
        PimcSearch::new(3),
        RolloutLeaf::new(RolloutPolicy::Greedy),
        UniformPrior::new(),
    );
    let mut legacy = SearchPlayer::new(3, AGENT_SEED);
    let n = drive_two_players_through_a_hand(&mut composed, &mut legacy, GAME_SEED);
    assert!(n >= 4, "expected several decisions in the hand, got {n}");
}

#[test]
fn composed_pimc_matches_search_player_with_clean_split_leaf() {
    let mut composed = ComposedPlayer::new(
        AGENT_SEED,
        PimcSearch::new(3),
        RolloutLeaf::new(RolloutPolicy::CleanSplit),
        UniformPrior::new(),
    );
    let mut legacy =
        SearchPlayer::new(3, AGENT_SEED).with_rollout_policy(RolloutPolicy::CleanSplit);
    let n = drive_two_players_through_a_hand(&mut composed, &mut legacy, GAME_SEED);
    assert!(n >= 4, "expected several decisions in the hand, got {n}");
}

#[test]
fn composed_ismcts_matches_ismcts_player_on_a_seeded_hand() {
    let mut composed = ComposedPlayer::new(
        AGENT_SEED,
        IsmctsSearch::new(8),
        RolloutLeaf::new(RolloutPolicy::CleanSplit),
        UniformPrior::new(),
    );
    let mut legacy = IsmctsPlayer::new(8, AGENT_SEED);
    let n = drive_two_players_through_a_hand(&mut composed, &mut legacy, GAME_SEED);
    assert!(n >= 4, "expected several decisions in the hand, got {n}");
}

#[test]
fn composed_ismcts_matches_ismcts_player_with_greedy_leaf() {
    let mut composed = ComposedPlayer::new(
        AGENT_SEED,
        IsmctsSearch::new(4),
        RolloutLeaf::new(RolloutPolicy::Greedy),
        UniformPrior::new(),
    );
    let mut legacy = IsmctsPlayer::new(4, AGENT_SEED).with_rollout_policy(RolloutPolicy::Greedy);
    let n = drive_two_players_through_a_hand(&mut composed, &mut legacy, GAME_SEED);
    assert!(n >= 4, "expected several decisions in the hand, got {n}");
}
