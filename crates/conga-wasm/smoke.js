// m11 smoke: load the wasm-pack output in deno and exercise the
// whole whitelisted agent roster end-to-end under WASM.
//
// Deviation note (D83): the plan calls this `smoke.js` with `node`.
// Node is not on the dev machine; deno 2.x is. The script uses only
// the standard `fetch`/`import.meta.url` pattern that wasm-pack's
// `--target web` output expects, so it runs under either runtime.
//
// Coverage first: every whitelisted agent plays a few full hands.
// This is the guard for agent-construction failures under WASM —
// D85's `unreachable` panic (a committed artefact read from a
// filesystem the browser does not have) slipped through slice 1
// because the smoke only played `greedy`, which reads no artefact.
// Then the slice-1 perf batch on `greedy` reports decisions/sec.
//
// Run:
//   wasm-pack build crates/conga-wasm --target web --release
//   deno run --allow-read crates/conga-wasm/smoke.js

import init, {
  new_game,
  submit_action,
  request_ai_move,
  hand_result,
  agent_names,
  game_log_json,
  replay_log_to_step,
} from "./pkg/conga_wasm.js";

const COVER_HANDS = 3;
const PERF_AGENT = "greedy";
const PERF_HANDS = 20;
// Liveness guard, not a tight bound. `greedy` closes in tens of
// actions, but `random` may never close and run to the C4 stalemate
// terminal instead, which measures in the hundreds of actions (454
// at seed 2). The reshuffle cap bounds stalemates, so 2000 leaves
// headroom while still catching a true infinite loop.
const HAND_HARD_CAP = 2000;

await init();

const agents = agent_names();
console.log(`agents: ${agents.join(", ")}`);

// One full agent-vs-itself hand, with the log round-tripped through
// replay_log_to_step to check the terminal snapshot still carries a
// hand result. Returns the action count.
function playHand(agent, seed) {
  const h = new_game(BigInt(seed), "conga-standard");
  let actions = 0;
  for (let step = 0; step < HAND_HARD_CAP; step++) {
    const result = hand_result(h);
    if (result !== null && result !== undefined) break;
    submit_action(h, request_ai_move(h, agent));
    actions++;
  }
  const result = hand_result(h);
  if (result === null || result === undefined) {
    throw new Error(`${agent} hand ${seed} did not terminate within ${HAND_HARD_CAP} actions`);
  }

  const logJson = game_log_json(h);
  const terminalStep = JSON.parse(logJson).actions.length;
  const snap = replay_log_to_step(logJson, terminalStep);
  if (snap.hand_result === null || snap.hand_result === undefined) {
    throw new Error(`terminal snapshot had no hand_result for ${agent} seed ${seed}`);
  }

  h.free();
  return actions;
}

for (const agent of agents) {
  for (let seed = 0; seed < COVER_HANDS; seed++) {
    playHand(agent, seed);
  }
}
console.log(`coverage: ${agents.length} agents x ${COVER_HANDS} hands terminated`);

const start = performance.now();
let totalActions = 0;
for (let seed = 0; seed < PERF_HANDS; seed++) {
  totalActions += playHand(PERF_AGENT, seed);
}
const elapsedSec = (performance.now() - start) / 1000;
const decisionsPerSec = totalActions / elapsedSec;
console.log(
  `${PERF_AGENT}: ${PERF_HANDS} hands in ${elapsedSec.toFixed(2)}s — ${totalActions} actions, ` +
    `${decisionsPerSec.toFixed(0)} dec/s`,
);
console.log("smoke ok");
