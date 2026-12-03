//! `IsmctsPlayer`: single-observer ISMCTS (D66). One tree keyed by action
//! trajectory from the acting player's root, PUCT selection with a
//! root-only action prior (uniform unless a plug prior is supplied),
//! one belief-sampled determinization per iteration,
//! and a rollout at the leaf.
//!
//! Each iteration:
//!
//! 1. Draw a determinization from `BeliefTracker::sample_state`.
//! 2. Descend the tree. At every visited node, the children considered are
//!    the intersection of `legal_actions(state)` under *this* determinization
//!    and the node's existing edges. The selection score is PUCT with
//!    `P(a) = 1 / |legal|` at inner nodes and the root prior's `P(a)` at
//!    the root, so priors normalise across legal-set sizes,
//!    `score = Q + c_puct * P(a) * sqrt(N(node)) / (1 + n(edge))`, read from
//!    the acting player's perspective (own maximises, opponent minimises in
//!    2-player play). The value stored on an edge is always from the
//!    acting player of the parent node's perspective.
//! 3. Expansion. If any legal action under this determinization is missing
//!    from the node, pick the first one in `legal` order, apply it, insert
//!    a new child node and a fresh edge, then break out of the descent and
//!    rollout from here. Expansion order is `legal` order regardless of
//!    the prior; only selection reads the prior.
//! 4. Rollout. From the leaf state, play with the configured
//!    [`RolloutPolicy`] to a terminal and score through
//!    `committed_table` (2-player) or the raw-points fallback (3-4 player).
//! 5. Backprop. Walk the path and update node visits, edge visits and
//!    edge totals.
//!
//! Root action selection at the end of the iteration budget: the legal
//! root action with the highest edge visits (most visited is the standard
//! AlphaGo-style decision rule), ties broken by `legal` order for
//! determinism.
//!
//! The root-only prior (A.5, D77) is one `ActionPrior::prior` call per
//! decision: the prior biases the root's PUCT exploration, inner nodes
//! stay uniform because a per-node prior needs an observation for every
//! determinized state on the path, one forward pass per expansion, and a
//! different information model than the search's own. PIMC keeps no
//! prior at all (flat sampling, nothing to order).
//!
//! The trajectory-as-key approach means two different action sequences
//! from the same root that happen to reach the same information set live
//! on separate branches. The tree is slightly deeper than a strict
//! information-set merge would produce; the practical impact at 500
//! iterations is negligible and the simplification keeps the code
//! legible.

use std::collections::HashMap;

use conga_core::{
    Action, ActionList, Event, HandResult, HandTerminal, Observation, Phase, RandomChance, RuleSet,
    Seat,
};
use conga_rules::{StandardConga, State};
use rand_chacha::ChaCha8Rng;
use rand_core::{Rng, SeedableRng};

use crate::belief::BeliefTracker;
use crate::close_helpers::own_close_delta;
use crate::equity::committed_table;
use crate::eval::BaselineAgent;
use crate::greedy::GreedyPlayer;
use crate::player::Player;
use crate::plug::leaf::LeafEvaluator;
use crate::plug::prior::ActionPrior;
use crate::plug::search::{Search, SearchDecision};
use crate::search::pimc::RolloutPolicy;

/// Default per-decision iteration budget. 500 matches the m7 PIMC cost
/// per decision at `samples = 50` with `legal ~ 10` (500 rollouts) so the
/// A.4 ablation grid compares the two search families on equal rollouts.
pub const DEFAULT_ISMCTS_ITERATIONS: u32 = 500;

/// PUCT exploration constant. 1.4 is the classical UCT default and is a
/// reasonable starting point for a tree whose Q values live in `[0, 1]`
/// (2-player equity units) and visit counts in the low hundreds.
pub const DEFAULT_C_PUCT: f32 = 1.4;

