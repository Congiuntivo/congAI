// Pure `/play` decision logic, extracted from App.svelte so Vitest can
// pin it without a DOM or the WASM engine (D87). The component keeps
// only state plumbing: engine calls, keyboard wiring, localStorage.
import {
  actionCard,
  actionTag,
  cardGlyph,
  type Action,
  type Phase,
} from "../lib/engine";

export type Mode = "idle" | "discard" | "close" | "meld" | "addmeld";

export const MODE_LABEL: Record<Mode, string> = {
  idle: "",
  discard: "pick a card to discard (1-9, esc to cancel)",
  close: "pick a card to close with (1-9, esc to cancel)",
  meld: "pick cards for a meld (1-9 to toggle, enter to confirm, esc to cancel)",
  addmeld:
    "pick a table meld (1-9 on meld row) then a hand card (1-9, esc to cancel)",
};

/// Map a digit key to a 0-based hand position. Non-digits return null.
export function digitIndex(key: string): number | null {
  if (!/^[1-9]$/.test(key)) return null;
  return Number.parseInt(key, 10) - 1;
}

/// Structural equality on `Action`: same variant, same payload. The
/// engine serialises actions as one-key objects, so comparing the key
/// plus a JSON round-trip is exact for every variant.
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

// --- Action bar (the mockup's [d]raw [t]ake buttons) ------------------

export type BarClick =
  | { type: "submit"; action: Action }
  | { type: "mode"; mode: Exclude<Mode, "idle"> }
  | { type: "confirm" }
  | { type: "cancel" }
  | { type: "newmatch" };

export interface BarButton {
  /** Keybinding shown on the button itself. */
  key: string;
  label: string;
  click: BarClick;
  enabled: boolean;
  /** Highlighted border: the close button when closing is legal. */
  hot: boolean;
}

const isDiscard = (a: Action) => typeof a === "object" && "Discard" in a;
const isClose = (a: Action) => typeof a === "object" && "Close" in a;
const isLayMeld = (a: Action) => typeof a === "object" && "LayMeld" in a;
const isAddToMeld = (a: Action) => typeof a === "object" && "AddToMeld" in a;

function hasKind(legal: Action[], pred: (a: Action) => boolean): boolean {
  return legal.some(pred);
}

/// Whether any AddToMeld is legal — the mouse path into add-to-meld
/// (clicking a meld row enters the mode directly).
export function hasAddToMeld(legal: Action[]): boolean {
  return hasKind(legal, isAddToMeld);
}

/**
 * The always-visible action bar. Phase buttons mirror the keyboard:
 * enabled exactly when the engine's legal list contains a matching
 * action, dead while a pick-a-card mode is active (as the keys are).
 * `confirm` appears only in meld mode, gated on a non-empty
 * selection. `new match` follows the `n` key: live only once the
 * match has ended.
 */
export function actionBar(
  phase: Phase,
  legal: Action[],
  mode: Mode,
  selectedCount: number,
  matchOver: boolean,
): BarButton[] {
  const buttons: BarButton[] = [];
  const active = mode === "idle";

  if (phase === "Draw") {
    buttons.push(
      {
        key: "d",
        label: "draw",
        click: { type: "submit", action: "DrawStock" },
        enabled: active && actionInLegal("DrawStock", legal),
        hot: false,
      },
      {
        key: "t",
        label: "take",
        click: { type: "submit", action: "DrawDiscard" },
        enabled: active && actionInLegal("DrawDiscard", legal),
        hot: false,
      },
    );
  } else if (phase === "Discard") {
    const closeOk = active && hasKind(legal, isClose);
    buttons.push(
      {
        key: "x",
        label: "discard",
        click: { type: "mode", mode: "discard" },
        enabled: active && hasKind(legal, isDiscard),
        hot: false,
      },
      {
        key: "c",
        label: "close",
        click: { type: "mode", mode: "close" },
        enabled: closeOk,
        hot: closeOk,
      },
    );
  } else if (phase === "Showdown") {
    buttons.push(
      {
        key: "m",
        label: "meld",
        click: { type: "mode", mode: "meld" },
        enabled: active && hasKind(legal, isLayMeld),
        hot: false,
      },
      {
        key: "a",
        label: "add",
        click: { type: "mode", mode: "addmeld" },
        enabled: active && hasKind(legal, isAddToMeld),
        hot: false,
      },
      {
        key: "p",
        label: "pass",
        click: { type: "submit", action: "Pass" },
        enabled: active && actionInLegal("Pass", legal),
        hot: false,
      },
    );
  }

  if (mode !== "idle") {
    if (mode === "meld") {
      buttons.push({
        key: "↵",
        label: "confirm",
        click: { type: "confirm" },
        enabled: selectedCount > 0,
        hot: false,
      });
    }
    buttons.push({
      key: "esc",
      label: "cancel",
      click: { type: "cancel" },
      enabled: true,
      hot: false,
    });
  }

  buttons.push({
    key: "n",
    label: "new match",
    click: { type: "newmatch" },
    enabled: matchOver,
    hot: false,
  });

  return buttons;
}

// --- Match persistence ----------------------------------------------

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
