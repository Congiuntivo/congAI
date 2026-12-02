//! Agents.
//!
//! m2 shipped the `Player` trait, a `RandomPlayer` and a `run_player`
//! driver. m3 adds the baseline agents (greedy, rule-based) and the
//! evaluation harness. The belief tracker and search agent arrive in
//! m4. m5 adds the 2-player match equity table (D39-D42) and will
//! layer a score-aware agent on top of it.
//!
//! m11 introduces the `match-harness`, `transport`, `dataset` and
//! `explainability` features. All four are on by default so every
//! existing caller sees the same surface. Turn them off for the
//! `wasm32-unknown-unknown` build (D77, D83): the WASM bundle only
//! needs the agents + `BaselineAgent::from_name`, and the heavy
//! modules behind these features drag in `conga-server`, `rayon` or
//! `csv`, which do not compile for WASM.

pub mod action_encoding;
pub mod belief;
pub mod candidates;
pub mod close_helpers;
#[cfg(feature = "explainability")]
pub mod counterfactual;
#[cfg(feature = "dataset")]
pub mod dataset;
#[cfg(feature = "explainability")]
pub mod disagreement;
#[cfg(feature = "transport")]
pub mod driver;
pub mod encoding;
pub mod equity;
pub mod eval;
#[cfg(feature = "match-harness")]
pub mod eval_harness;
pub mod features;
pub mod greedy;
pub mod player;
pub mod policy;
pub mod random;
pub mod rule_based;
pub mod score_aware;
pub mod search;
#[cfg(feature = "match-harness")]
pub mod validation;
pub mod value_model;

pub use belief::BeliefTracker;
pub use candidates::{CleanSplitCloseWrapper, DEFAULT_CLEAN_SPLIT_SAMPLES};
#[cfg(feature = "explainability")]
pub use counterfactual::{
    CounterfactualRow, CounterfactualSweep, ProbeTarget, probe_position, sweep as sweep_probes,
    write_json as write_counterfactual_json,
};
#[cfg(feature = "dataset")]
pub use dataset::{
    SELF_PLAY_AGENTS, Sample, generate as generate_samples, read_binary, write_binary,
};
#[cfg(feature = "explainability")]
pub use disagreement::{
    CsvRecord, DisagreementRow, action_label, mine_disagreements, read_csv_rows, write_csv,
};
#[cfg(feature = "transport")]
pub use driver::{DriverError, run_player};
pub use encoding::{ENCODING_SIZE, ENCODING_VERSION, encode};
pub use equity::{EquityTable, committed_table};
pub use eval::{
    BaselineAgent, EvalReport, MatchOutcome, PairedResult, report_from_pairs, wilson_ci,
};
#[cfg(feature = "match-harness")]
pub use eval_harness::{
    DEFAULT_MAX_HANDS, RotationBatch, RotationReport, RotationResult, report_from_rotations,
    run_batch, run_match, run_match_from, run_match_n, run_paired, run_rotation_batch,
    run_rotation_n,
};
pub use features::{Features, extract as extract_features};
pub use greedy::GreedyPlayer;
pub use player::Player;
pub use random::RandomPlayer;
pub use rule_based::RuleBasedPlayer;
pub use score_aware::{DEFAULT_SCORE_AWARE_SAMPLES, ScoreAwarePlayer};
pub use search::{RolloutPolicy, SearchPlayer};
#[cfg(feature = "match-harness")]
pub use validation::{DEFAULT_PAIRS_PER_GATE, ValidationReport, validate_tactic};
pub use value_model::{Activation, Layer, SCHEMA_VERSION, ValueModel, ValueModelError};
