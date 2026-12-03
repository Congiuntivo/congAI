+++
title = "The stalemate war"
template = "replay.html"
date = 2026-12-02
description = "two random agents that never close: stock cycles until the C4 reshuffle cap ends hand after hand. The engine's rarest terminal, on display."
[extra]
log = "stalemate.jsonl"
agent0 = "random"
agent1 = "random"
seed = 4
rules_anchor = "stalemate"
+++

What happens when nobody can close? Each hand cycles draws and
reshuffles until the C4 cap (three reshuffles, then the hand is a
stalemate and scores nothing). This match is the extreme case: sixteen
hands, most of them stalemates, and the match decided only because
random occasionally manages a close.

It is also a size stress test: hands here run to hundreds of actions,
and the viewer replays every one of them from the log in your browser.