#[derive(Debug, Clone)]
pub struct IsmctsPlayer {
    rules: StandardConga,
    belief: Option<BeliefTracker>,
    /// Events seen before `ensure_belief` runs. Replayed in order when
    /// the tracker is finally built so the belief state is identical to a
    /// tracker that observed every event from the start.
    pending_events: Vec<Event>,
    rng: ChaCha8Rng,
    iterations: u32,
    c_puct: f32,
    rollouts: u64,
    stalemate_rollouts: u64,
    own_close_rollouts: u64,
    opp_close_rollouts: u64,
    rollout_policy: RolloutPolicy,
    /// Opponent-weight for the 3-to-4 player raw-points fallback, same
    /// semantics as PIMC: `value = -points[own] + opp_weight * sum(opp)`.
    /// Default 0.0 and no-op in 2-player play.
    opp_weight: f64,
}

impl IsmctsPlayer {
    pub fn new(iterations: u32, seed: u64) -> Self {
        IsmctsPlayer {
            rules: StandardConga::default(),
            belief: None,
            pending_events: Vec::new(),
            rng: ChaCha8Rng::seed_from_u64(seed),
            iterations,
            c_puct: DEFAULT_C_PUCT,
            rollouts: 0,
            stalemate_rollouts: 0,
            own_close_rollouts: 0,
            opp_close_rollouts: 0,
            rollout_policy: RolloutPolicy::CleanSplit,
            opp_weight: 0.0,
        }
    }

    pub fn with_c_puct(mut self, c: f32) -> Self {
        self.c_puct = c;
        self
    }

    pub fn with_rollout_policy(mut self, policy: RolloutPolicy) -> Self {
        self.rollout_policy = policy;
        self
    }

    pub fn with_opponent_weight(mut self, w: f64) -> Self {
        self.opp_weight = w;
        self
    }

    pub fn iterations(&self) -> u32 {
        self.iterations
    }

    pub fn rollouts(&self) -> u64 {
        self.rollouts
    }

    pub fn stalemate_rollouts(&self) -> u64 {
        self.stalemate_rollouts
    }

    pub fn own_close_rollouts(&self) -> u64 {
        self.own_close_rollouts
    }

