// Unit tests for the extracted `/play` logic (D87, D88). Pure
// functions only: no DOM, no WASM engine. The cursor cases port the
// assertions of the TUI modules the logic mirrors
// (`conga-tui::app`, `conga-tui::actions`), so both front-ends are
// pinned to the same behaviour.
import { describe, expect, it } from "vitest";
import {
  actionBar,
  actionInLegal,
  actionLabel,
  addToMeldVariants,
  cycleStep,
  describeAction,
  initialCursor,
  layMeldVariants,
  matchIsOver,
  moveCursorLeft,
  moveCursorRight,
  parseMatch,
  rebuildHandOrder,
  resolveActivate,
  resolveClose,
  sameAction,
  serializeMatch,
  sessionBar,
  swapCursorLeft,
  swapCursorRight,
  variantLabel,
  type MatchSnapshot,
} from "./logic";
import type { Action } from "../lib/engine";

const AGENTS = ["random", "greedy", "rule-based", "score-aware", "clean-split-close"];

describe("sameAction / actionInLegal / actionLabel", () => {
  it("matches string actions by identity", () => {
    expect(sameAction("DrawStock", "DrawStock")).toBe(true);
    expect(sameAction("DrawStock", "DrawDiscard")).toBe(false);
    expect(sameAction("DrawStock", { Discard: "7D" } as Action)).toBe(false);
  });
  it("matches object actions by variant and payload", () => {
    expect(sameAction({ Discard: "7D" }, { Discard: "7D" })).toBe(true);
    expect(sameAction({ Discard: "7D" }, { Discard: "8D" })).toBe(false);
    expect(sameAction({ Discard: "7D" }, { Close: "7D" })).toBe(false);
  });
  it("matches meld actions including kind and cards", () => {
    const a: Action = { LayMeld: { kind: "Set", cards: ["7C", "7D", "7H"] } };
    expect(sameAction(a, { LayMeld: { kind: "Set", cards: ["7C", "7D", "7H"] } })).toBe(true);
    expect(
      sameAction(a, { LayMeld: { kind: "Run", cards: ["7C", "7D", "7H"] } }),
    ).toBe(false);
  });
  it("finds a present action and rejects an absent one", () => {
    expect(actionInLegal("DrawStock", ["DrawStock"])).toBe(true);
    expect(actionInLegal("DrawDiscard", ["DrawStock"])).toBe(false);
    expect(actionInLegal("DrawStock", [])).toBe(false);
  });
  it("labels card actions with tag and glyph", () => {
    expect(actionLabel("DrawStock")).toBe("DrawStock");
    expect(actionLabel({ Discard: "7D" })).toBe("Discard 7♦");
    expect(actionLabel({ Close: "10H" })).toBe("Close 10♥");
  });
});

describe("cursor movement (ports the TUI semantics)", () => {
  it("left stops at stock", () => {
    expect(moveCursorLeft("stock")).toBe("stock");
    expect(moveCursorLeft("discard")).toBe("stock");
    expect(moveCursorLeft(0)).toBe("discard");
    expect(moveCursorLeft(3)).toBe(2);
  });
  it("right stops at the last hand card", () => {
    expect(moveCursorRight("stock", 3)).toBe("discard");
    expect(moveCursorRight("discard", 3)).toBe(0);
    expect(moveCursorRight("discard", 0)).toBe("discard");
    expect(moveCursorRight(2, 3)).toBe(2);
    expect(moveCursorRight(1, 3)).toBe(2);
  });
});

describe("initialCursor (first slot with a legal action)", () => {
  it("prefers stock, then discard, then the first card", () => {
    expect(initialCursor(["DrawStock", "DrawDiscard"], 7)).toBe("stock");
    expect(initialCursor(["DrawDiscard"], 7)).toBe("discard");
    expect(initialCursor(["Pass"], 7)).toBe(0);
    expect(initialCursor([], 0)).toBe("stock");
  });
});

describe("rebuildHandOrder (display order across observations)", () => {
  it("keeps surviving cards in their displayed order and appends new ones", () => {
    expect(rebuildHandOrder(["a", "b", "c"], ["b", "c", "d"])).toEqual([
      "b",
      "c",
      "d",
    ]);
  });
  it("reorder survives, new cards go to the end", () => {
    expect(rebuildHandOrder(["c", "a", "b"], ["a", "b", "d"])).toEqual([
      "a",
      "b",
      "d",
    ]);
    expect(rebuildHandOrder(["b", "a"], ["a", "b", "c"])).toEqual([
      "b",
      "a",
      "c",
    ]);
  });
  it("empty prior yields the canonical order", () => {
    expect(rebuildHandOrder([], ["x", "y"])).toEqual(["x", "y"]);
  });
});

