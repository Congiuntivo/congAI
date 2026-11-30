//! Search agents.
//!
//! Two families ship behind the same `Player` interface:
//! - [`pimc::SearchPlayer`]: flat determinized rollouts from m4 (D33, D37).
//!   Scores every root action against the same sampled world and averages
//!   over `samples` worlds. Keeps strategy fusion (D37) as an unresolved
//!   ceiling at m7; stays on the shelf as the m9 ablation anchor.
//! - [`ismcts::IsmctsPlayer`]: single-observer ISMCTS (m9 Phase A, D66).
//!   One tree keyed by action trajectory, PUCT selection with a uniform
//!   action prior, one belief-sampled determinization per iteration, and
//!   a rollout at the leaf. Structural fix for strategy fusion.
//!
//! The common surface ([`RolloutPolicy`], [`LeafEvaluator`]) lives on the
//! PIMC side today; m9 slice A.2 widens them into traits and both players
//! consume the trait. No trait yet, per D66 ("concrete first, abstract at
//! A.2").

pub mod ismcts;
pub mod pimc;

pub use ismcts::{DEFAULT_C_PUCT, DEFAULT_ISMCTS_ITERATIONS, IsmctsPlayer, IsmctsSearch};
pub use pimc::{DEFAULT_LEAF_DEPTH, LeafEvaluator, PimcSearch, RolloutPolicy, SearchPlayer};
