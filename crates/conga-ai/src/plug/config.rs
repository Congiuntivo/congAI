//! TOML config format for the plug surface (m9 slice A.3).
//!
//! A `ComposedConfig` names a search, a leaf and a prior. The loader
//! turns it into a `Box<dyn Player>` that the `BaselineAgent::from_path`
//! factory and the `bench-agent` CLI consume.
//!
//! Example (`crates/conga-ai/configs/ismcts-cs.toml`):
//!
//! ```toml
//! [search]
//! kind = "ismcts"
//! iterations = 500
//! c_puct = 1.4
//!
//! [leaf]
//! kind = "rollout"
//! policy = "clean-split"
//!
//! [prior]
//! kind = "uniform"
//! ```
//!
//! Serde drives both parse and serialise, so a round-trip test pins the
//! schema. Unknown fields error out at parse time with `deny_unknown_
//! fields` so a typo in a config does not silently reset a knob.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::composed::ComposedPlayer;
use crate::player::Player;
use crate::plug::leaf::RolloutLeaf;
use crate::plug::prior::{PolicyNetPrior, UniformPrior};
use crate::search::pimc::RolloutPolicy;
use crate::search::{IsmctsSearch, PimcSearch};
use crate::value_model::{ValueModel, ValueModelError, committed_v1};

