//! Self-play labelling for the policy head (D54, revised slice 5c).
//!
//! `generate(matches_each, seed)` plays paired-deal self-play of the
//! current ladder top (`score-aware` vs `score-aware` and
//! `clean-split-close` vs `clean-split-close`), encodes every
//! `Phase::Draw` or `Phase::Discard` decision via `encoding::encode`
//! and labels it with the **acting agent's chosen action class**
//! (`action_encoding::action_class`). The trained network is a policy
//! clone: at inference, softmax masked by legal actions, argmax over
//! legal classes.
//!
//! Earlier slice-5 attempts used a value head (hand-end equity, then
//! match outcome) — both lost 0/20 to rule-based because
//! PIMC+value-leaf cannot overcome D37's strategy fusion. A direct
//! policy clone of the ladder-top agents sidesteps the search problem
//! entirely: if the clone matches score-aware's strength, gate 1
//! (beat rule-based, D42) and gate 2 (equal strength at lower cost
//! per decision — no belief sampling or equity lookups in the policy
//! forward) both fall out. See `docs/experiments/m7/slice5_result.md`.
//!
//! Showdown decisions are excluded — the policy is used at search /
//! play time only in Draw and Discard phases.
//!
//! The binary dataset format:
//!
//! | Offset | Size | Content                             |
//! | ------ | ---- | ----------------------------------- |
//! | 0      | 8    | magic bytes `CONGADS1`              |
//! | 8      | 4    | `encoding_version` (LE u32)         |
//! | 12     | 4    | `input_size` (LE u32)               |
//! | 16     | 8    | `num_samples` (LE u64)              |
//! | 24     | ...  | `num_samples × (input_size + 1) × f32` little-endian |
//!
//! Each row is `input_size` encoding f32s followed by one label f32.
//! Python reads this with `np.fromfile(..., dtype=np.float32)` after
//! skipping the 24-byte header (slice 5 training script).

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use conga_core::{Action, Event, HandResult, MatchStatus, Phase, RandomChance, RuleSet, Seat};
use conga_rules::StandardConga;
use conga_server::MatchState;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;
use rayon::prelude::*;

use crate::action_encoding::{NUM_ACTION_CLASSES, action_class};
use crate::belief::BeliefTracker;
use crate::composed::ComposedPlayer;
use crate::encoding::{ENCODING_SIZE, ENCODING_VERSION, encode};
use crate::eval::BaselineAgent;
use crate::player::Player;
use crate::plug::leaf::RolloutLeaf;
use crate::plug::prior::ActionPrior;
use crate::search::IsmctsSearch;
use crate::search::pimc::RolloutPolicy;

/// Magic bytes that mark a conga-ai dataset file. The trailing `1`
/// tracks the binary layout version independently of
/// `ENCODING_VERSION`; bump on any header change.
pub const MAGIC: &[u8; 8] = b"CONGADS1";

/// Byte size of one row on disk: all encoding floats plus one label.
pub const ROW_BYTES: usize = (ENCODING_SIZE + 1) * 4;

/// Byte size of the fixed header before the rows.
pub const HEADER_BYTES: usize = 8 + 4 + 4 + 8;

/// One labelled training example: an encoded observation plus the
/// acting agent's chosen action class (stored as `f32` so the binary
/// row stays homogeneous; the trainer casts it back to an integer
/// class index before computing the cross-entropy loss).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub encoding: [f32; ENCODING_SIZE],
    pub label: f32,
}

impl Sample {
    /// Phase one-hot indices in the encoding layout (D53). Showdown
    /// samples are never emitted by `generate`; this offset is used by
    /// tests to verify that invariant from the written file.
    pub const PHASE_SHOWDOWN_OFFSET: usize = 250;
}

/// Write `samples` to `path` in the binary format documented at the
/// top of this module.
pub fn write_binary(path: &Path, samples: &[Sample]) -> io::Result<()> {
    let mut f = File::create(path)?;
    f.write_all(MAGIC)?;
    f.write_all(&ENCODING_VERSION.to_le_bytes())?;
    f.write_all(&(ENCODING_SIZE as u32).to_le_bytes())?;
    f.write_all(&(samples.len() as u64).to_le_bytes())?;
    let mut buf = Vec::with_capacity(samples.len() * ROW_BYTES);
    for s in samples {
        for v in &s.encoding {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.extend_from_slice(&s.label.to_le_bytes());
    }
    f.write_all(&buf)?;
    Ok(())
}

/// Read a binary dataset file written by [`write_binary`]. Validates
/// magic, `encoding_version` and `input_size` against the current
/// Rust-side consts; returns `io::ErrorKind::InvalidData` on any
/// mismatch.
pub fn read_binary(path: &Path) -> io::Result<Vec<Sample>> {
    let mut f = File::open(path)?;
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad magic bytes: {magic:?}"),
        ));
    }
    let mut buf4 = [0u8; 4];
    f.read_exact(&mut buf4)?;
    let encoding_version = u32::from_le_bytes(buf4);
    if encoding_version != ENCODING_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("encoding_version {encoding_version} != current {ENCODING_VERSION}"),
        ));
    }
    f.read_exact(&mut buf4)?;
    let input_size = u32::from_le_bytes(buf4) as usize;
    if input_size != ENCODING_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("input_size {input_size} != current {ENCODING_SIZE}"),
        ));
    }
    let mut buf8 = [0u8; 8];
    f.read_exact(&mut buf8)?;
    let num_samples = u64::from_le_bytes(buf8) as usize;
    let mut out = Vec::with_capacity(num_samples);
    let mut row = vec![0u8; ROW_BYTES];
    for _ in 0..num_samples {
        f.read_exact(&mut row)?;
        let mut encoding = [0.0f32; ENCODING_SIZE];
        for i in 0..ENCODING_SIZE {
            let b = &row[i * 4..i * 4 + 4];
            encoding[i] = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        let lb = &row[ENCODING_SIZE * 4..(ENCODING_SIZE + 1) * 4];
        let label = f32::from_le_bytes([lb[0], lb[1], lb[2], lb[3]]);
        out.push(Sample { encoding, label });
    }
    Ok(out)
}

