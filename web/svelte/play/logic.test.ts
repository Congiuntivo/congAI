// Unit tests for the extracted `/play` logic (D87). Pure functions
// only: no DOM, no WASM engine — the mode machine's engine-facing
// halves stay covered by the headless Rust tests and the deno smoke.
import { describe, expect, it } from "vitest";
import {
  actionBar,
  actionInLegal,
  actionLabel,
  digitIndex,
  parseMatch,
  sameAction,
  serializeMatch,
  type MatchSnapshot,
} from "./logic";
import type { Action } from "../lib/engine";

const AGENTS = ["random", "greedy", "rule-based", "score-aware", "clean-split-close"];

describe("digitIndex", () => {
  it("maps 1-9 to 0-8", () => {
    expect(digitIndex("1")).toBe(0);
    expect(digitIndex("9")).toBe(8);
  });
  it("rejects non-digits", () => {
    expect(digitIndex("0")).toBeNull();
    expect(digitIndex("a")).toBeNull();
    expect(digitIndex("")).toBeNull();
    expect(digitIndex("12")).toBeNull();
  });
});

describe("sameAction", () => {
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
});

describe("actionInLegal", () => {
  it("finds a present action", () => {
    expect(actionInLegal("DrawStock", ["DrawStock"])).toBe(true);
  });
  it("rejects an absent action and an empty list", () => {
    expect(actionInLegal("DrawDiscard", ["DrawStock"])).toBe(false);
    expect(actionInLegal("DrawStock", [])).toBe(false);
  });
});

describe("actionLabel", () => {
  it("labels bare actions by tag", () => {
    expect(actionLabel("DrawStock")).toBe("DrawStock");
  });
  it("labels card actions with tag and glyph", () => {
    expect(actionLabel({ Discard: "7D" })).toBe("Discard 7♦");
    expect(actionLabel({ Close: "10H" })).toBe("Close 10♥");
  });
});

describe("actionBar", () => {
  const barKey = (phase: Parameters<typeof actionBar>[0], legal: Action[]) =>
    Object.fromEntries(
      actionBar(phase, legal, "idle", 0, false).map((b) => [b.key, b]),
    );

  it("draw phase enables both draws when both are legal", () => {
    const bar = barKey("Draw", ["DrawStock", "DrawDiscard"]);
    expect(bar.d.enabled).toBe(true);
    expect(bar.t.enabled).toBe(true);
    expect(bar.c).toBeUndefined();
  });

  it("draw phase greys out an illegal draw", () => {
    const bar = barKey("Draw", ["DrawStock"]);
    expect(bar.d.enabled).toBe(true);
    expect(bar.t.enabled).toBe(false);
  });

  it("discard phase enables close only when a Close is legal, and marks it hot", () => {
    const noClose = barKey("Discard", [{ Discard: "7D" }, { Discard: "8C" }]);
    expect(noClose.x.enabled).toBe(true);
    expect(noClose.c.enabled).toBe(false);
    expect(noClose.c.hot).toBe(false);

    const withClose = barKey("Discard", [{ Discard: "7D" }, { Close: "7D" }]);
    expect(withClose.c.enabled).toBe(true);
    expect(withClose.c.hot).toBe(true);
  });

  it("showdown phase wires meld, add and pass to legality", () => {
    const bar = barKey("Showdown", ["Pass"]);
    expect(bar.m.enabled).toBe(false);
    expect(bar.a.enabled).toBe(false);
    expect(bar.p.enabled).toBe(true);
  });

  it("phase buttons are dead while a pick mode is active, confirm and cancel are not", () => {
    const bar = actionBar("Discard", [{ Discard: "7D" }], "meld", 2, false);
    const byKey = Object.fromEntries(bar.map((b) => [b.key, b]));
    expect(byKey.x.enabled).toBe(false);
    expect(byKey["↵"].enabled).toBe(true);
    expect(byKey.esc.enabled).toBe(true);
    expect(byKey.n.enabled).toBe(false);
  });

  it("meld confirm needs at least one selected card", () => {
    const none = actionBar("Showdown", ["Pass"], "meld", 0, false);
    expect(none.find((b) => b.key === "↵")?.enabled).toBe(false);
    const some = actionBar("Showdown", ["Pass"], "meld", 1, false);
    expect(some.find((b) => b.key === "↵")?.enabled).toBe(true);
  });

  it("new match follows the match-over state", () => {
    const live = barKey("Draw", ["DrawStock"]);
    expect(live.n.enabled).toBe(false);
    const over = actionBar("Draw", ["DrawStock"], "idle", 0, true);
    expect(over.find((b) => b.key === "n")?.enabled).toBe(true);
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
