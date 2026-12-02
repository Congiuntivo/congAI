// Unit tests for the replay-viewer logic (D81). Pure functions only:
// the log parser, the per-hand `GameLog` payload and the scrubber
// state machine. The synthetic log below mirrors the exact shape
// `conga-server` writes (serde tag = "type"); the real committed logs
// are additionally replayed end-to-end by the native test
// `replay_terminal_matches.rs`.
import { describe, expect, it } from "vitest";
import type { Action } from "../lib/engine";
import {
  describeFrame,
  frameAction,
  globalActionIndex,
  handGameLogJson,
  matchScoresAt,
  parseReplayLog,
  scrubEnd,
  scrubGoto,
  scrubHome,
  scrubNext,
  scrubPrev,
  totalActions,
  type ReplayMatch,
} from "./logic";

/// Two hands, three and two actions, mirroring the record shapes of
/// `conga_server::MatchLogRecord`.
const LOG = [
  { type: "MatchHeader", protocol_version: 1, ruleset_id: { name: "conga-standard", version: 1, param_hash: 0 }, seats: 2, starting_dealer: 0, starting_scores: [0, 0], seed: 11 },
  { type: "HandHeader", index: 0, dealer: 0, starting_scores: [0, 0] },
  { type: "Shuffle", cards: ["7C", "8D"] },
  { type: "Action", seat: 1, turn: 0, action: { Discard: "10D" } },
  { type: "Action", seat: 0, turn: 1, action: "DrawStock" },
  { type: "Action", seat: 0, turn: 2, action: { Discard: "10S" } },
  { type: "HandResult", result: { points: [2, 5], closer: 0, bonus: "MinusTen", terminal: "Closed" } },
  { type: "HandHeader", index: 1, dealer: 1, starting_scores: [2, 5] },
  { type: "Shuffle", cards: ["3H", "4S"] },
  { type: "Action", seat: 0, turn: 0, action: "DrawStock" },
  { type: "Action", seat: 0, turn: 1, action: { Close: "4S" } },
  { type: "HandResult", result: { points: [-10, 9], closer: 0, bonus: null, terminal: "Closed" } },
  { type: "MatchEnd", status: { Winner: 0 }, final_scores: [-8, 14] },
]
  .map((r) => JSON.stringify(r))
  .join("\n");

describe("parseReplayLog", () => {
  it("parses a well-formed match into hands with results", () => {
    const match = parseReplayLog(LOG);
    expect(match).not.toBeNull();
    expect(match!.hands).toHaveLength(2);
    expect(match!.hands[0].actions).toHaveLength(3);
    expect(match!.hands[0].shuffles).toEqual([["7C", "8D"]]);
    expect(match!.hands[1].startingScores).toEqual([2, 5]);
    expect(match!.hands[1].result!.bonus).toBeNull();
    expect(match!.finalScores).toEqual([-8, 14]);
  });
  it("rejects malformed input instead of half-rendering", () => {
    expect(parseReplayLog("")).toBeNull();
    expect(parseReplayLog("{not json\n")).toBeNull();
    expect(parseReplayLog(LOG.replace('"MatchHeader"', '"Nope"'))).toBeNull();
    // A hand without a result is not replayable.
    expect(parseReplayLog(LOG.replace(/"HandResult".*\n/, ""))).toBeNull();
  });
});

describe("handGameLogJson", () => {
  it("serializes the GameLog payload the engine replays", () => {
    const match = parseReplayLog(LOG)!;
    const payload = JSON.parse(handGameLogJson(match, match.hands[0]));
    expect(payload).toEqual({
      ruleset_id: { name: "conga-standard", version: 1, param_hash: 0 },
      seats: 2,
      dealer: 0,
      starting_scores: [0, 0],
      actions: [{ Discard: "10D" }, "DrawStock", { Discard: "10S" }],
      shuffles: [["7C", "8D"]],
    });
  });
});

describe("scrubber", () => {
  const match: ReplayMatch = parseReplayLog(LOG)!;

  it("steps forward within a hand and wraps to the next deal", () => {
    expect(scrubNext(match, { hand: 0, step: 0 })).toEqual({ hand: 0, step: 1 });
    expect(scrubNext(match, { hand: 0, step: 3 })).toEqual({ hand: 1, step: 0 });
  });
  it("steps back within a hand and wraps to the previous terminal", () => {
    expect(scrubPrev(match, { hand: 1, step: 2 })).toEqual({ hand: 1, step: 1 });
    expect(scrubPrev(match, { hand: 1, step: 0 })).toEqual({ hand: 0, step: 3 });
  });
  it("stops at the ends", () => {
    expect(scrubNext(match, scrubEnd(match))).toEqual(scrubEnd(match));
    expect(scrubPrev(match, scrubHome())).toEqual(scrubHome());
  });
  it("counts the global action index across hand boundaries", () => {
    expect(globalActionIndex(match, { hand: 0, step: 0 })).toBe(0);
    expect(globalActionIndex(match, { hand: 1, step: 0 })).toBe(3);
    expect(globalActionIndex(match, scrubEnd(match))).toBe(5);
    expect(totalActions(match)).toBe(5);
  });
  it("goes to a global action index, clamping into range", () => {
    expect(scrubGoto(match, "4")).toEqual({ hand: 1, step: 1 });
    expect(scrubGoto(match, "999")).toEqual(scrubEnd(match));
    expect(scrubGoto(match, "-1")).toBeNull();
    expect(scrubGoto(match, "x")).toBeNull();
  });
  it("reports the action record behind a frame, or null on deals", () => {
    expect(frameAction(match, { hand: 0, step: 0 })).toBeNull();
    expect(frameAction(match, { hand: 0, step: 1 })?.action).toEqual({ Discard: "10D" });
    expect(frameAction(match, { hand: 1, step: 2 })?.action).toEqual({ Close: "4S" });
  });
  it("carries the match scores from the hand header", () => {
    expect(matchScoresAt(match, { hand: 0, step: 0 })).toEqual([0, 0]);
    expect(matchScoresAt(match, { hand: 1, step: 0 })).toEqual([2, 5]);
  });
});

describe("describeFrame", () => {
  const match = parseReplayLog(LOG)!;
  const agents: [string, string] = ["you", "bot"];
  const describe = (a: Action, top: string | null): string =>
    a === "DrawStock" ? "drew from stock" : `took ${top ?? "?"}`;

  it("describes the deal", () => {
    expect(describeFrame(match, { hand: 1, step: 0 }, agents, null, describe)).toBe(
      "hand 2 dealt · you 2 — bot 5",
    );
  });
  it("describes an action and marks the terminal frame", () => {
    expect(describeFrame(match, { hand: 0, step: 1 }, agents, "10D", describe)).toBe(
      "seat 1 — took 10D",
    );
    expect(describeFrame(match, { hand: 0, step: 3 }, agents, null, describe)).toContain(
      "hand done 2/5 · clean split −10",
    );
  });
});
