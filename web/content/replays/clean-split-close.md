+++
title = "Clean split closes the match"
template = "replay.html"
date = 2026-12-02
description = "clean-split-close beats rule-based on the back of two −10 closes, one of them a 33-point swing hand."
[extra]
log = "clean-split-close.jsonl"
agent0 = "clean-split-close"
agent1 = "rule-based"
seed = 11
rules_anchor = "bonuses"
+++

The m6 tactic page in the flesh. Seat 0 (clean-split-close) closes hand 3
with a clean split: −10 for the closer, 23 for rule-based, a 33-point
swing in one close. Rule-based answers with a clean split of its own in
hand 5 — the tactic is not a secret — but seat 0 lands two of them
(hands 3 and 7) and takes the match 52–106 when rule-based busts on the
final hand.

Watch the close cards: the whole edge is *which* card closes the hand,
leaving the rest of the hand splittable. Scrub to the `Close` actions and
check what each seat kept behind.
