// Pure replay-viewer logic (D81): parse the conga-server JSON-lines
// match log, build per-hand `GameLog` payloads for the engine's
// `replayLogToStep`, and drive the scrubber. No DOM, no WASM — pinned
// by Vitest in logic.test.ts.
import type { Action, Bonus, Card, HandResult, Terminal } from "../lib/engine";

// --- JSON-lines record shapes (serde tag = "type") ---------------------

export interface MatchHeaderRecord {
  type: "MatchHeader";
  protocol_version: number;
  ruleset_id: { name: string; version: number; param_hash: number };
  seats: number;
  starting_dealer: number;
  starting_scores: number[];
  seed: number;
}

export interface HandHeaderRecord {
  type: "HandHeader";
  index: number;
  dealer: number;
  starting_scores: number[];
}

export interface ShuffleRecord {
  type: "Shuffle";
  cards: Card[];
}

export interface ActionRecord {
  type: "Action";
  seat: number;
  turn: number;
  action: Action;
}

export interface HandResultRecord {
  type: "HandResult";
  result: HandResult;
}

export interface MatchEndRecord {
  type: "MatchEnd";
  status: { Winner: number } | "InProgress";
  final_scores: number[];
}

export type LogRecord =
  | MatchHeaderRecord
  | HandHeaderRecord
  | ShuffleRecord
  | ActionRecord
  | HandResultRecord
  | MatchEndRecord;

// --- parsed match ------------------------------------------------------

export interface ReplayHand {
  index: number;
  dealer: number;
  startingScores: number[];
  shuffles: Card[][];
  actions: ActionRecord[];
  result: HandResult | null;
}

export interface ReplayMatch {
  rulesetId: MatchHeaderRecord["ruleset_id"];
  seats: number;
  hands: ReplayHand[];
  finalScores: number[];
}

const asRecord = (line: string): LogRecord | null => {
  try {
    const value: unknown = JSON.parse(line);
    if (typeof value !== "object" || value === null) return null;
    return value as LogRecord;
  } catch {
    return null;
  }
};

/**
 * Parse a JSON-lines match log. Anything malformed yields null and
 * the page reports it: a broken log must not half-render.
 */
export function parseReplayLog(text: string): ReplayMatch | null {
  const records = text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .map(asRecord);
  if (records.some((r) => r === null)) return null;

  const header = records.find(
    (r): r is MatchHeaderRecord => r?.type === "MatchHeader",
  );
  if (!header) return null;

  const hands: ReplayHand[] = [];
  let current: ReplayHand | null = null;
  let finalScores: number[] = [];

  for (const rec of records) {
    if (!rec) continue;
    if (rec.type === "HandHeader") {
      current = {
        index: rec.index,
        dealer: rec.dealer,
        startingScores: rec.starting_scores,
        shuffles: [],
        actions: [],
        result: null,
      };
      hands.push(current);
    } else if (rec.type === "Shuffle") {
      if (current) current.shuffles.push(rec.cards);
    } else if (rec.type === "Action") {
      if (current) current.actions.push(rec);
    } else if (rec.type === "HandResult") {
      if (current) current.result = rec.result;
    } else if (rec.type === "MatchEnd") {
      finalScores = rec.final_scores;
    }
  }

  if (hands.some((h) => h.actions.length === 0 || h.shuffles.length === 0 || !h.result)) {
    return null;
  }
  return { rulesetId: header.ruleset_id, seats: header.seats, hands, finalScores };
}

/// Serialize one hand as the `GameLog` JSON the engine's
/// `replayLogToStep` consumes.
export function handGameLogJson(match: ReplayMatch, hand: ReplayHand): string {
  return JSON.stringify({
    ruleset_id: match.rulesetId,
    seats: match.seats,
    dealer: hand.dealer,
    starting_scores: hand.startingScores,
    actions: hand.actions.map((a) => a.action),
    shuffles: hand.shuffles,
  });
}

// --- scrubber ----------------------------------------------------------

/// A frame in the replay: `hand` indexes `match.hands`, `step` counts
/// applied actions (`0` is the deal, `actions.length` the terminal).
export interface ScrubPos {
  hand: number;
  step: number;
}

export function scrubHome(): ScrubPos {
  return { hand: 0, step: 0 };
}

