// Pure `/play` decision logic, extracted from App.svelte so Vitest can
// pin it without a DOM or the WASM engine (D87). Slice 4c ports the
// TUI's cursor interaction (m2 slices 10-11): the same pure rules the
// `conga-tui` actions/driver modules carry, translated to the web
// types, so both front-ends behave identically.
import {
  actionCard,
  actionTag,
  cardGlyph,
  type Action,
  type Card,
} from "../lib/engine";

/// Interaction mode. `idle` is cursor-driven Normal mode; the two
/// cycle modes hold the engine's own filtered legal actions.
export type Mode = "idle" | "laymeld" | "addmeld";

// --- cursor ----------------------------------------------------------

/// Where the cursor sits: a pile tile or a hand display position.
export type CursorPos = "stock" | "discard" | number;

/// Port of `conga_tui::app::initial_cursor`: the first slot that has
/// a legal action.
export function initialCursor(legal: Action[], handSize: number): CursorPos {
  if (actionInLegal("DrawStock", legal)) return "stock";
  if (actionInLegal("DrawDiscard", legal)) return "discard";
  if (handSize > 0) return 0;
  return "stock";
}

/// Port of `AppState::move_cursor_left`: stops at Stock.
export function moveCursorLeft(cursor: CursorPos): CursorPos {
  if (cursor === "stock") return "stock";
  if (cursor === "discard") return "stock";
  if (cursor === 0) return "discard";
  return cursor - 1;
}

/// Port of `AppState::move_cursor_right`: stops at the last hand card.
export function moveCursorRight(cursor: CursorPos, handSize: number): CursorPos {
  if (cursor === "stock") return "discard";
  if (cursor === "discard") return handSize > 0 ? 0 : "discard";
  return cursor + 1 < handSize ? cursor + 1 : cursor;
}

/// Port of `app::rebuild_hand_order`: keep cards that survive (in
/// their displayed order), drop the rest, append newly-dealt cards.
export function rebuildHandOrder(prior: Card[], newHand: Card[]): Card[] {
  const next = prior.filter((c) => newHand.includes(c));
  for (const c of newHand) {
    if (!next.includes(c)) next.push(c);
  }
  return next;
}

/// Result of a reorder: the swapped display order and where the
/// cursor ended up. `null` when there is nothing to swap (non-hand
/// cursor, or already at the edge). Pure so Vitest can pin it.
export interface Swap {
  order: Card[];
  cursor: number;
}

/// Port of `AppState::swap_cursor_left`: the cursor follows the card.
export function swapCursorLeft(order: Card[], cursor: CursorPos): Swap | null {
  if (typeof cursor !== "number" || cursor <= 0 || cursor >= order.length) {
    return null;
  }
  const next = [...order];
  [next[cursor - 1], next[cursor]] = [next[cursor], next[cursor - 1]];
  return { order: next, cursor: cursor - 1 };
}

/// Port of `AppState::swap_cursor_right`.
export function swapCursorRight(order: Card[], cursor: CursorPos): Swap | null {
  if (typeof cursor !== "number" || cursor + 1 >= order.length) {
    return null;
  }
  const next = [...order];
  [next[cursor], next[cursor + 1]] = [next[cursor + 1], next[cursor]];
  return { order: next, cursor: cursor + 1 };
}

// --- action resolution -----------------------------------------------

export function sameAction(a: Action, b: Action): boolean {
  if (typeof a === "string" || typeof b === "string") return a === b;
  const aKey = Object.keys(a)[0];
  const bKey = Object.keys(b)[0];
  if (aKey !== bKey) return false;
  return JSON.stringify(a) === JSON.stringify(b);
}

export function actionInLegal(action: Action, legal: Action[]): boolean {
  return legal.some((l) => sameAction(l, action));
}

/// Human label for the hint line, e.g. "Discard 7♦".
export function actionLabel(action: Action): string {
  const tag = actionTag(action);
  const card = actionCard(action);
  if (card) return `${tag} ${cardGlyph(card)}`;
  return tag;
}

export interface Resolution {
  ok: boolean;
  action?: Action;
  message?: string;
}

const ok = (action: Action): Resolution => ({ ok: true, action });
const reject = (message: string): Resolution => ({ ok: false, message });