/// Agent names driving paired self-play. Each (name, name) pair plays
/// against itself; samples are gathered from both seats. Under the
/// slice-5c action-class labels the training target is literally
/// "the chosen action," so we use the strongest paired-deal agents
/// available: the m5 score-aware agent and the m6 clean-split-close
/// wrapper.
pub const SELF_PLAY_AGENTS: &[&str] = &["score-aware", "clean-split-close"];

/// Play paired-deal self-play of every agent in [`SELF_PLAY_AGENTS`]
/// against itself and return every labelled Draw/Discard decision.
///
/// Rayon-parallel across (agent, match-index) pairs (D43 precedent).
/// Deterministic: the per-match seed is derived from `(seed, agent_idx,
/// match_idx)` so a single call reproduces byte-identical bytes.
pub fn generate(matches_each: u32, seed: u64) -> Vec<Sample> {
    let agents = SELF_PLAY_AGENTS;
    let total = agents.len() as u64 * matches_each as u64;
    (0..total)
        .into_par_iter()
        .flat_map_iter(|k| {
            let agent_idx = (k / matches_each as u64) as usize;
            let match_idx = k % matches_each as u64;
            let per_seed = per_match_seed(seed, agent_idx, match_idx);
            let agent = agents[agent_idx];
            generate_paired_match(agent, agent, per_seed)
        })
        .collect()
}

fn per_match_seed(base: u64, agent_idx: usize, match_idx: u64) -> u64 {
    // Simple, deterministic, independent across (agent, match) pairs.
    base.wrapping_add((agent_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(match_idx.wrapping_mul(0xBF58_476D_1CE4_E5B9))
}

fn generate_paired_match(a_name: &str, b_name: &str, seed: u64) -> Vec<Sample> {
    let rules = StandardConga::default();
    let starting_dealer = Seat::new(0);
    let mut out = generate_match(&rules, a_name, b_name, starting_dealer, seed);
    out.extend(generate_match(
        &rules,
        b_name,
        a_name,
        starting_dealer,
        seed,
    ));
    out
}

fn generate_match(
    rules: &StandardConga,
    agent_seat0: &str,
    agent_seat1: &str,
    starting_dealer: Seat,
    seed: u64,
) -> Vec<Sample> {
    // Distinct seeds per agent instance so same-agent paired matches don't
    // collide. Matches the eval harness pattern.
    let mut a = BaselineAgent::from_name(agent_seat0, seed ^ 0xA11A_B011_B011_A11A)
        .expect("agent name must be known");
    let mut b = BaselineAgent::from_name(agent_seat1, seed ^ 0xB022_B022_B022_B022)
        .expect("agent name must be known");
    let mut tracker0 = BeliefTracker::new(Seat::new(0), 2);
    let mut tracker1 = BeliefTracker::new(Seat::new(1), 2);

    let mut match_state = MatchState::new(2, starting_dealer);
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed));

    let mut samples: Vec<Sample> = Vec::new();
    let mut legal_buf: Vec<Action> = Vec::new();
    let mut events_buf: Vec<Event> = Vec::new();

    while !match_state.is_finished() {
        let mut state = rules.new_hand(&match_state.scores, match_state.dealer, &mut chance);

        loop {
            if let Some(result) = rules.hand_result(&state) {
                match_state.finish_hand(rules, &result);
                deliver_hand_ended(&mut a, &mut b, &mut tracker0, &mut tracker1, &result);
                break;
            }

            let peek = rules.observe(&state, Seat::new(0));
            let current = peek.current_seat;
            let obs = if current.index() == 0 {
                peek
            } else {
                rules.observe(&state, current)
            };

            legal_buf.clear();
            rules.legal_actions(&state, &mut legal_buf);

            let encoded = if matches!(obs.phase, Phase::Draw | Phase::Discard) {
                let tracker = if current.index() == 0 {
                    &tracker0
                } else {
                    &tracker1
                };
                Some(encode(&obs, tracker))
            } else {
                None
            };

            let action = match current.index() {
                0 => a.act(&obs, &legal_buf),
                1 => b.act(&obs, &legal_buf),
                _ => unreachable!("dataset generator only supports 2 seats"),
            };

            if let Some(encoding) = encoded {
                samples.push(Sample {
                    encoding,
                    label: action_class(&action) as f32,
                });
            }

            events_buf.clear();
            rules.apply(&mut state, action, &mut chance, &mut events_buf);
            for ev in &events_buf {
                a.notify(ev);
                b.notify(ev);
                tracker0.notify(ev);
                tracker1.notify(ev);
            }
        }
    }

    debug_assert!(matches!(match_state.status, MatchStatus::Winner(_)));
    samples
}