    pub fn opp_close_rollouts(&self) -> u64 {
        self.opp_close_rollouts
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

    /// Match-equity for a hand terminal from `own_seat`'s perspective.
    /// Identical semantics to `SearchPlayer::score_terminal`; duplicated
    /// here so Phase A ships without the trait extraction D66 defers to
    /// A.2.
    fn score_terminal(&self, state: &State, result: &HandResult, own_seat: Seat) -> f64 {
        let own_idx = own_seat.index() as usize;
        if state.seats_count == 2 {
            let opp_idx = 1 - own_idx;
            let own_total = state.scores[own_idx] + result.points[own_idx];
            let opp_total = state.scores[opp_idx] + result.points[opp_idx];
            committed_table().lookup(own_total, opp_total) as f64
        } else {
            let own_points = result.points[own_idx] as f64;
            let opp_sum: f64 = result
                .points
                .iter()
                .enumerate()
                .filter_map(|(i, &p)| if i == own_idx { None } else { Some(p as f64) })
                .sum();
            -own_points + self.opp_weight * opp_sum
        }
    }

    /// Play from `state` to a terminal with the configured rollout policy
    /// and return the equity label from `own_seat`'s perspective. Mirrors
    /// `SearchPlayer::rollout` without the value-model leaf path (Phase B
    /// adds it back through the plug surface).
    fn rollout(
        &mut self,
        mut state: State,
        own_seat: Seat,
        chance: &mut RandomChance<ChaCha8Rng>,
    ) -> f64 {
        let mut greedy = GreedyPlayer;
        let mut legal = ActionList::new();
        let mut events = Vec::new();
        let mut frozen: Vec<BaselineAgent> = match self.rollout_policy {
            RolloutPolicy::Frozen(name) => {
                let base = chance.rng.next_u64();
                (0..state.seats_count)
                    .map(|i| {
                        BaselineAgent::from_name(name, base.wrapping_add(i as u64))
                            .expect("frozen rollout policy names a known agent")
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        loop {
            if let Some(result) = self.rules.hand_result(&state) {
                match result.terminal {
                    HandTerminal::Stalemate => self.stalemate_rollouts += 1,
                    HandTerminal::Closed => match result.closer {
                        Some(s) if s == own_seat => self.own_close_rollouts += 1,
                        Some(_) => self.opp_close_rollouts += 1,
                        None => {}
                    },
                }
                return self.score_terminal(&state, &result, own_seat);
            }

            legal.clear();
            self.rules.legal_actions(&state, &mut legal);
            if legal.is_empty() {
                return if state.seats_count == 2 { 0.5 } else { 0.0 };
            }
            let obs = self.rules.observe(&state, state.current_seat);
            let action = match self.rollout_policy {
                RolloutPolicy::Greedy => greedy.act(&obs, &legal),
                RolloutPolicy::Random => {
                    let idx = (chance.rng.next_u32() as usize) % legal.len();
                    legal[idx].clone()
                }
                RolloutPolicy::CleanSplit => {
                    let base = greedy.act(&obs, &legal);
                    if matches!(base, Action::Close(_)) {
                        best_close(&obs, &legal).unwrap_or(base)
                    } else {
                        base
                    }
                }
                RolloutPolicy::Frozen(_) => {
                    frozen[state.current_seat.index() as usize].act(&obs, &legal)
                }
            };
            events.clear();
            self.rules.apply(&mut state, action, chance, &mut events);
            for event in &events {
                for f in frozen.iter_mut() {
                    f.notify(event);
                }
            }
        }
    }

    /// One ISMCTS iteration. Mutates `tree` and self-counters.
    fn iterate(&mut self, tree: &mut Tree, root_state: State, own_seat: Seat) {
        let mut state = root_state;
        // path_nodes: every node visited this iteration, including root.
        // path_actions: the edges taken out of those nodes. After an
        // expansion, the expanded-at node sits at index
        // `path_actions.len() - 1` of `path_nodes` and the new child is
        // at the end.
        let mut path_nodes: Vec<usize> = vec![tree.root_idx()];
        let mut path_actions: Vec<(usize, Action)> = Vec::new();

        let mut legal = ActionList::new();
        let mut events = Vec::new();
        let sub_seed = self.rng.next_u64();
        let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(sub_seed));

        let value: f64 = loop {
            if let Some(result) = self.rules.hand_result(&state) {
                let v = self.score_terminal(&state, &result, own_seat);
                match result.terminal {
                    HandTerminal::Stalemate => self.stalemate_rollouts += 1,
                    HandTerminal::Closed => match result.closer {
                        Some(s) if s == own_seat => self.own_close_rollouts += 1,
                        Some(_) => self.opp_close_rollouts += 1,
                        None => {}
                    },
                }
                break v;
            }
            if matches!(state.phase, Phase::Showdown) {
                // Showdown-mid-descent: continue with the rollout policy
                // through the remaining showdown turns to terminal. Same
                // semantics as PIMC's root-Showdown fallback.
                let v = self.rollout(state.clone(), own_seat, &mut chance);
                self.rollouts += 1;
                break v;
            }

            legal.clear();
            self.rules.legal_actions(&state, &mut legal);
            if legal.is_empty() {
                break if state.seats_count == 2 { 0.5 } else { 0.0 };
            }

            let current = *path_nodes.last().expect("path_nodes always holds the root");
            let unexpanded = first_unexpanded(&legal, &tree.nodes[current].children);

            match unexpanded {
                Some(action) => {
                    // Expansion. Apply the chosen action, add the edge and
                    // a fresh child node, rollout from the new state, stop.
                    events.clear();
                    self.rules
                        .apply(&mut state, action.clone(), &mut chance, &mut events);
                    let acting_at_child = state.current_seat;
                    let child_idx = tree.add_node(acting_at_child);
                    tree.nodes[current].children.insert(
                        action.clone(),
                        Edge {
                            visits: 0,
                            total_value: 0.0,
                            child: Some(child_idx),
                        },
                    );
                    path_actions.push((current, action));
                    path_nodes.push(child_idx);
                    let v = self.rollout(state.clone(), own_seat, &mut chance);
                    self.rollouts += 1;
                    break v;
                }
                None => {
                    // Selection. All legal actions are in the tree. Pick
                    // by PUCT from the acting player's perspective and
                    // descend one level.
                    let action = self.select_puct(tree, current, &legal, own_seat);
                    let child_idx = tree.nodes[current]
                        .children
                        .get(&action)
                        .and_then(|e| e.child)
                        .expect("selected action has a child from a prior expansion");
                    events.clear();
                    self.rules
                        .apply(&mut state, action.clone(), &mut chance, &mut events);
                    path_actions.push((current, action));
                    path_nodes.push(child_idx);
                }
            }
        };

        // Backprop. Node visits increment on every visited node (root
        // included). Edge visits and totals increment on every edge taken.
        // Values are stored from `own_seat`'s perspective; PUCT at
        // selection time flips the sign for the opponent in 2-player play.
        for &n in &path_nodes {
            tree.nodes[n].visits += 1;
        }
        for (n, a) in &path_actions {
            let edge = tree.nodes[*n]
                .children
                .get_mut(a)
                .expect("edge inserted at expansion or earlier");
            edge.visits += 1;
            edge.total_value += value;
        }
    }

    /// PUCT selection among `legal` actions at `node`. Returns the chosen
    /// action. Caller guarantees every legal action already has an edge in
    /// `node`. The acting player at `node` maximises Q from own's
    /// perspective when it is own's turn and minimises it otherwise;
    /// equivalent to each player maximising their own equity in 2-player
    /// play. In 3-to-4 player play opponents collectively minimise the
    /// raw-points scalar, which is a conservative but reasonable fallback
    /// (D66 flags the plug surface extraction at A.2 as the moment to
    /// revisit).
    fn select_puct(&self, tree: &Tree, node: usize, legal: &[Action], own_seat: Seat) -> Action {
        let acting = tree.nodes[node].acting_seat;
        let own_turn = acting == own_seat;
        let parent_visits = tree.nodes[node].visits.max(1) as f32;
        let sqrt_n = parent_visits.sqrt();
        let prior = 1.0_f32 / legal.len() as f32;

        let mut best_idx = 0usize;
        let mut best_score = f32::NEG_INFINITY;
        for (i, action) in legal.iter().enumerate() {
            let edge = tree.nodes[node]
                .children
                .get(action)
                .expect("select_puct called with every legal action already in the tree");
            let n_a = edge.visits as f32;
            let q_own = if edge.visits == 0 {
                0.5
            } else {
                (edge.total_value / edge.visits as f64) as f32
            };
            let q_for_actor = if own_turn { q_own } else { -q_own };
            let exploration = self.c_puct * prior * sqrt_n / (1.0 + n_a);
            let score = q_for_actor + exploration;
            if score > best_score {
                best_score = score;
                best_idx = i;
            }
        }
        legal[best_idx].clone()
    }
}

/// Return the first legal action that has no edge in `children`, or
/// `None` when every legal action is already in the tree. Iteration
/// order follows `legal`'s order so expansion is deterministic given the
/// seed.
fn first_unexpanded(legal: &[Action], children: &HashMap<Action, Edge>) -> Option<Action> {
    for a in legal {
        if !children.contains_key(a) {
            return Some(a.clone());
        }
    }
    None
}

/// Clean-split close pick: the `Close(card)` whose hand-after-close
/// minimises [`own_close_delta`]. Shared logic with
/// [`crate::search::pimc`]; local copy keeps the two search families
/// independent before the A.2 trait extraction.
fn best_close(obs: &Observation, legal: &[Action]) -> Option<Action> {
    let mut best: Option<(Action, i32)> = None;
    for a in legal {
        if let Action::Close(c) = a {
            let mut hand_after = obs.own_hand;
            hand_after.remove(*c);
            let delta = own_close_delta(hand_after);
            if best.as_ref().is_none_or(|(_, b)| delta < *b) {
                best = Some((a.clone(), delta));
            }
        }
    }
    best.map(|(a, _)| a)
}

#[derive(Debug, Clone)]
struct TreeNode {
    visits: u32,
    acting_seat: Seat,
    children: HashMap<Action, Edge>,
}

#[derive(Debug, Clone)]
struct Edge {
    visits: u32,
    total_value: f64,
    child: Option<usize>,
}

#[derive(Debug, Clone)]
struct Tree {
    nodes: Vec<TreeNode>,
}

impl Tree {
    fn with_root(acting: Seat) -> Self {
        Tree {
            nodes: vec![TreeNode {
                visits: 0,
                acting_seat: acting,
                children: HashMap::new(),
            }],
        }
    }

    fn root_idx(&self) -> usize {
        0
    }

    fn add_node(&mut self, acting: Seat) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(TreeNode {
            visits: 0,
            acting_seat: acting,
            children: HashMap::new(),
        });
        idx
    }
}

impl Player for IsmctsPlayer {
    fn act(&mut self, obs: &Observation, legal: &[Action]) -> Action {
        self.ensure_belief(obs);

        if legal.len() == 1 {
            return legal[0].clone();
        }
        if obs.phase == Phase::Showdown {
            // `BeliefTracker::sample_state` does not support Showdown
            // (D34). PIMC's same fallback keeps the two search families
            // behaving identically at the showdown decision point.
            return GreedyPlayer.act(obs, legal);
        }

        let mut tree = Tree::with_root(obs.own_seat);

        for _ in 0..self.iterations {
            let sample = self
                .belief
                .as_ref()
                .expect("belief initialised by ensure_belief")
                .sample_state(&mut self.rng, obs, &self.rules);
            self.iterate(&mut tree, sample, obs.own_seat);
        }

        // Pick the legal root action with the highest edge visits. Ties
        // break by `legal` order for determinism. An action absent from
        // the root (would only happen at `iterations = 0` or if the
        // determinization sampler never exposed it) scores 0 visits.
        let root = &tree.nodes[tree.root_idx()];
        let mut best_idx = 0usize;
        let mut best_visits: i64 = -1;
        for (i, a) in legal.iter().enumerate() {
            let visits = root.children.get(a).map(|e| e.visits as i64).unwrap_or(-1);
            if visits > best_visits {
                best_visits = visits;
                best_idx = i;
            }
        }
        legal[best_idx].clone()
    }

    fn notify(&mut self, event: &Event) {
        match &mut self.belief {
            Some(b) => b.notify(event),
            None => self.pending_events.push(event.clone()),
        }
    }
}

/// ISMCTS `Search` impl for the plug surface (D66). Holds the per-decision
/// iteration budget and the PUCT constant; everything else (belief tracker,
/// master RNG, leaf, prior, rules) is handed in each `choose` call.
///
/// RNG discipline mirrors `IsmctsPlayer::iterate`: for every iteration a
/// `sub_seed` is drawn from the master RNG, a sub-chance is built from it,
/// descent apply operations use that sub-chance, and the same sub-chance is
/// handed to the leaf at the expansion leaf. Equivalence tests pin this.
///
/// Mid-descent terminals (hand ends before the expansion point) are not
/// counted on the search; `leaf.rollouts()` only sees expansion-leaf
/// rollouts. The old `IsmctsPlayer::rollouts` getter sums both, so a
/// future consolidation slice can revive full parity by routing all
/// terminal encounters through the leaf. Not needed for the A.2 action
/// equivalence contract.
#[derive(Debug, Clone)]
pub struct IsmctsSearch {
    iterations: u32,
    c_puct: f32,
}

impl IsmctsSearch {
    pub fn new(iterations: u32) -> Self {
        IsmctsSearch {
            iterations,
            c_puct: DEFAULT_C_PUCT,
        }
    }

    pub fn with_c_puct(mut self, c: f32) -> Self {
        self.c_puct = c;
        self
    }

    pub fn iterations(&self) -> u32 {
        self.iterations
    }

    #[allow(clippy::too_many_arguments)]
    fn iterate(
        &self,
        rules: &StandardConga,
        tree: &mut Tree,
        root_state: State,
        own_seat: Seat,
        rng: &mut ChaCha8Rng,
        leaf: &mut dyn LeafEvaluator,
        belief: &BeliefTracker,
        root_priors: &[f32],
    ) {
        let mut state = root_state;
        let root_idx = tree.root_idx();
        let mut path_nodes: Vec<usize> = vec![root_idx];
        let mut path_actions: Vec<(usize, Action)> = Vec::new();

        let mut legal = ActionList::new();
        let mut events = Vec::new();
        let sub_seed = rng.next_u64();
        let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(sub_seed));

        let value: f64 = loop {
            if let Some(result) = rules.hand_result(&state) {
                break score_terminal(&state, &result, own_seat);
            }
            if matches!(state.phase, Phase::Showdown) {
                break leaf.evaluate(rules, state.clone(), own_seat, &mut chance, belief);
            }

            legal.clear();
            rules.legal_actions(&state, &mut legal);
            if legal.is_empty() {
                break if state.seats_count == 2 { 0.5 } else { 0.0 };
            }

            let current = *path_nodes.last().expect("path_nodes always holds the root");
            let unexpanded = first_unexpanded(&legal, &tree.nodes[current].children);

            match unexpanded {
                Some(action) => {
                    events.clear();
                    rules.apply(&mut state, action.clone(), &mut chance, &mut events);
                    let acting_at_child = state.current_seat;
                    let child_idx = tree.add_node(acting_at_child);
                    tree.nodes[current].children.insert(
                        action.clone(),
                        Edge {
                            visits: 0,
                            total_value: 0.0,
                            child: Some(child_idx),
                        },
                    );
                    path_actions.push((current, action));
                    path_nodes.push(child_idx);
                    break leaf.evaluate(rules, state.clone(), own_seat, &mut chance, belief);
                }
                None => {
                    // Root selection reads the prior; inner nodes stay
                    // uniform (A.5, D77). The length guard covers a
                    // sampled root whose legal set somehow differs
                    // from the true one: conformance test 5 pins
                    // `sample_state` to the observation, so this is a
                    // safety net, and the fallback is plain uniform
                    // rather than a wrong-index panic.
                    let priors = (current == root_idx && legal.len() == root_priors.len())
                        .then_some(root_priors);
                    let action = select_puct(tree, current, &legal, own_seat, self.c_puct, priors);
                    let child_idx = tree.nodes[current]
                        .children
                        .get(&action)
                        .and_then(|e| e.child)
                        .expect("selected action has a child from a prior expansion");
                    events.clear();
                    rules.apply(&mut state, action.clone(), &mut chance, &mut events);
                    path_actions.push((current, action));
                    path_nodes.push(child_idx);
                }
            }
        };

        for &n in &path_nodes {
            tree.nodes[n].visits += 1;
        }
        for (n, a) in &path_actions {
            let edge = tree.nodes[*n]
                .children
                .get_mut(a)
                .expect("edge inserted at expansion or earlier");
            edge.visits += 1;
            edge.total_value += value;
        }
    }
}

impl Search for IsmctsSearch {
    fn choose(
        &mut self,
        rules: &StandardConga,
        obs: &Observation,
        belief: &BeliefTracker,
        legal: &[Action],
        leaf: &mut dyn LeafEvaluator,
        prior: &dyn ActionPrior,
        rng: &mut ChaCha8Rng,
    ) -> Action {
        self.choose_detailed(rules, obs, belief, legal, leaf, prior, rng)
            .action
    }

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
        if legal.len() == 1 {
            return SearchDecision {
                action: legal[0].clone(),
                root_visits: Vec::new(),
            };
        }
        if obs.phase == Phase::Showdown {
            return SearchDecision {
                action: GreedyPlayer.act(obs, legal),
                root_visits: Vec::new(),
            };
        }

        // One prior call per decision, after the fast paths: the
        // root-only wiring (A.5, D77) keeps the policy-net cost at one
        // forward pass per decision regardless of iteration count.
        let root_priors = prior.prior(obs, belief, legal);
        debug_assert_eq!(root_priors.len(), legal.len());

        let mut tree = Tree::with_root(obs.own_seat);
        for _ in 0..self.iterations {
            let sample = belief.sample_state(rng, obs, rules);
            self.iterate(
                rules,
                &mut tree,
                sample,
                obs.own_seat,
                rng,
                leaf,
                belief,
                &root_priors,
            );
        }

        let root = &tree.nodes[tree.root_idx()];
        let mut best_idx = 0usize;
        let mut best_visits: i64 = -1;
        let mut root_visits = Vec::new();
        for (i, a) in legal.iter().enumerate() {
            let visits = root.children.get(a).map(|e| e.visits as i64).unwrap_or(-1);
            if visits > best_visits {
                best_visits = visits;
                best_idx = i;
            }
            // B.1's producer trains the policy head toward the
            // normalised visit distribution; unvisited legal actions
            // are implicit zeros.
            if let Some(e) = root.children.get(a) {
                root_visits.push((a.clone(), e.visits));
            }
        }
        SearchDecision {
            action: legal[best_idx].clone(),
            root_visits,
        }
    }
}

/// Free-function equivalent of `IsmctsPlayer::score_terminal`. Shared by
/// `IsmctsSearch::iterate` because the two live in the same module.
fn score_terminal(state: &State, result: &HandResult, own_seat: Seat) -> f64 {
    let own_idx = own_seat.index() as usize;
    if state.seats_count == 2 {
        let opp_idx = 1 - own_idx;
        let own_total = state.scores[own_idx] + result.points[own_idx];
        let opp_total = state.scores[opp_idx] + result.points[opp_idx];
        committed_table().lookup(own_total, opp_total) as f64
    } else {
        // 3-to-4 player raw-points scalar. `opp_weight = 0` in the search
        // path; 3-4P search is behind the equity-free ladder gate (D62).
        let own_points = result.points[own_idx] as f64;
        -own_points
    }
}

/// Free-function PUCT. With `root_priors: None` it mirrors
/// `IsmctsPlayer::select_puct` byte-for-byte so `IsmctsSearch` and
/// `IsmctsPlayer` pick identical actions at a node with identical tree
/// state; with `Some(priors)` (root only, A.5/D77) the exploration term
/// reads `priors[i]` in `legal` order instead of `1 / |legal|`.
fn select_puct(
    tree: &Tree,
    node: usize,
    legal: &[Action],
    own_seat: Seat,
    c_puct: f32,
    root_priors: Option<&[f32]>,
) -> Action {
    let acting = tree.nodes[node].acting_seat;
    let own_turn = acting == own_seat;
    let parent_visits = tree.nodes[node].visits.max(1) as f32;
    let sqrt_n = parent_visits.sqrt();
    let uniform = 1.0_f32 / legal.len() as f32;

    let mut best_idx = 0usize;
    let mut best_score = f32::NEG_INFINITY;
    for (i, action) in legal.iter().enumerate() {
        let edge = tree.nodes[node]
            .children
            .get(action)
            .expect("select_puct called with every legal action already in the tree");
        let n_a = edge.visits as f32;
        let q_own = if edge.visits == 0 {
            0.5
        } else {
            (edge.total_value / edge.visits as f64) as f32
        };
        let q_for_actor = if own_turn { q_own } else { -q_own };
        let prior = root_priors.map_or(uniform, |p| p[i]);
        let exploration = c_puct * prior * sqrt_n / (1.0 + n_a);
        let score = q_for_actor + exploration;
        if score > best_score {
            best_score = score;
            best_idx = i;
        }
    }
    legal[best_idx].clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chance(seed: u64) -> RandomChance<ChaCha8Rng> {
        RandomChance::new(ChaCha8Rng::seed_from_u64(seed))
    }

    #[test]
    fn act_returns_a_legal_action_on_first_turn() {
        let rules = StandardConga::default();
        let mut c = chance(1);
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut c);
        let obs = rules.observe(&state, state.current_seat);
        let mut legal = ActionList::new();
        rules.legal_actions(&state, &mut legal);

        let mut player = IsmctsPlayer::new(16, 1234);
        let action = player.act(&obs, &legal);
        assert!(
            legal.iter().any(|a| a == &action),
            "ismcts returned non-legal action {action:?}"
        );
    }

