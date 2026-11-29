# m8 slice 5: results per seating at 3 and 4 players

Status: **exit test met** (2026-11-29). The design-doc m8 exit test is "Results reported per seating for each player count"; every table below is per seat index, at both seat counts.

## Protocol (D63)

One copy of the solo agent sits among `N - 1` copies of the field agent and is rotated through every seat on the same deal seed. Only the solo agent's seat index varies, because the field copies are interchangeable, so `N` matches cover the seating rather than `N!`.

The statistic is the solo agent's match win rate with a 95% Wilson interval, read against the **`1 / N` fair share** rather than 0.5: a solo agent facing `N - 1` opponents is expected to win one match in `N` if it is no better than them.

- 150 deals per report, so 450 matches at 3 seats and 600 at 4.
- Each hand is dealt only to the seats still at the table, so the stretch between the first elimination and the last is played on a shrinking table (C5, D60).
- Matches are capped at 500 hands and a capped match reports no winner. **No report below contains a single draw**, at either seat count.
- Release build. Reproduce with:

```
cargo test --release -p conga-ai --test multiplayer_regression -- --ignored --nocapture
```

Or one row at a time through the CLI:

```
cargo run --release -p conga-cli -- eval --a rule-based --b greedy --players 4 --games 600 --seed 2052
```

(`--seed` is decimal; 2052 is the `0x804` the test uses.)

## Asserted rows

| Seats | Solo | Field | Solo wins | Win rate | 95% Wilson | Fair share | Verdict |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 3 | greedy | random | 450 / 450 | 100.00% | [99.15%, 100.00%] | 33.33% | above |
| 4 | greedy | random | 600 / 600 | 100.00% | [99.36%, 100.00%] | 25.00% | above |
| 3 | rule-based | random | 450 / 450 | 100.00% | [99.15%, 100.00%] | 33.33% | above |
| 4 | rule-based | random | 600 / 600 | 100.00% | [99.36%, 100.00%] | 25.00% | above |
| 3 | random | greedy | 0 / 450 | 0.00% | [0.00%, 0.85%] | 33.33% | below |
| 4 | random | greedy | 0 / 600 | 0.00% | [0.00%, 0.64%] | 25.00% | below |

Per seat, every one of these is 150/150 or 0/150 at every seat index, so there is nothing to read into the seating. Greedy and rule-based beat a random field from every chair and random loses from every chair.

A match against a random field is short: 3.6 hands at 3 seats and 4.0 at 4, against 12.8 to 14.7 when both sides play a real policy. Random seats bust almost immediately.

## Reported row: rule-based against a greedy field

Not asserted, following the D35 precedent where rule-based turned out to lose to greedy at two seats. It loses here too, and by more as seats are added.

| Seats | Solo wins | Win rate | 95% Wilson | Fair share |
| --- | --- | --- | --- | --- |
| 3 | 93 / 450 | 20.67% | [17.18%, 24.65%] | 33.33% |
| 4 | 96 / 600 | 16.00% | [13.28%, 19.15%] | 25.00% |

Per seat:

| Seats | seat 0 | seat 1 | seat 2 | seat 3 |
| --- | --- | --- | --- | --- |
| 3 | 20.00% | 19.33% | 22.67% | — |
| 4 | 12.00% | 16.00% | 16.67% | 19.33% |

Both intervals sit wholly below the fair share, so this is a real deficit rather than noise. The ratio to the fair share is 0.62 at 3 seats and 0.64 at 4, i.e. roughly the same relative deficit, which matches the 2-player picture (D28 and D38 both measured 34-38% against greedy, a ratio of about 0.7 against a 0.5 fair share). The discard-safety heuristic is not getting worse with more opponents so much as it is simply worse than plain greedy at every table size.

The N=4 column looks like a gradient from seat 0 to seat 3, but the seat-0 and seat-3 intervals overlap ([7.73%, 18.17%] and [13.81%, 26.39%]) and the control below shows a comparable spread with the agent held constant. There is no seat effect to claim here.

## Control: one policy at every seat

Greedy is deterministic and ignores its seed, so the solo agent and the field are the same policy. The `N` matches of one rotation are then literally the same game, and the solo agent wins exactly the one where it happens to sit on the winning seat: the per-seat column is the distribution of *positional* advantage with the agent held constant. This is what makes the per-seat tables above readable, per design-doc gap #9 ("report results per seating and avoid claims of optimal play").

| Seats | Solo wins | seat 0 | seat 1 | seat 2 | seat 3 |
| --- | --- | --- | --- | --- | --- |
| 3 | 150 / 450 = 33.33% | 35.33% | 33.33% | 31.33% | — |
| 4 | 150 / 600 = 25.00% | 28.00% | 24.00% | 18.67% | 29.33% |

The totals are exactly the fair share, which is a property of the protocol and doubles as a harness check: `solo_wins == deals` is asserted. Per seat the spread is 31-35% at 3 seats and 19-29% at 4, with every interval straddling `1 / N`:

| Seats | Widest deviation | That seat's 95% Wilson | Contains 1/N |
| --- | --- | --- | --- |
| 3 | seat 0 at 35.33% | [28.14%, 43.26%] | yes |
| 4 | seat 2 at 18.67% | [13.24%, 25.66%] | yes (just) |

So at 150 deals there is no statistically visible positional advantage at either seat count, and the ±5 pp per-seat scatter is the resolution this sample size buys. Seat 2's low column at 4 seats is the closest to significant; a larger sample would be needed to say whether that is real, and the dealer position (seat 0 deals every first hand, then rotation moves it) is the obvious thing a follow-up would vary.

## Costs

| Report | Matches | Duration |
| --- | --- | --- |
| greedy vs random field, 3 seats | 450 | 11.5 s |
| greedy vs random field, 4 seats | 600 | 17.9 s |
| rule-based vs random field, both | 1050 | 29.8 s |
| random vs greedy field, 3 seats | 450 | 61.4 s |
| random vs greedy field, 4 seats | 600 | 98.6 s |
| rule-based vs greedy field, both | 1050 | 193.9 s |
| control, both | 1050 | 169.9 s |

The whole `#[ignore]`d set runs in 237 s wall-clock on 12 cores, since the test harness runs the seven tests in parallel.

## What is not here

- **score-aware and clean-split-close.** Refused above two seats (D62). Both read the 2-player match equity table, which is indexed by a single pair of scores and therefore describes one opponent; at three or four seats they would pick an arbitrary opponent and report a number that looks like equity and is not. The CLI refuses before the first deal and the agents panic if driven there directly.
- **3-4 player match equity** (design-doc gap #10's fitted function). Out of scope for m8.
- **The `search` ladder above two seats.** `search` and `search-cs` are equity-free and do play at 3 and 4 seats (`conga-ai/tests/multiplayer_agents.rs` runs one through a shrinking 4-seat table), but m7 showed PIMC loses to its own rollout policy through strategy fusion (D37, D58), so there was no reason to spend regression time on it before the search architecture is fixed.