fn deliver_hand_ended(
    a: &mut BaselineAgent,
    b: &mut BaselineAgent,
    tracker0: &mut BeliefTracker,
    tracker1: &mut BeliefTracker,
    result: &HandResult,
) {
    let evt = Event::HandEnded(result.clone());
    a.notify(&evt);
    b.notify(&evt);
    tracker0.notify(&evt);
    tracker1.notify(&evt);
}

// ---------------------------------------------------------------------------
// Schema v2 (m9 slice B.1, D67/D70)
// ---------------------------------------------------------------------------

/// Magic bytes of the v2 dataset: the AlphaZero-style record with the
/// legal mask, the normalised visit distribution, opponent-card
/// marginals and the outcome labels.
pub const MAGIC_V2: &[u8; 8] = b"CONGADS2";

/// Fixed width of the opponent-marginals block: 40 cards × at most 3
/// opponents, seat-relative (D53 slot order: slot *i* is
/// `Seat((own + i + 1) % N)`), zero-padded when fewer than 4 seats.
pub const MARGINALS_SIZE: usize = 40 * 3;

/// One v2 training example: everything Phase B's three-head network
/// consumes for one search decision (D67).
///
/// - `encoding`: the 261-float seat-relative observation (D53).
/// - `legal_mask`: 124 floats, `1.0` on every action class reachable
///   by some legal action this decision.
/// - `visit_distribution`: 124 floats, the root visit counts
///   aggregated per class and normalised so the sum over legal classes
///   is 1 (the policy head's target).
/// - `opp_marginals`: 120 floats, the belief tracker's per-opponent
///   card marginals estimated by `marginal_samples` state samples
///   (the belief head's target).
/// - `match_outcome`: 0 or 1, the match result from the acting seat's
///   perspective (the value head's target).
/// - `global_reward`: the same match outcome, carried per row so B.2's
///   per-hand reward predictor can select the rows it trains on
///   without a format change; see the module docs for the open
///   interpretation question.
///
/// Rows are only emitted for Draw/Discard decisions where the search
/// produced a tree (D54 excludes Showdown; single-legal fast paths and
/// PIMC have no visit distribution).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleV2 {
    pub encoding: [f32; ENCODING_SIZE],
    pub legal_mask: [f32; NUM_ACTION_CLASSES],
    pub visit_distribution: [f32; NUM_ACTION_CLASSES],
    pub opp_marginals: [f32; MARGINALS_SIZE],
    pub match_outcome: f32,
    pub global_reward: f32,
}

/// Bytes of one v2 row.
pub const ROW_BYTES_V2: usize =
    (ENCODING_SIZE + NUM_ACTION_CLASSES + NUM_ACTION_CLASSES + MARGINALS_SIZE + 2) * 4;

/// Bytes of the v2 header: magic, encoding_version, input_size,
/// num_samples, num_action_classes, marginals_size.
pub const HEADER_BYTES_V2: usize = 8 + 4 + 4 + 8 + 4 + 4;

