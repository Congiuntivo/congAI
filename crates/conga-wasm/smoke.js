// m11 slice-1 smoke: load the wasm-pack output in deno, play a batch of
// greedy-vs-greedy hands end-to-end, print decisions/sec and the final
// scores.
//
// Deviation note (D83): the plan calls this `smoke.js` with `node`.
// Node is not on the dev machine; deno 2.x is. The script uses only
// the standard `fetch`/`import.meta.url` pattern that wasm-pack's
// `--target web` output expects, so it runs under either runtime.
//
// Run:
//   wasm-pack build crates/conga-wasm --target web --release
//   deno run --allow-read crates/conga-wasm/smoke.js

import init, {
  new_game,
  legal_actions,
  submit_action,
  request_ai_move,
  current_seat,
  hand_result,
  agent_names,
  game_log_json,
  replay_log_to_step,
} from "./pkg/conga_wasm.js";

const HANDS = 20;
const HAND_HARD_CAP = 400;

await init();

const agents = agent_names();
console.log(`agents available at slice 1: ${agents.join(", ")}`);

let totalDecisions = 0;
let totalActions = 0;
const start = performance.now();

for (let seed = 0; seed < HANDS; seed++) {
  const h = new_game(BigInt(seed), "conga-standard");
  let actions = 0;
  for (let step = 0; step < HAND_HARD_CAP; step++) {
    const result = hand_result(h);
    if (result !== null && result !== undefined) break;
    const action = request_ai_move(h, "greedy");
    submit_action(h, action);
    actions++;
    totalDecisions++;
  }
  const result = hand_result(h);
  if (result === null || result === undefined) {
    throw new Error(`hand ${seed} did not terminate within ${HAND_HARD_CAP} actions`);
  }
  totalActions += actions;

  // Round-trip the log through replay_log_to_step and check the
  // terminal snapshot still carries a hand result.
  const logJson = game_log_json(h);
  const terminalStep = JSON.parse(logJson).actions.length;
  const snap = replay_log_to_step(logJson, terminalStep);
  if (snap.hand_result === null || snap.hand_result === undefined) {
    throw new Error(`terminal snapshot had no hand_result for seed ${seed}`);
  }

  h.free();
}

const elapsedSec = (performance.now() - start) / 1000;
const decisionsPerSec = totalDecisions / elapsedSec;
console.log(
  `played ${HANDS} hands in ${elapsedSec.toFixed(2)}s — ${totalActions} actions, ` +
    `${totalDecisions} decisions, ${decisionsPerSec.toFixed(0)} dec/s`,
);
console.log("smoke ok");