/// Port of `conga_tui::actions::resolve_activate`: Enter on the
/// pointed tile — draw from stock, take the discard, or discard the
/// pointed card.
export function resolveActivate(
  cursor: CursorPos,
  handOrder: Card[],
  legal: Action[],
): Resolution {
  if (cursor === "stock") {
    return actionInLegal("DrawStock", legal)
      ? ok("DrawStock")
      : reject("drawing from stock is not legal right now");
  }
  if (cursor === "discard") {
    return actionInLegal("DrawDiscard", legal)
      ? ok("DrawDiscard")
      : reject("drawing from the discard pile is not legal right now");
  }
  const card = handOrder[cursor];
  if (!card) return reject("cursor is past the end of the hand");
  const act: Action = { Discard: card };
  return actionInLegal(act, legal)
    ? ok(act)
    : reject(`${cardGlyph(card)} is not a legal discard right now`);
}

/// Port of `actions::resolve_close`: close with the pointed card.
export function resolveClose(
  cursor: CursorPos,
  handOrder: Card[],
  legal: Action[],
): Resolution {
  if (typeof cursor !== "number") {
    return reject("move the cursor onto a hand card first");
  }
  const card = handOrder[cursor];
  if (!card) return reject("cursor is past the end of the hand");
  const act: Action = { Close: card };
  return actionInLegal(act, legal)
    ? ok(act)
    : reject(`closing with ${cardGlyph(card)} is not legal right now`);
}

// --- meld cycle modes --------------------------------------------------

const isLayMeld = (a: Action) => typeof a === "object" && "LayMeld" in a;
const isAddToMeld = (a: Action) => typeof a === "object" && "AddToMeld" in a;

/// The engine enumerates every legal meld variant; the cycle modes
/// only offer those, so a commit can never fail.
export function layMeldVariants(legal: Action[]): Action[] {
  return legal.filter(isLayMeld);
}

export function addToMeldVariants(legal: Action[]): Action[] {
  return legal.filter(isAddToMeld);
}

/// Cycle movement rotates, mirroring `actions::resolve_cycle`.
export function cycleStep(index: number, length: number, dir: -1 | 1): number {
  return (index + dir + length) % length;
}

/// One line per cycle variant, e.g. `Set: 8♣ 8♦ 8♠` or
/// `meld [2] ← 7♥`.
export function variantLabel(variant: Action): string {
  if (typeof variant === "object" && "LayMeld" in variant) {
    const { kind, cards } = variant.LayMeld;
    return `${kind}: ${cards.map(cardGlyph).join(" ")}`;
  }
  if (typeof variant === "object" && "AddToMeld" in variant) {
    const { card, meld_index } = variant.AddToMeld;
    return `meld [${meld_index + 1}] ← ${cardGlyph(card)}`;
  }
  return actionLabel(variant);
}

/// Log phrasing for an action, resolved against the observation the
/// action was taken from: `took 10♥` answers "did the bot pick my
/// discard", `drew from stock` and `passed` read like prose. Card
/// actions fall back to the tag+glyph form.
export function describeAction(action: Action, topDiscard: Card | null): string {
  if (action === "DrawStock") return "drew from stock";
  if (action === "DrawDiscard") {
    return `took ${topDiscard ? cardGlyph(topDiscard) : "the discard"}`;
  }
  if (action === "Pass") return "passed";
  return variantLabel(action);
}

// --- action bar ---------------------------------------------------------

export type BarClick =
  | { type: "activate" }
  | { type: "close" }
  | { type: "pass" }
  | { type: "laymeld" }
  | { type: "addmeld" }
  | { type: "commit" }
  | { type: "cancel" }
  | { type: "newmatch" }
  | { type: "opponent" }
  | { type: "help" };

export interface BarButton {
  /// Keybinding shown on the button itself.
  key: string;
  label: string;
  click: BarClick;
  enabled: boolean;
  /** Highlighted border: the close button while a close is legal. */
  hot: boolean;
}

export interface BarInput {
  cursor: CursorPos;
  handOrder: Card[];
  legal: Action[];
  mode: Mode;
}

/**
 * The in-tile action bar: only the current hand's moves, five
 * buttons, enabled exactly when that key would resolve to a legal
 * action, so the bar is the legend for the moves and its greyed
 * states are engine truth. Page-level controls (opponent picker,
 * new match, help) live in [`sessionBar`] outside the tile.
 */