/// Write `samples` in the v2 binary format.
pub fn write_binary_v2(path: &Path, samples: &[SampleV2]) -> io::Result<()> {
    let mut f = File::create(path)?;
    f.write_all(MAGIC_V2)?;
    f.write_all(&ENCODING_VERSION.to_le_bytes())?;
    f.write_all(&(ENCODING_SIZE as u32).to_le_bytes())?;
    f.write_all(&(samples.len() as u64).to_le_bytes())?;
    f.write_all(&(NUM_ACTION_CLASSES as u32).to_le_bytes())?;
    f.write_all(&(MARGINALS_SIZE as u32).to_le_bytes())?;
    let mut buf = Vec::with_capacity(samples.len() * ROW_BYTES_V2);
    for s in samples {
        for block in [
            &s.encoding[..],
            &s.legal_mask[..],
            &s.visit_distribution[..],
            &s.opp_marginals[..],
        ] {
            for v in block {
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }
        buf.extend_from_slice(&s.match_outcome.to_le_bytes());
        buf.extend_from_slice(&s.global_reward.to_le_bytes());
    }
    f.write_all(&buf)?;
    Ok(())
}

/// Read a v2 dataset file written by [`write_binary_v2`], validating
/// magic, `encoding_version`, `input_size`, `num_action_classes` and
/// `marginals_size` against the current constants.
pub fn read_binary_v2(path: &Path) -> io::Result<Vec<SampleV2>> {
    let mut f = File::open(path)?;
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic)?;
    if &magic != MAGIC_V2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad magic bytes: {magic:?}"),
        ));
    }
    let mut buf4 = [0u8; 4];
    f.read_exact(&mut buf4)?;
    let encoding_version = u32::from_le_bytes(buf4);
    if encoding_version != ENCODING_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("encoding_version {encoding_version} != current {ENCODING_VERSION}"),
        ));
    }
    f.read_exact(&mut buf4)?;
    let input_size = u32::from_le_bytes(buf4) as usize;
    if input_size != ENCODING_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("input_size {input_size} != current {ENCODING_SIZE}"),
        ));
    }
    let mut buf8 = [0u8; 8];
    f.read_exact(&mut buf8)?;
    let num_samples = u64::from_le_bytes(buf8) as usize;
    f.read_exact(&mut buf4)?;
    let num_action_classes = u32::from_le_bytes(buf4) as usize;
    if num_action_classes != NUM_ACTION_CLASSES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("num_action_classes {num_action_classes} != current {NUM_ACTION_CLASSES}"),
        ));
    }
    f.read_exact(&mut buf4)?;
    let marginals_size = u32::from_le_bytes(buf4) as usize;
    if marginals_size != MARGINALS_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("marginals_size {marginals_size} != current {MARGINALS_SIZE}"),
        ));
    }

    let mut out = Vec::with_capacity(num_samples);
    let mut row = vec![0u8; ROW_BYTES_V2];
    fn take<const N: usize>(src: &[f32], pos: &mut usize) -> [f32; N] {
        let mut arr = [0f32; N];
        arr.copy_from_slice(&src[*pos..*pos + N]);
        *pos += N;
        arr
    }
    for _ in 0..num_samples {
        f.read_exact(&mut row)?;
        let floats: Vec<f32> = row
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let mut pos = 0usize;
        let encoding = take::<ENCODING_SIZE>(&floats, &mut pos);
        let legal_mask = take::<NUM_ACTION_CLASSES>(&floats, &mut pos);
        let visit_distribution = take::<NUM_ACTION_CLASSES>(&floats, &mut pos);
        let opp_marginals = take::<MARGINALS_SIZE>(&floats, &mut pos);
        let match_outcome = floats[pos];
        let global_reward = floats[pos + 1];
        out.push(SampleV2 {
            encoding,
            legal_mask,
            visit_distribution,
            opp_marginals,
            match_outcome,
            global_reward,
        });
    }
    Ok(out)
}

/// Knobs of the v2 producer.
#[derive(Debug, Clone)]
pub struct GenerateV2Options {
    /// Paired-deal match pairs; total matches = `2 * matches_each`.
    pub matches_each: u32,
    pub seed: u64,
    /// ISMCTS iterations per decision (the producer refuses PIMC:
    /// flat sampling has no visit distribution to record).
    pub iterations: u32,
    pub c_puct: f32,
    /// Rollout policy of the leaf.
    pub rollout: RolloutPolicy,
    /// Optional opponent weighting handed to the rollout leaf.
    pub opp_weight: Option<f64>,
    /// Belief samples per decision for the opponent marginals.
    pub marginal_samples: u32,
}

impl Default for GenerateV2Options {
    fn default() -> Self {
        GenerateV2Options {
            matches_each: 1,
            seed: 1,
            iterations: 500,
            c_puct: 1.4,
            rollout: RolloutPolicy::CleanSplit,
            opp_weight: None,
            marginal_samples: 32,
        }
    }
}

/// Play paired-deal self-play of the configured ISMCTS producer
/// against itself and record every Draw/Discard decision with a
/// visit distribution (m9 B.1). Rayon-parallel across (match, swap)
/// pairs; deterministic per `seed`. Each match pair replays one
/// chance stream twice with the two agent instances on opposite
/// seats, the same paired-deal protocol as the eval harness.
pub fn generate_v2<P>(opts: &GenerateV2Options, prior: P) -> Vec<SampleV2>
where
    P: ActionPrior + Clone + Sync,
{
    let total = opts.matches_each as u64 * 2;
    (0..total)
        .into_par_iter()
        .flat_map_iter(|k| {
            let match_idx = k / 2;
            let swap = k % 2 == 1;
            let per_seed = per_match_seed(opts.seed, 0, match_idx);
            generate_match_v2(opts, &prior, per_seed, swap)
        })
        .collect()
}

const PRODUCER_SEAT_A_SALT: u64 = 0xA11B_B1A5_B1A5_A11B;
const PRODUCER_SEAT_B_SALT: u64 = 0xB22B_B2B6_B2B6_B22B;
const MARGINALS_SALT: u64 = 0x0B0E_E1F0_0D5A_0000;

type Producer<P> = ComposedPlayer<IsmctsSearch, RolloutLeaf, P>;

