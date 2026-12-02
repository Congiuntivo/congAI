// TS wrapper over `conga-wasm` (D84). The WASM bundle lives at
// `web/static/wasm/`, so Vite does not bundle it; we load the
// generated `conga_wasm.js` module at runtime via a dynamic import
// whose path is resolved from the Tera template at mount time.
//
// Types below mirror what `serde_wasm_bindgen` round-trips from the
// Rust side. `Card`, `Hand`, `Meld` serialise as strings (see
// `crates/conga-core/src/card.rs`, `hand.rs`, `meld.rs`), so this
// file does not need to know the full engine types — just enough to
// let the Svelte view render them.

export type Suit = "Clubs" | "Diamonds" | "Hearts" | "Spades";

/** A card is a short string like `"7D"`, `"10S"` or `"1C"` (ace). */
export type Card = string;

export type MeldKind = "Set" | "Run";
export interface Meld {
  kind: MeldKind;
  cards: Card[];
}

export type Phase = "Draw" | "Discard" | "Showdown";

export interface Observation {
  own_seat: number;
  current_seat: number;
  phase: Phase;
  own_hand: Card[];
  top_discard: Card | null;
  discard_history: Card[];
  stock_size: number;
  melds_on_table: Meld[];
  scores: number[];
  hand_sizes: number[];
}

export type Action =
  | "DrawStock"
  | "DrawDiscard"
  | "Pass"
  | { Discard: Card }
  | { Close: Card }
  | { LayMeld: Meld }
  | { AddToMeld: { card: Card; meld_index: number } };

export type Bonus = "MinusTen" | "MinusFifty";
export type Terminal = "Closed" | "Stalemate";

export interface HandResult {
  points: number[];
  closer: number | null;
  bonus: Bonus | null;
  terminal: Terminal;
}

/** One replayed frame from `replay_log_to_step`: every seat's view of
 *  the state after `step` actions, hidden information included. */
export interface ReplaySnapshot {
  step: number;
  observations_per_seat: Observation[];
  current_seat: number;
  hand_result: HandResult | null;
}

/** Opaque handle. The wasm-bindgen glue tracks the Rust pointer. */
export type JsGameHandle = { readonly __brand: "JsGameHandle" };

export interface Engine {
  newGame(seed: bigint, rulesId: string): JsGameHandle;
  newGameWithScores(
    seed: bigint,
    rulesId: string,
    scores: number[],
    dealer: number,
  ): JsGameHandle;
  legalActions(h: JsGameHandle): Action[];
  submitAction(h: JsGameHandle, action: Action): Observation;
  observation(h: JsGameHandle, seat: number): Observation;
  requestAiMove(h: JsGameHandle, agentName: string): Action;
  currentSeat(h: JsGameHandle): number;
  handResult(h: JsGameHandle): HandResult | null;
  gameLogJson(h: JsGameHandle): string;
  /** Replay a serialized hand log to `step` applied actions and
   *  return every seat's view of that state. */
  replayLogToStep(logJson: string, step: number): ReplaySnapshot;
  agentNames(): string[];
  /** Release the Rust-side memory. The pointer is unusable after. */
  free(h: JsGameHandle): void;
}

interface RawModule {
  default(wasmUrl?: string | URL): Promise<unknown>;
  new_game(seed: bigint, rulesId: string): JsGameHandle;
  new_game_with_scores(
    seed: bigint,
    rulesId: string,
    scores: unknown,
    dealer: number,
  ): JsGameHandle;
  legal_actions(h: JsGameHandle): unknown;
  submit_action(h: JsGameHandle, action: unknown): unknown;
  observation(h: JsGameHandle, seat: number): unknown;
  request_ai_move(h: JsGameHandle, agentName: string): unknown;
  current_seat(h: JsGameHandle): number;
  hand_result(h: JsGameHandle): unknown;
  game_log_json(h: JsGameHandle): string;
  replay_log_to_step(log: string, step: number): unknown;
  agent_names(): unknown;
}

/**
 * Load the WASM engine from a static URL base. `baseUrl` should end
 * with a slash (e.g. `"/wasm/"` or `"/congAI/wasm/"` on GH Pages).
 * The Tera template passes it in from `get_url(path="/wasm/")` so
 * subpath deployments resolve correctly.
 */
export async function loadEngine(baseUrl: string): Promise<Engine> {
  const normalized = baseUrl.endsWith("/") ? baseUrl : baseUrl + "/";
  const url = normalized + "conga_wasm.js";
  // @vite-ignore: path is dynamic at build time; the module lives
  // in the Zola `static/` tree and is served alongside the HTML.
  const m = (await import(/* @vite-ignore */ url)) as RawModule;
  await m.default(normalized + "conga_wasm_bg.wasm");

  return {
    newGame: (seed, rulesId) => m.new_game(seed, rulesId),
    newGameWithScores: (seed, rulesId, scores, dealer) =>
      m.new_game_with_scores(seed, rulesId, scores, dealer),
    legalActions: (h) => m.legal_actions(h) as Action[],
    submitAction: (h, action) => m.submit_action(h, action) as Observation,
    observation: (h, seat) => m.observation(h, seat) as Observation,
    requestAiMove: (h, name) => m.request_ai_move(h, name) as Action,
    currentSeat: (h) => m.current_seat(h),
    handResult: (h) => m.hand_result(h) as HandResult | null,
    gameLogJson: (h) => m.game_log_json(h),
    replayLogToStep: (log, step) =>
      m.replay_log_to_step(log, step) as ReplaySnapshot,
    agentNames: () => m.agent_names() as string[],
    free: (h) => {
      // wasm-bindgen generates a .free() method on the handle class.
      const anyH = h as unknown as { free?: () => void };
      anyH.free?.();
    },
  };
}

// --- Card rendering helpers -------------------------------------

const SUIT_LETTER: Record<string, Suit> = {
  C: "Clubs",
  D: "Diamonds",
  H: "Hearts",
  S: "Spades",
};

const SUIT_GLYPH: Record<Suit, string> = {
  Clubs: "♣",
  Diamonds: "♦",
  Hearts: "♥",
  Spades: "♠",
};

const RANK_LABEL: Record<string, string> = {
  "1": "A",
  "10": "10",
  "11": "J",
  "12": "Q",
  "13": "K",
};

export interface ParsedCard {
  suit: Suit;
  rank: number;
  rankLabel: string;
  isRed: boolean;
}

export function parseCard(card: Card): ParsedCard {
  const rankPart = card.slice(0, card.length - 1);
  const suitPart = card.slice(card.length - 1);
  const suit = SUIT_LETTER[suitPart] ?? "Clubs";
  const rank = Number.parseInt(rankPart, 10);
  return {
    suit,
    rank,
    rankLabel: RANK_LABEL[rankPart] ?? rankPart,
    isRed: suit === "Hearts" || suit === "Diamonds",
  };
}

export function suitGlyph(suit: Suit): string {
  return SUIT_GLYPH[suit];
}

export function cardGlyph(card: Card): string {
  const p = parseCard(card);
  return `${p.rankLabel}${SUIT_GLYPH[p.suit]}`;
}

export function actionTag(action: Action): string {
  if (typeof action === "string") return action;
  return Object.keys(action)[0] ?? "";
}

export function actionCard(action: Action): Card | null {
  if (typeof action === "string") return null;
  if ("Discard" in action) return action.Discard;
  if ("Close" in action) return action.Close;
  if ("AddToMeld" in action) return action.AddToMeld.card;
  return null;
}