describe("swapCursorLeft / swapCursorRight (the TUI reorder)", () => {
  it("swaps with the neighbour and the cursor follows the card", () => {
    expect(swapCursorLeft(["a", "b", "c"], 2)).toEqual({
      order: ["a", "c", "b"],
      cursor: 1,
    });
    expect(swapCursorRight(["a", "b", "c"], 0)).toEqual({
      order: ["b", "a", "c"],
      cursor: 1,
    });
  });
  it("does nothing at the edges or on piles", () => {
    expect(swapCursorLeft(["a", "b"], 0)).toBeNull();
    expect(swapCursorLeft(["a", "b"], 5)).toBeNull();
    expect(swapCursorRight(["a", "b"], 1)).toBeNull();
    expect(swapCursorLeft(["a", "b"], "stock")).toBeNull();
    expect(swapCursorRight(["a", "b"], "discard")).toBeNull();
  });
});

describe("resolveActivate (Enter on the pointed tile)", () => {
  it("draws from stock and takes the discard when legal", () => {
    expect(resolveActivate("stock", [], ["DrawStock"])).toEqual({
      ok: true,
      action: "DrawStock",
    });
    expect(resolveActivate("discard", [], ["DrawDiscard"])).toEqual({
      ok: true,
      action: "DrawDiscard",
    });
  });
  it("rejects illegal draws with a message", () => {
    expect(resolveActivate("stock", [], ["DrawDiscard"]).ok).toBe(false);
    expect(resolveActivate("discard", [], ["DrawStock"]).ok).toBe(false);
  });
  it("discards the pointed card when legal", () => {
    expect(resolveActivate(1, ["7D", "8C"], [{ Discard: "8C" }])).toEqual({
      ok: true,
      action: { Discard: "8C" },
    });
  });
  it("rejects an illegal discard and a past-the-end cursor", () => {
    const r = resolveActivate(1, ["7D", "8C"], [{ Discard: "7D" }]);
    expect(r.ok).toBe(false);
    expect(r.message).toBe("8♣ is not a legal discard right now");
    expect(resolveActivate(9, ["7D"], ["Pass"]).message).toBe(
      "cursor is past the end of the hand",
    );
  });
});

describe("resolveClose (c on the pointed card)", () => {
  it("closes the pointed card when legal", () => {
    expect(resolveClose(0, ["7D"], [{ Close: "7D" }])).toEqual({
      ok: true,
      action: { Close: "7D" },
    });
  });
  it("demands a hand card and rejects illegal closes", () => {
    expect(resolveClose("stock", ["7D"], [{ Close: "7D" }]).message).toBe(
      "move the cursor onto a hand card first",
    );
    expect(resolveClose(0, ["7D"], [{ Close: "8C" }]).message).toBe(
      "closing with 7♦ is not legal right now",
    );
  });
});

describe("meld cycle variants (engine truth only)", () => {
  const lay: Action = { LayMeld: { kind: "Set", cards: ["8C", "8D", "8S"] } };
  const add: Action = { AddToMeld: { card: "7H", meld_index: 1 } };

  it("filters the legal list by variant kind", () => {
    expect(layMeldVariants([lay, "Pass", add])).toEqual([lay]);
    expect(addToMeldVariants([lay, "Pass", add])).toEqual([add]);
    expect(layMeldVariants(["Pass"])).toEqual([]);
  });
  it("cycles with wrap-around both ways", () => {
    expect(cycleStep(0, 3, 1)).toBe(1);
    expect(cycleStep(2, 3, 1)).toBe(0);
    expect(cycleStep(0, 3, -1)).toBe(2);
  });
  it("labels variants for the list", () => {
    expect(variantLabel(lay)).toBe("Set: 8♣ 8♦ 8♠");
    expect(variantLabel(add)).toBe("meld [2] ← 7♥");
  });
});

describe("describeAction (log phrasing)", () => {
  it("names the card a DrawDiscard takes", () => {
    expect(describeAction("DrawDiscard", "10H")).toBe("took 10♥");
    expect(describeAction("DrawDiscard", null)).toBe("took the discard");
  });
  it("reads draws, passes and card actions as prose", () => {
    expect(describeAction("DrawStock", null)).toBe("drew from stock");
    expect(describeAction("Pass", null)).toBe("passed");
    expect(describeAction({ Discard: "7D" }, null)).toBe("Discard 7♦");
    expect(describeAction({ Close: "10H" }, null)).toBe("Close 10♥");
  });
  it("describes melds with the variant phrasing", () => {
    const lay: Action = { LayMeld: { kind: "Set", cards: ["8C", "8D", "8S"] } };
    const add: Action = { AddToMeld: { card: "7H", meld_index: 1 } };
    expect(describeAction(lay, null)).toBe("Set: 8♣ 8♦ 8♠");
    expect(describeAction(add, null)).toBe("meld [2] ← 7♥");
  });
});