fn generate_match_v2<P: ActionPrior + Clone>(
    opts: &GenerateV2Options,
    prior: &P,
    seed: u64,
    swap: bool,
) -> Vec<SampleV2> {
    let rules = StandardConga::default();
    let (seat0_salt, seat1_salt) = if swap {
        (PRODUCER_SEAT_B_SALT, PRODUCER_SEAT_A_SALT)
    } else {
        (PRODUCER_SEAT_A_SALT, PRODUCER_SEAT_B_SALT)
    };
    let leaf = |salt_seeded: u64| -> Producer<P> {
        let mut leaf = RolloutLeaf::new(opts.rollout);
        if let Some(w) = opts.opp_weight {
            leaf = leaf.with_opponent_weight(w);
        }
        ComposedPlayer::new(
            salt_seeded,
            IsmctsSearch::new(opts.iterations).with_c_puct(opts.c_puct),
            leaf,
            prior.clone(),
        )
    };
    let mut a: Producer<P> = leaf(seed ^ seat0_salt);
    let mut b: Producer<P> = leaf(seed ^ seat1_salt);
    // A dedicated RNG for the marginal samples so the producer's
    // belief probing never perturbs the searches' master streams.
    let mut marginal_rng = ChaCha8Rng::seed_from_u64(seed ^ MARGINALS_SALT);

    let mut match_state = MatchState::new(2, Seat::new(0));
    let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(seed));

    // (acting seat, sample with outcome placeholder) — outcomes are
    // stamped once the match has a winner.
    let mut rows: Vec<(u8, SampleV2)> = Vec::new();
    let mut legal_buf: Vec<Action> = Vec::new();
    let mut events_buf: Vec<Event> = Vec::new();

    while !match_state.is_finished() {
        let mut state = rules.new_hand(&match_state.scores, match_state.dealer, &mut chance);
        loop {
            if let Some(result) = rules.hand_result(&state) {
                match_state.finish_hand(&rules, &result);
                let evt = Event::HandEnded(result.clone());
                a.notify(&evt);
                b.notify(&evt);
                break;
            }
            let current = state.current_seat;
            let obs = rules.observe(&state, current);
            legal_buf.clear();
            rules.legal_actions(&state, &mut legal_buf);

            let mut players = [&mut a, &mut b];
            let player = &mut players[current.index() as usize];
            let action = player.act(&obs, &legal_buf);
            let visits = player.last_root_visits().to_vec();

            if !visits.is_empty()
                && matches!(obs.phase, Phase::Draw | Phase::Discard)
                && let Some(sample) = record_row(
                    &obs,
                    &legal_buf,
                    &visits,
                    player.belief().expect("act initialised the belief"),
                    &rules,
                    &mut marginal_rng,
                    opts.marginal_samples,
                )
            {
                rows.push((current.index(), sample));
            }

            events_buf.clear();
            rules.apply(&mut state, action, &mut chance, &mut events_buf);
            for ev in &events_buf {
                a.notify(ev);
                b.notify(ev);
            }
        }
    }

    let winner = match match_state.status {
        MatchStatus::Winner(w) => w,
        // A capped match without a winner has no {0, 1} outcome to
        // label; its rows are dropped (D63's cap makes this rare and
        // the tests' label invariant depends on it).
        MatchStatus::InProgress => return Vec::new(),
    };
    rows.into_iter()
        .map(|(seat, mut s)| {
            let won = if seat == winner.index() { 1.0 } else { 0.0 };
            s.match_outcome = won;
            s.global_reward = won;
            s
        })
        .collect()
}

/// Build one row from a decision's observation, legal list, root
/// visits and belief. Returns `None` when the visits cannot be
/// normalised (zero total, e.g. every legal action unvisited).
#[allow(clippy::too_many_arguments)]
fn record_row(
    obs: &conga_core::Observation,
    legal: &[Action],
    visits: &[(Action, u32)],
    belief: &BeliefTracker,
    rules: &StandardConga,
    marginal_rng: &mut ChaCha8Rng,
    marginal_samples: u32,
) -> Option<SampleV2> {
    let mut legal_mask = [0f32; NUM_ACTION_CLASSES];
    for a in legal {
        legal_mask[action_class(a)] = 1.0;
    }

    // Visits aggregate per class (several Discard(card) actions can
    // share a class when the vocabulary collapses across cards).
    let mut visit_counts = [0f32; NUM_ACTION_CLASSES];
    let mut total = 0u32;
    for (a, n) in visits {
        visit_counts[action_class(a)] += *n as f32;
        total += n;
    }
    if total == 0 {
        return None;
    }
    let scale = 1.0 / total as f32;
    for v in visit_counts.iter_mut() {
        *v *= scale;
    }

    let mut opp_marginals = [0f32; MARGINALS_SIZE];
    belief_marginals(
        belief,
        obs,
        rules,
        marginal_rng,
        marginal_samples,
        &mut opp_marginals,
    );

    Some(SampleV2 {
        encoding: encode(obs, belief),
        legal_mask,
        visit_distribution: visit_counts,
        opp_marginals,
        match_outcome: f32::NAN,
        global_reward: f32::NAN,
    })
}