export function scrubEnd(match: ReplayMatch): ScrubPos {
  const hand = match.hands.length - 1;
  return { hand, step: match.hands[hand]?.actions.length ?? 0 };
}

/// One action forward; wraps from a hand's terminal frame to the
/// next hand's deal.
export function scrubNext(match: ReplayMatch, pos: ScrubPos): ScrubPos {
  const hand = match.hands[pos.hand];
  if (!hand) return scrubHome();
  if (pos.step < hand.actions.length) {
    return { hand: pos.hand, step: pos.step + 1 };
  }
  if (pos.hand + 1 < match.hands.length) {
    return { hand: pos.hand + 1, step: 0 };
  }
  return { ...pos };
}

/// One action back; wraps from a hand's deal to the previous hand's
/// terminal frame.
export function scrubPrev(match: ReplayMatch, pos: ScrubPos): ScrubPos {
  if (pos.step > 0) {
    return { hand: pos.hand, step: pos.step - 1 };
  }
  if (pos.hand > 0) {
    const hand = pos.hand - 1;
    return { hand, step: match.hands[hand]?.actions.length ?? 0 };
  }
  return { ...pos };
}

/// Global action index across the match (the number the scrubber
/// displays and the `g` prompt accepts).
export function globalActionIndex(match: ReplayMatch, pos: ScrubPos): number {
  let index = pos.step;
  for (let h = 0; h < pos.hand; h++) {
    index += match.hands[h]?.actions.length ?? 0;
  }
  return index;
}

export function totalActions(match: ReplayMatch): number {
  return match.hands.reduce((sum, h) => sum + h.actions.length, 0);
}

/// `g` prompt: jump to a global action index, clamped into range.
/// Returns null when the input is not a number.
export function scrubGoto(match: ReplayMatch, input: string): ScrubPos | null {
  const target = Number(input);
  if (!Number.isInteger(target) || target < 0) return null;
  let remaining = Math.min(target, totalActions(match));
  for (let h = 0; h < match.hands.length; h++) {
    const len = match.hands[h]?.actions.length ?? 0;
    if (remaining <= len) {
      return { hand: h, step: remaining };
    }
    remaining -= len;
  }
  return scrubEnd(match);
}

/// The action record at a frame, or null on a deal frame.
export function frameAction(match: ReplayMatch, pos: ScrubPos): ActionRecord | null {
  if (pos.step === 0) return null;
  return match.hands[pos.hand]?.actions[pos.step - 1] ?? null;
}

/// Points each seat has accumulated up to (not including) the current
/// hand: the hand's own starting scores, which the log records.
export function matchScoresAt(match: ReplayMatch, pos: ScrubPos): number[] {
  return [...(match.hands[pos.hand]?.startingScores ?? [0, 0])];
}

/// Human line for a frame: the deal, or `seat N — <action>`, or the
/// hand result on the terminal frame. `prevTopDiscard` is the discard
/// top before the action (names the card a `DrawDiscard` takes).
export function describeFrame(
  match: ReplayMatch,
  pos: ScrubPos,
  agents: [string, string],
  prevTopDiscard: Card | null,
  describe: (action: Action, topDiscard: Card | null) => string,
): string {
  const hand = match.hands[pos.hand];
  if (!hand) return "";
  if (pos.step === 0) {
    return `hand ${hand.index + 1} dealt · ${agents[0]} ${hand.startingScores[0]} — ${agents[1]} ${hand.startingScores[1]}`;
  }
  const rec = frameAction(match, pos);
  if (!rec) return "";
  const what = describe(rec.action, prevTopDiscard);
  if (pos.step === hand.actions.length && hand.result) {
    const r = hand.result;
    return `seat ${rec.seat} — ${what} · hand done ${r.points[0]}/${r.points[1]}${bonusNote(r.bonus)}${terminalNote(r.terminal)}`;
  }
  return `seat ${rec.seat} — ${what}`;
}

const bonusNote = (bonus: Bonus | null): string =>
  bonus === "MinusTen" ? " · clean split −10" : bonus === "MinusFifty" ? " · conga −50" : "";

const terminalNote = (terminal: Terminal): string =>
  terminal === "Stalemate" ? " · stalemate" : "";