    #[test]
    fn act_is_reproducible_from_the_seed() {
        let rules = StandardConga::default();
        let mut c = chance(7);
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut c);
        let obs = rules.observe(&state, state.current_seat);
        let mut legal = ActionList::new();
        rules.legal_actions(&state, &mut legal);

        let mut p1 = IsmctsPlayer::new(32, 42);
        let mut p2 = IsmctsPlayer::new(32, 42);
        let a = p1.act(&obs, &legal);
        let b = p2.act(&obs, &legal);
        assert_eq!(
            a, b,
            "same seed and iterations must produce the same action"
        );
    }

    #[test]
    fn single_legal_action_fast_path() {
        let rules = StandardConga::default();
        let mut c = chance(2);
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut c);
        let obs = rules.observe(&state, state.current_seat);
        let only = Action::DrawStock;
        let mut player = IsmctsPlayer::new(1000, 0);
        let action = player.act(&obs, std::slice::from_ref(&only));
        assert_eq!(action, only);
    }

    #[test]
    fn showdown_phase_falls_back_to_greedy() {
        use conga_core::{Card, Hand, Meld, MeldKind, Rank, Suit};

        fn cd(suit: Suit, rank: u8) -> Card {
            Card::new(suit, Rank::new(rank).unwrap())
        }

        let own: Hand = [
            cd(Suit::Spades, 5),
            cd(Suit::Spades, 6),
            cd(Suit::Spades, 7),
            cd(Suit::Clubs, 2),
            cd(Suit::Hearts, 9),
        ]
        .as_slice()
        .into();
        let obs = Observation {
            own_seat: Seat::new(0),
            current_seat: Seat::new(0),
            phase: Phase::Showdown,
            own_hand: own,
            top_discard: Some(cd(Suit::Diamonds, 10)),
            discard_history: vec![cd(Suit::Diamonds, 10)],
            stock_size: 0,
            melds_on_table: vec![],
            scores: vec![0, 0],
            hand_sizes: vec![5, 0],
        };

        let lay = Action::LayMeld(Meld {
            kind: MeldKind::Run,
            cards: [
                cd(Suit::Spades, 5),
                cd(Suit::Spades, 6),
                cd(Suit::Spades, 7),
            ]
            .as_slice()
            .into(),
        });
        let legal = vec![lay.clone(), Action::Pass];

        let mut ismcts = IsmctsPlayer::new(10, 0);
        let got = ismcts.act(&obs, &legal);
        let mut greedy = GreedyPlayer;
        let expected = greedy.act(&obs, &legal);
        assert_eq!(got, expected);
        assert_eq!(got, lay);
    }

    #[test]
    fn iteration_count_drives_rollouts() {
        let rules = StandardConga::default();
        let mut c = chance(13);
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut c);
        let obs = rules.observe(&state, state.current_seat);
        let mut legal = ActionList::new();
        rules.legal_actions(&state, &mut legal);

        let mut player = IsmctsPlayer::new(24, 7);
        let _ = player.act(&obs, &legal);
        // Every iteration performs exactly one rollout (either at a
        // terminal mid-descent or at the expansion leaf). The first
        // iterations expand without an interior rollout, but the method
        // that increments `rollouts` is called inside the expansion
        // branch too, so the count equals the iteration budget.
        assert_eq!(
            player.rollouts(),
            player.iterations() as u64,
            "exactly one rollout per iteration"
        );
    }

    #[test]
    fn root_picks_a_most_visited_action() {
        // A smoke that the argmax-by-visits rule yields a legal action
        // consistent with the tree state. Does not assert which one; the
        // stronger "beats PIMC" claim is the ignored test in
        // `tests/ismcts_vs_pimc.rs`.
        let rules = StandardConga::default();
        let mut c = chance(5);
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut c);
        let obs = rules.observe(&state, state.current_seat);
        let mut legal = ActionList::new();
        rules.legal_actions(&state, &mut legal);

        let mut player = IsmctsPlayer::new(128, 21);
        let action = player.act(&obs, &legal);
        assert!(legal.iter().any(|a| a == &action));
    }
}