/// Estimate the per-opponent card marginals from
/// `samples` belief states: `out[slot * 40 + card]` is the frequency
/// with which the opponent in seat-relative slot `slot` held `card`.
/// Slot *i* is `Seat((own + i + 1) % N)` (D53 ordering); slots beyond
/// `N - 1` stay zero.
fn belief_marginals(
    belief: &BeliefTracker,
    obs: &conga_core::Observation,
    rules: &StandardConga,
    rng: &mut ChaCha8Rng,
    samples: u32,
    out: &mut [f32; MARGINALS_SIZE],
) {
    let seats = obs.hand_sizes.len();
    let own = obs.own_seat.index() as usize;
    for _ in 0..samples {
        let state = belief.sample_state(rng, obs, rules);
        for slot in 0..seats.saturating_sub(1) {
            let seat = (own + slot + 1) % seats;
            for card in state.hands[seat].iter() {
                out[slot * 40 + card.index() as usize] += 1.0;
            }
        }
    }
    let k = samples.max(1) as f32;
    for v in out.iter_mut() {
        *v /= k;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UniformPrior;
    use std::env;

    fn tmp_path(name: &str) -> std::path::PathBuf {
        let mut p = env::temp_dir();
        p.push(format!(
            "conga-ai-dataset-{}-{}.bin",
            std::process::id(),
            name
        ));
        p
    }

    fn mk_sample(seed: u8) -> Sample {
        let mut encoding = [0.0f32; ENCODING_SIZE];
        for (i, slot) in encoding.iter_mut().enumerate() {
            *slot = (i as u8 ^ seed) as f32 / 255.0;
        }
        Sample {
            encoding,
            label: seed as f32 / 255.0,
        }
    }

    #[test]
    fn write_read_roundtrip() {
        let samples: Vec<Sample> = (0..10).map(|i| mk_sample(i as u8)).collect();
        let path = tmp_path("roundtrip");
        write_binary(&path, &samples).unwrap();
        let read = read_binary(&path).unwrap();
        assert_eq!(read, samples);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn read_rejects_bad_magic() {
        let path = tmp_path("bad_magic");
        std::fs::write(&path, b"NOPE0000AAAAAAAABBBBBBBB").unwrap();
        let err = read_binary(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn header_bytes_constant_matches_layout() {
        assert_eq!(HEADER_BYTES, 8 + 4 + 4 + 8);
        assert_eq!(ROW_BYTES, (ENCODING_SIZE + 1) * 4);
    }

    #[test]
    fn generate_smoke_is_nonempty_with_finite_encoding() {
        let samples = generate(1, 0);
        assert!(!samples.is_empty(), "generate(1, 0) must produce samples");
        for s in &samples {
            assert!(s.label.is_finite());
            for &v in &s.encoding {
                assert!(v.is_finite(), "encoding slot not finite: {v}");
            }
        }
    }

    #[test]
    fn generate_labels_are_action_classes() {
        use crate::action_encoding::NUM_ACTION_CLASSES;
        let samples = generate(2, 3);
        assert!(!samples.is_empty());
        for s in &samples {
            let class = s.label as usize;
            assert!(
                (s.label - class as f32).abs() < 1e-6,
                "label must be an exact integer class, got {}",
                s.label,
            );
            assert!(
                class < NUM_ACTION_CLASSES,
                "label {class} out of range 0..{NUM_ACTION_CLASSES}",
            );
        }
        let distinct: std::collections::HashSet<usize> =
            samples.iter().map(|s| s.label as usize).collect();
        assert!(
            distinct.len() > 1,
            "expected several action classes present"
        );
    }

    #[test]
    fn generate_excludes_showdown_decisions() {
        let samples = generate(1, 1);
        assert!(!samples.is_empty());
        for s in &samples {
            // Phase block in the encoding: slot 250 is the Showdown
            // one-hot (D53). The generator must never record a Showdown
            // decision — all samples carry Draw (248) or Discard (249).
            assert_eq!(
                s.encoding[Sample::PHASE_SHOWDOWN_OFFSET],
                0.0,
                "sample recorded during Showdown phase"
            );
            let phase_sum = s.encoding[248] + s.encoding[249] + s.encoding[250];
            assert!(
                (phase_sum - 1.0).abs() < 1e-6,
                "phase one-hot must sum to 1.0, got {phase_sum}"
            );
        }
    }

    #[test]
    fn generate_is_deterministic() {
        let a = generate(1, 7);
        let b = generate(1, 7);
        assert_eq!(a, b, "same seed must produce byte-identical samples");
    }

    // ----- schema v2 (m9 B.1) -----

    fn mk_sample_v2(seed: u8) -> SampleV2 {
        let mut encoding = [0.0f32; ENCODING_SIZE];
        for (i, slot) in encoding.iter_mut().enumerate() {
            *slot = (i as u8 ^ seed) as f32 / 255.0;
        }
        let mut legal_mask = [0.0f32; NUM_ACTION_CLASSES];
        let mut visit_distribution = [0.0f32; NUM_ACTION_CLASSES];
        let mut opp_marginals = [0.0f32; MARGINALS_SIZE];
        // Two legal classes, visits split 3:1 across them.
        legal_mask[10] = 1.0;
        legal_mask[20] = 1.0;
        visit_distribution[10] = 0.75;
        visit_distribution[20] = 0.25;
        // Two opponents hold disjoint cards deterministically.
        opp_marginals[3] = 1.0;
        opp_marginals[40 + 7] = 0.5;
        SampleV2 {
            encoding,
            legal_mask,
            visit_distribution,
            opp_marginals,
            match_outcome: (seed % 2) as f32,
            global_reward: (seed % 2) as f32,
        }
    }

    /// The invariants B.1's plan names, checked the same way against
    /// synthetic rows and generated rows.
    fn assert_v2_invariants(samples: &[SampleV2]) {
        for (i, s) in samples.iter().enumerate() {
            let visit_sum: f32 = s.visit_distribution.iter().sum();
            assert!(
                (visit_sum - 1.0).abs() < 1e-5,
                "row {i}: visit distribution must sum to 1 over the legal mask, got {visit_sum}"
            );
            for c in 0..NUM_ACTION_CLASSES {
                assert!(
                    s.visit_distribution[c] <= s.legal_mask[c] + 1e-7,
                    "row {i}: visit mass on illegal class {c}"
                );
                assert!(
                    (s.legal_mask[c] - 0.0).abs() < 1e-7 || (s.legal_mask[c] - 1.0).abs() < 1e-7,
                    "row {i}: legal mask must be 0/1, class {c} = {}",
                    s.legal_mask[c]
                );
            }
            assert!(
                s.match_outcome == 0.0 || s.match_outcome == 1.0,
                "row {i}: match outcome must be 0 or 1, got {}",
                s.match_outcome
            );
            assert!(
                s.global_reward == 0.0 || s.global_reward == 1.0,
                "row {i}: global reward must be 0 or 1, got {}",
                s.global_reward
            );
            for (c, m) in s.opp_marginals.iter().enumerate() {
                assert!(
                    (0.0..=1.0).contains(m),
                    "row {i}: marginal out of [0, 1] at slot {c}: {m}"
                );
            }
        }
    }

    #[test]
    fn write_read_roundtrip_v2() {
        let samples: Vec<SampleV2> = (0..10).map(|i| mk_sample_v2(i as u8)).collect();
        let path = tmp_path("roundtrip_v2");
        write_binary_v2(&path, &samples).unwrap();
        let read = read_binary_v2(&path).unwrap();
        assert_eq!(read, samples);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn read_rejects_bad_magic_v2() {
        let path = tmp_path("bad_magic_v2");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"NOPE0000");
        bytes.extend_from_slice(&[0u8; HEADER_BYTES_V2 - 8]);
        bytes.extend_from_slice(&[0u8; ROW_BYTES_V2]);
        std::fs::write(&path, &bytes).unwrap();
        let err = read_binary_v2(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn synthetic_rows_satisfy_the_invariants() {
        let samples: Vec<SampleV2> = (0..5).map(|i| mk_sample_v2(i as u8)).collect();
        assert_v2_invariants(&samples);
    }

    /// The recording path on a fixed first-turn observation, no match
    /// played: any match driven by ISMCTS costs minutes in a debug
    /// profile (the A.3 lesson), so the wiring is pinned at the row
    /// level and the pipeline tests are `#[ignore]`d below.
    #[test]
    fn record_row_builds_a_normalised_distribution() {
        let rules = StandardConga::default();
        let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(1));
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut chance);
        let obs = rules.observe(&state, state.current_seat);
        let mut list = conga_core::ActionList::new();
        rules.legal_actions(&state, &mut list);
        let legal: Vec<Action> = list.to_vec();
        assert!(legal.len() > 1, "fixture needs a real choice");

        let tracker = BeliefTracker::new(obs.own_seat, 2);
        // Fake visits: 3, 6, 9, ... over the legal actions, so the
        // normalisation is non-trivial and the argmax is the last
        // action.
        let visits: Vec<(Action, u32)> = legal
            .iter()
            .enumerate()
            .map(|(i, a)| (a.clone(), 3 * (i as u32 + 1)))
            .collect();
        let mut rng = ChaCha8Rng::seed_from_u64(2);
        let sample =
            record_row(&obs, &legal, &visits, &tracker, &rules, &mut rng, 8).expect("row built");

        // Distribution invariants (the outcome columns are stamped at
        // match end and are NaN here, so the full
        // `assert_v2_invariants` does not apply to an unstamped row).
        let visit_sum: f32 = sample.visit_distribution.iter().sum();
        assert!(
            (visit_sum - 1.0).abs() < 1e-5,
            "visit distribution must sum to 1, got {visit_sum}"
        );
        for c in 0..NUM_ACTION_CLASSES {
            assert!(
                sample.visit_distribution[c] <= sample.legal_mask[c] + 1e-7,
                "visit mass on illegal class {c}"
            );
        }
        for (i, m) in sample.opp_marginals.iter().enumerate() {
            assert!((0.0..=1.0).contains(m), "marginal {i} out of [0, 1]: {m}");
        }
        assert!(
            sample.match_outcome.is_nan(),
            "outcome stamped at match end"
        );
        assert!(sample.global_reward.is_nan(), "reward stamped at match end");

        for a in &legal {
            assert_eq!(
                sample.legal_mask[action_class(a)],
                1.0,
                "legal action's class must be masked in"
            );
        }
        // The class of the most-visited legal action carries the
        // largest visit share.
        let best = legal.last().expect("non-empty legal");
        let best_class = action_class(best);
        for c in 0..NUM_ACTION_CLASSES {
            if c != best_class {
                assert!(
                    sample.visit_distribution[c] < sample.visit_distribution[best_class],
                    "class {c} must carry less mass than the most-visited class {best_class}"
                );
            }
        }
    }

    #[test]
    fn belief_marginals_are_bounded_frequencies() {
        let rules = StandardConga::default();
        let mut chance = RandomChance::new(ChaCha8Rng::seed_from_u64(3));
        let state = rules.new_hand(&[0, 0], Seat::new(0), &mut chance);
        let obs = rules.observe(&state, state.current_seat);
        let tracker = BeliefTracker::new(obs.own_seat, 2);

        let mut out = [0f32; MARGINALS_SIZE];
        let mut rng = ChaCha8Rng::seed_from_u64(4);
        belief_marginals(&tracker, &obs, &rules, &mut rng, 16, &mut out);
        for (i, v) in out.iter().enumerate() {
            assert!((0.0..=1.0).contains(v), "marginal {i} out of [0, 1]: {v}");
        }
        // Every sample deals each opponent exactly their
        // `hand_sizes` cards, so slot 0's 40 frequencies sum to the
        // opponent's hand size exactly. The starter acts first (C3),
        // so at this fixture the acting seat holds the 8 cards and
        // the opponent the 7.
        let slot0: f32 = out[..40].iter().sum();
        let opp_seat = ((obs.own_seat.index() as usize + 1) % obs.hand_sizes.len()) as u8;
        let expected = obs.hand_sizes[opp_seat as usize] as f32;
        assert!(
            (slot0 - expected).abs() < 1e-5,
            "slot 0 must sum to the opponent hand size {expected}, got {slot0}"
        );
        // At 2 seats only one opponent exists; slots 1 and 2 stay zero.
        assert!(
            out[40..].iter().all(|&v| v == 0.0),
            "absent opponent slots must stay zero"
        );
    }

    /// Manual pipeline check (release): two paired matches at a tiny
    /// budget, invariants and determinism. A debug-profile match is
    /// minutes even at this budget (the A.3 lesson), so this is
    /// ignored like every ISMCTS match-scale test in m9.
    #[test]
    #[ignore = "pipeline check playing full ISMCTS matches; run with --release --ignored --nocapture (~1 min)"]
    fn generated_rows_satisfy_the_invariants_and_are_deterministic() {
        let opts = GenerateV2Options {
            matches_each: 1,
            seed: 11,
            iterations: 2,
            c_puct: 1.4,
            rollout: RolloutPolicy::Greedy,
            opp_weight: None,
            marginal_samples: 4,
        };
        let samples = generate_v2(&opts, UniformPrior::new());
        assert!(!samples.is_empty(), "a paired match must yield rows");
        assert_v2_invariants(&samples);
        // Both seats act, and a decided match labels winners and losers.
        let outcomes: Vec<f32> = samples.iter().map(|s| s.match_outcome).collect();
        assert!(
            outcomes.contains(&1.0) && outcomes.contains(&0.0),
            "a decided match labels winners and losers"
        );
        let again = generate_v2(&opts, UniformPrior::new());
        assert_eq!(samples, again, "same seed must produce byte-identical rows");
    }

    /// Manual smoke at the full producer budget: the committed
    /// `configs/producer_phase_b.toml` settings, 2 paired matches.
    #[test]
    #[ignore = "full-budget producer smoke (~5 min release per match pair); run with --release --ignored --nocapture"]
    fn generate_v2_full_budget_smoke() {
        let opts = GenerateV2Options {
            matches_each: 2,
            seed: 0xB1,
            iterations: 500,
            c_puct: 1.4,
            rollout: RolloutPolicy::CleanSplit,
            opp_weight: None,
            marginal_samples: 32,
        };
        let started = std::time::Instant::now();
        let samples = generate_v2(&opts, UniformPrior::new());
        println!(
            "producer smoke: {} rows from {} matches in {:.1}s ({:.0} rows/s)",
            samples.len(),
            opts.matches_each * 2,
            started.elapsed().as_secs_f64(),
            samples.len() as f64 / started.elapsed().as_secs_f64().max(1e-9),
        );
        assert!(!samples.is_empty());
        assert_v2_invariants(&samples);
    }
}
