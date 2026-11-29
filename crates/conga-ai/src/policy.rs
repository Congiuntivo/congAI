//! `PolicyPlayer`: one-ply policy clone of the m5/m6 ladder-top agents
//! (m7 slice 5c).
//!
//! The committed model at
//! `crates/conga-ai/assets/value_model_v1.json` outputs a
//! `NUM_ACTION_CLASSES`-wide logit vector. On each `act` call, the
//! agent encodes `(obs, belief)`, runs the forward pass, masks the
//! softmax by legal actions' classes and picks the argmax. No PIMC,
//! no rollouts — this architecture sidesteps D37's strategy fusion
//! entirely (see `docs/experiments/m7/slice5_result.md` for why the
//! rollout-leaf value approach misses gate 1).
//!
//! Ties within a class (e.g. several legal `Discard(card)` actions
//! sharing the same class because we collapsed across cards) break
//! by legal-list order, keeping the choice deterministic.

use std::sync::Arc;

use conga_core::{Action, Event, Observation, Phase};

use crate::action_encoding::action_class;
use crate::belief::BeliefTracker;
use crate::encoding::encode;
use crate::greedy::GreedyPlayer;
use crate::player::Player;
use crate::value_model::ValueModel;

#[derive(Debug, Clone)]
pub struct PolicyPlayer {
    model: Arc<ValueModel>,
    belief: Option<BeliefTracker>,
    pending_events: Vec<Event>,
}

impl PolicyPlayer {
    pub fn new(model: Arc<ValueModel>) -> Self {
        Self {
            model,
            belief: None,
            pending_events: Vec::new(),
        }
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

impl Player for PolicyPlayer {
    fn act(&mut self, obs: &Observation, legal: &[Action]) -> Action {
        self.ensure_belief(obs);
        if legal.len() == 1 {
            return legal[0].clone();
        }
        // The training data (D54, slice 5c) covers only Draw/Discard
        // decisions, so the model has no signal for Showdown actions.
        // Fall back to greedy in Showdown.
        if matches!(obs.phase, Phase::Showdown) {
            return GreedyPlayer.act(obs, legal);
        }
        let belief = self.belief.as_ref().expect("belief initialised");
        let x = encode(obs, belief);
        let logits = self.model.forward(&x);
        let mut best = 0usize;
        let mut best_logit = f32::NEG_INFINITY;
        for (i, action) in legal.iter().enumerate() {
            let class = action_class(action);
            let v = logits[class];
            if v > best_logit {
                best_logit = v;
                best = i;
            }
        }
        legal[best].clone()
    }

    fn notify(&mut self, event: &Event) {
        match &mut self.belief {
            Some(b) => b.notify(event),
            None => self.pending_events.push(event.clone()),
        }
    }
}
