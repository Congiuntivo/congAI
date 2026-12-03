//! Pluggable search surface (m9 slice A.2, D66).
//!
//! Three orthogonal traits decompose a search agent:
//!
//! - [`Search`]: picks an action from `legal` given the observation, the
//!   belief tracker and an inner `LeafEvaluator` plus `ActionPrior`.
//!   Concrete impls: `PimcSearch`, `IsmctsSearch`, `PolicyOnlySearch`.
//! - [`LeafEvaluator`]: produces an equity-unit value at a leaf state.
//!   Concrete impls today: `RolloutLeaf` (wraps `RolloutPolicy` and plays
//!   a rollout to terminal). Phase B adds `ValueNetLeaf`.
//! - [`ActionPrior`]: a normalised prior over the legal action list.
//!   Concrete impls today: `UniformPrior`, `PolicyNetPrior`.
//!
//! [`crate::composed::ComposedPlayer`] composes the three into a
//! [`crate::Player`]. `SearchPlayer`, `IsmctsPlayer` and `PolicyPlayer`
//! stay as thin constructors that build `ComposedPlayer` with the
//! historical defaults so the pre-m9 call sites keep compiling.
//!
//! Trait extraction lands at A.2 because A.1 produced the second concrete
//! search implementation. Per CLAUDE.md "no abstractions for single-use
//! code"; the second use exists now.

pub mod config;
pub mod leaf;
pub mod prior;
pub mod search;

pub use config::{
    ComposedConfig, ConfigError, LeafConfig, PriorConfig, RolloutPolicySpec, SearchConfig,
    build_player,
};
pub use leaf::{LeafEvaluator, RolloutLeaf};
pub use prior::{ActionPrior, PolicyNetPrior, UniformPrior};
pub use search::{Search, SearchDecision};