export function actionBar(input: BarInput): BarButton[] {
  if (input.mode !== "idle") {
    return [
      {
        key: "↵",
        label: "commit",
        click: { type: "commit" },
        enabled: true,
        hot: false,
      },
      {
        key: "esc",
        label: "cancel",
        click: { type: "cancel" },
        enabled: true,
        hot: false,
      },
    ];
  }
  const close = resolveClose(input.cursor, input.handOrder, input.legal);
  return [
    {
      key: "↵",
      label: "act",
      click: { type: "activate" },
      enabled: resolveActivate(input.cursor, input.handOrder, input.legal).ok,
      hot: false,
    },
    {
      key: "c",
      label: "close",
      click: { type: "close" },
      enabled: close.ok,
      hot: close.ok,
    },
    {
      key: "m",
      label: "meld",
      click: { type: "laymeld" },
      enabled: layMeldVariants(input.legal).length > 0,
      hot: false,
    },
    {
      key: "a",
      label: "add",
      click: { type: "addmeld" },
      enabled: addToMeldVariants(input.legal).length > 0,
      hot: false,
    },
    {
      key: "p",
      label: "pass",
      click: { type: "pass" },
      enabled: actionInLegal("Pass", input.legal),
      hot: false,
    },
  ];
}

/// Page-level controls, outside the game tile: the opponent picker, a
/// new match and the help overlay. Not moves in the current hand, so
/// they do not crowd the in-tile bar. `new match` follows the `n`
/// key: live only once the match has ended.
export function sessionBar(matchOver: boolean): BarButton[] {
  return [
    {
      key: "o",
      label: "opponent",
      click: { type: "opponent" },
      enabled: true,
      hot: false,
    },
    {
      key: "n",
      label: "new match",
      click: { type: "newmatch" },
      enabled: matchOver,
      hot: false,
    },
    {
      key: "?",
      label: "help",
      click: { type: "help" },
      enabled: true,
      hot: false,
    },
  ];
}

// --- match state -------------------------------------------------------

/// A seat over this cumulative score is eliminated; the match ends.
export const ELIMINATION_SCORE = 100;

/// Whether a persisted score line describes a finished match. Used
/// on restore: a saved match whose opponent already busted must not
/// deal another hand.
export function matchIsOver(scores: [number, number]): boolean {
  return scores.some((s) => s > ELIMINATION_SCORE);
}

// --- match persistence ----------------------------------------------

export interface MatchSnapshot {
  version: 1;
  opponent: string;
  /** Decimal string: BigInt does not survive JSON. */
  matchSeed: string;
  handNumber: number;
  dealer: number;
  matchScores: [number, number];
}

export function serializeMatch(snapshot: MatchSnapshot): string {
  return JSON.stringify(snapshot);
}

/**
 * Parse and validate a persisted match. Anything malformed returns
 * null and the caller starts a fresh match: a stale or corrupt
 * localStorage entry must never brick the page.
 */
export function parseMatch(
  raw: string | null,
  agents: string[],
): MatchSnapshot | null {
  if (!raw) return null;
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof data !== "object" || data === null) return null;
  const d = data as Record<string, unknown>;
  if (d.version !== 1) return null;
  if (typeof d.opponent !== "string" || !agents.includes(d.opponent)) {
    return null;
  }
  if (typeof d.matchSeed !== "string" || !/^\d+$/.test(d.matchSeed)) {
    return null;
  }
  if (!Number.isInteger(d.handNumber) || (d.handNumber as number) < 1) {
    return null;
  }
  if (d.dealer !== 0 && d.dealer !== 1) return null;
  if (
    !Array.isArray(d.matchScores) ||
    d.matchScores.length !== 2 ||
    !d.matchScores.every(
      (s) => typeof s === "number" && Number.isFinite(s),
    )
  ) {
    return null;
  }
  return {
    version: 1,
    opponent: d.opponent,
    matchSeed: d.matchSeed,
    handNumber: d.handNumber as number,
    dealer: d.dealer as number,
    matchScores: [d.matchScores[0] as number, d.matchScores[1] as number],
  };
}
