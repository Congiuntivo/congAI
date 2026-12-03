//! Agents.
//!
//! m2 shipped the `Player` trait, a `RandomPlayer` and a `run_player`
//! driver. m3 adds the baseline agents (greedy, rule-based) and the
//! evaluation harness. The belief tracker and search agent arrive in
//! m4. m5 adds the 2-player match equity table (D39-D42) and will
//! layer a score-aware agent on top of it.

pub mod action_encoding;
pub mod belief;
pub mod candidates;
pub mod close_helpers;
pub mod composed;
pub mod counterfactual;
pub mod dataset;
pub mod disagreement;
pub mod driver;
pub mod encoding;
pub mod equity;
pub mod eval;
pub mod features;
pub mod greedy;
pub mod player;
pub mod plug;
pub mod policy;
pub mod random;
pub mod rule_based;
pub mod score_aware;
pub mod search;
pub mod validation;
pub mod value_model;

pub use belief::BeliefTracker;
pub use candidates::{CleanSplitCloseWrapper, DEFAULT_CLEAN_SPLIT_SAMPLES};
pub use composed::ComposedPlayer;
pub use counterfactual::{
    CounterfactualRow, CounterfactualSweep, ProbeTarget, probe_position, sweep as sweep_probes,
    write_json as write_counterfactual_json,
};
pub use dataset::{
    SELF_PLAY_AGENTS, Sample, generate as generate_samples, read_binary, write_binary,
};
pub use disagreement::{
    CsvRecord, DisagreementRow, action_label, mine_disagreements, read_csv_rows, write_csv,
};
pub use driver::{DriverError, run_player};
pub use encoding::{ENCODING_SIZE, ENCODING_VERSION, encode};
pub use equity::{EquityTable, committed_table};
pub use eval::{
    BaselineAgent, DEFAULT_MAX_HANDS, DEFAULT_SEARCH_SAMPLES, EvalReport, MatchOutcome,
    PairedResult, RotationBatch, RotationReport, RotationResult, report_from_pairs,
    report_from_rotations, run_batch, run_batch_parallel, run_match, run_match_from, run_match_n,
    run_paired, run_rotation_batch, run_rotation_n, wilson_ci,
};
pub use features::{Features, extract as extract_features};
pub use greedy::GreedyPlayer;
pub use player::Player;
pub use plug::{
    ActionPrior, ComposedConfig, ConfigError, LeafConfig, LeafEvaluator, PolicyNetPrior,
    PriorConfig, RolloutLeaf, RolloutPolicySpec, Search, SearchConfig, SearchDecision,
    UniformPrior, build_player,
};
pub use random::RandomPlayer;
pub use rule_based::RuleBasedPlayer;
pub use score_aware::{DEFAULT_SCORE_AWARE_SAMPLES, ScoreAwarePlayer};
pub use search::{
    DEFAULT_C_PUCT, DEFAULT_ISMCTS_ITERATIONS, IsmctsPlayer, IsmctsSearch, PimcSearch,
    RolloutPolicy, SearchPlayer,
};
pub use validation::{DEFAULT_PAIRS_PER_GATE, ValidationReport, validate_tactic};
pub use value_model::{Activation, Layer, SCHEMA_VERSION, ValueModel, ValueModelError};