describe("actionBar", () => {
  const hand = ["7D", "8C"];
  const input = {
    cursor: 1 as const,
    handOrder: hand,
    legal: [{ Discard: "8C" }, { Close: "8C" }, "Pass"] as Action[],
    mode: "idle" as const,
    matchOver: false,
  };
  const byKey = (bar: ReturnType<typeof actionBar>) =>
    Object.fromEntries(bar.map((b) => [b.key, b]));

  it("enables act and close exactly when the pointed card resolves", () => {
    const bar = byKey(actionBar(input));
    expect(bar["↵"].enabled).toBe(true);
    expect(bar.c.enabled).toBe(true);
    expect(bar.c.hot).toBe(true);
    expect(bar.m.enabled).toBe(false);
    expect(bar.a.enabled).toBe(false);
    expect(bar.p.enabled).toBe(true);
    // The in-tile bar carries only the current hand's moves; page
    // controls live in sessionBar.
    expect(Object.keys(bar).sort()).toEqual(["a", "c", "m", "p", "↵"]);
  });

  it("greys out act when the pointed card is not a legal discard", () => {
    const bar = byKey(
      actionBar({ ...input, cursor: 0, legal: [{ Discard: "8C" }] }),
    );
    expect(bar["↵"].enabled).toBe(false);
    expect(bar.c.enabled).toBe(false);
  });

  it("enables meld and add when variants exist", () => {
    const lay: Action = { LayMeld: { kind: "Set", cards: ["7D", "8C", "9S"] } };
    const add: Action = { AddToMeld: { card: "7D", meld_index: 0 } };
    const bar = byKey(actionBar({ ...input, legal: [lay, add] }));
    expect(bar.m.enabled).toBe(true);
    expect(bar.a.enabled).toBe(true);
    expect(bar.p.enabled).toBe(false);
  });

  it("cycle modes collapse the bar to commit and cancel", () => {
    const bar = byKey(actionBar({ ...input, mode: "laymeld" }));
    expect(Object.keys(bar).sort()).toEqual(["esc", "↵"]);
    expect(bar["↵"].enabled).toBe(true);
    expect(bar.esc.enabled).toBe(true);
  });

  it("the session bar carries the page controls, new match gated on match end", () => {
    const live = Object.fromEntries(sessionBar(false).map((b) => [b.key, b]));
    expect(Object.keys(live).sort()).toEqual(["?", "n", "o"]);
    expect(live.o.enabled).toBe(true);
    expect(live["?"].enabled).toBe(true);
    expect(live.n.enabled).toBe(false);
    const over = Object.fromEntries(sessionBar(true).map((b) => [b.key, b]));
    expect(over.n.enabled).toBe(true);
  });
});

describe("match state", () => {
  it("marks a score line over once any seat passed the limit", () => {
    expect(matchIsOver([42, 38])).toBe(false);
    expect(matchIsOver([94, 107])).toBe(true);
    expect(matchIsOver([52, 106])).toBe(true);
    expect(matchIsOver([101, 102])).toBe(true);
  });
});

describe("match persistence", () => {
  const snapshot: MatchSnapshot = {
    version: 1,
    opponent: "clean-split-close",
    matchSeed: "12345678901234567890",
    handNumber: 7,
    dealer: 1,
    matchScores: [42, 38],
  };

  it("round-trips a snapshot through serialize and parse", () => {
    expect(parseMatch(serializeMatch(snapshot), AGENTS)).toEqual(snapshot);
  });

  it("returns null for missing, corrupt or stale entries", () => {
    expect(parseMatch(null, AGENTS)).toBeNull();
    expect(parseMatch("{not json", AGENTS)).toBeNull();
    expect(parseMatch('{"version":2}', AGENTS)).toBeNull();
    expect(
      parseMatch(
        JSON.stringify({ ...snapshot, version: 1, opponent: "mystery-agent" }),
        AGENTS,
      ),
    ).toBeNull();
  });

  it("returns null for out-of-shape fields", () => {
    expect(parseMatch(JSON.stringify({ ...snapshot, matchSeed: "0x10" }), AGENTS)).toBeNull();
    expect(parseMatch(JSON.stringify({ ...snapshot, handNumber: 0 }), AGENTS)).toBeNull();
    expect(parseMatch(JSON.stringify({ ...snapshot, dealer: 5 }), AGENTS)).toBeNull();
    expect(
      parseMatch(JSON.stringify({ ...snapshot, matchScores: [1] }), AGENTS),
    ).toBeNull();
  });
});