const fn default_c_puct() -> f32 {
    1.4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SearchConfig {
    Pimc {
        samples: u32,
    },
    Ismcts {
        iterations: u32,
        #[serde(default = "default_c_puct")]
        c_puct: f32,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RolloutPolicySpec {
    Greedy,
    Random,
    CleanSplit,
}

impl From<RolloutPolicySpec> for RolloutPolicy {
    fn from(spec: RolloutPolicySpec) -> Self {
        match spec {
            RolloutPolicySpec::Greedy => RolloutPolicy::Greedy,
            RolloutPolicySpec::Random => RolloutPolicy::Random,
            RolloutPolicySpec::CleanSplit => RolloutPolicy::CleanSplit,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum LeafConfig {
    /// Play rollouts to terminal with the given policy. No value-net
    /// leaf in A.3; Phase B adds it alongside the three-head model.
    Rollout {
        policy: RolloutPolicySpec,
        #[serde(default)]
        opp_weight: Option<f64>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PriorConfig {
    /// `1 / |legal|`.
    Uniform,
    /// Softmax over the model's class logits, masked to legal actions.
    /// When `weights` is absent the committed m7 model (`value_model_v1`)
    /// is used.
    PolicyNet {
        #[serde(default)]
        weights: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposedConfig {
    pub search: SearchConfig,
    pub leaf: LeafConfig,
    pub prior: PriorConfig,
}

impl ComposedConfig {
    pub fn parse(toml_src: &str) -> Result<Self, ConfigError> {
        toml::from_str(toml_src).map_err(ConfigError::Parse)
    }

    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = fs::read_to_string(path).map_err(|e| ConfigError::Io(path.to_owned(), e))?;
        Self::parse(&text)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("ComposedConfig serialises cleanly")
    }
}

/// Build a `Box<dyn Player>` from a parsed config and an agent seed.
pub fn build_player(config: &ComposedConfig, seed: u64) -> Result<Box<dyn Player>, ConfigError> {
    let leaf = match &config.leaf {
        LeafConfig::Rollout { policy, opp_weight } => {
            let mut leaf = RolloutLeaf::new(RolloutPolicy::from(*policy));
            if let Some(w) = opp_weight {
                leaf = leaf.with_opponent_weight(*w);
            }
            leaf
        }
    };

    match &config.prior {
        PriorConfig::Uniform => {
            let prior = UniformPrior::new();
            Ok(wrap_with_search(&config.search, seed, leaf, prior))
        }
        PriorConfig::PolicyNet { weights } => {
            let model = load_model(weights.as_deref())?;
            let prior = PolicyNetPrior::new(model);
            Ok(wrap_with_search(&config.search, seed, leaf, prior))
        }
    }
}

fn load_model(path: Option<&Path>) -> Result<Arc<ValueModel>, ConfigError> {
    match path {
        None => Ok(Arc::new(committed_v1().clone())),
        Some(p) => Ok(Arc::new(
            ValueModel::load_file(p).map_err(ConfigError::Model)?,
        )),
    }
}

fn wrap_with_search<P>(
    search_config: &SearchConfig,
    seed: u64,
    leaf: RolloutLeaf,
    prior: P,
) -> Box<dyn Player>
where
    P: crate::plug::prior::ActionPrior + Send + 'static,
{
    match search_config {
        SearchConfig::Pimc { samples } => Box::new(ComposedPlayer::new(
            seed,
            PimcSearch::new(*samples),
            leaf,
            prior,
        )),
        SearchConfig::Ismcts { iterations, c_puct } => Box::new(ComposedPlayer::new(
            seed,
            IsmctsSearch::new(*iterations).with_c_puct(*c_puct),
            leaf,
            prior,
        )),
    }
}

#[derive(Debug)]
pub enum ConfigError {
    Parse(toml::de::Error),
    Io(PathBuf, io::Error),
    Model(ValueModelError),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Parse(e) => write!(f, "config parse error: {e}"),
            ConfigError::Io(path, e) => write!(f, "config io error on {}: {e}", path.display()),
            ConfigError::Model(e) => write!(f, "value-model load error: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Parse(e) => Some(e),
            ConfigError::Io(_, e) => Some(e),
            ConfigError::Model(e) => Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ismcts_cs_config() {
        let src = r#"
[search]
kind = "ismcts"
iterations = 500
c_puct = 1.4

[leaf]
kind = "rollout"
policy = "clean-split"

[prior]
kind = "uniform"
"#;
        let config = ComposedConfig::parse(src).expect("parse");
        match config.search {
            SearchConfig::Ismcts { iterations, c_puct } => {
                assert_eq!(iterations, 500);
                assert!((c_puct - 1.4).abs() < 1e-6);
            }
            SearchConfig::Pimc { .. } => panic!("expected Ismcts, got Pimc"),
        }
        match config.leaf {
            LeafConfig::Rollout { policy, opp_weight } => {
                assert!(matches!(policy, RolloutPolicySpec::CleanSplit));
                assert_eq!(opp_weight, None);
            }
        }
        assert!(matches!(config.prior, PriorConfig::Uniform));
    }

    #[test]
    fn c_puct_defaults_when_absent() {
        let src = r#"
[search]
kind = "ismcts"
iterations = 100

[leaf]
kind = "rollout"
policy = "greedy"

[prior]
kind = "uniform"
"#;
        let config = ComposedConfig::parse(src).expect("parse");
        match config.search {
            SearchConfig::Ismcts { c_puct, .. } => assert!((c_puct - 1.4).abs() < 1e-6),
            SearchConfig::Pimc { .. } => unreachable!(),
        }
    }

    #[test]
    fn parse_pimc_config() {
        let src = r#"
[search]
kind = "pimc"
samples = 50

[leaf]
kind = "rollout"
policy = "greedy"

[prior]
kind = "uniform"
"#;
        let config = ComposedConfig::parse(src).expect("parse");
        match config.search {
            SearchConfig::Pimc { samples } => assert_eq!(samples, 50),
            SearchConfig::Ismcts { .. } => panic!("expected Pimc"),
        }
    }

    #[test]
    fn unknown_field_rejected() {
        let src = r#"
[search]
kind = "pimc"
samples = 50
bogus = true

[leaf]
kind = "rollout"
policy = "greedy"

[prior]
kind = "uniform"
"#;
        let err = ComposedConfig::parse(src).expect_err("should fail on unknown field");
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn policy_net_defaults_to_committed_v1() {
        let src = r#"
[search]
kind = "pimc"
samples = 3

[leaf]
kind = "rollout"
policy = "greedy"

[prior]
kind = "policy-net"
"#;
        let config = ComposedConfig::parse(src).expect("parse");
        match &config.prior {
            PriorConfig::PolicyNet { weights } => assert!(weights.is_none()),
            PriorConfig::Uniform => panic!("expected PolicyNet"),
        }
        // Build it to confirm the committed model loads.
        let _player = build_player(&config, 0x1).expect("build");
    }

    #[test]
    fn committed_configs_all_load_and_build() {
        use std::path::PathBuf;

        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("configs");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext == "toml")
            })
            .collect();
        assert!(
            !entries.is_empty(),
            "no committed configs in {}; A.3 should ship at least one",
            dir.display()
        );
        for entry in entries {
            let path = entry.path();
            let config = ComposedConfig::load(&path)
                .unwrap_or_else(|e| panic!("load {}: {e}", path.display()));
            let _player = build_player(&config, 0x1)
                .unwrap_or_else(|e| panic!("build {}: {e}", path.display()));
        }
    }

    #[test]
    fn build_player_round_trip_toml_is_parseable() {
        let config = ComposedConfig {
            search: SearchConfig::Ismcts {
                iterations: 200,
                c_puct: 1.4,
            },
            leaf: LeafConfig::Rollout {
                policy: RolloutPolicySpec::CleanSplit,
                opp_weight: None,
            },
            prior: PriorConfig::Uniform,
        };
        let s = config.to_toml();
        let parsed = ComposedConfig::parse(&s).expect("round-trip parse");
        assert!(matches!(
            parsed.search,
            SearchConfig::Ismcts {
                iterations: 200,
                ..
            }
        ));
    }
}
