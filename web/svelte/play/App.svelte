<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import {
    loadEngine,
    parseCard,
    actionTag,
    actionCard,
    type Action,
    type Card,
    type Engine,
    type HandResult,
    type JsGameHandle,
    type Observation,
  } from "../lib/engine";

  type Mode = "idle" | "discard" | "close" | "meld" | "addmeld";

  interface Props {
    wasmBase: string;
  }

  let { wasmBase }: Props = $props();

  const AGENTS = [
    "random",
    "greedy",
    "rule-based",
    "score-aware",
    "clean-split-close",
  ];

  const STORAGE_KEY = "conga-match-v1";
  const AI_DELAY_MS = 60;
  const ELIMINATION_SCORE = 100;

  let engine: Engine | null = $state(null);
  let handle: JsGameHandle | null = $state(null);
  let obs: Observation | null = $state(null);
  let legal: Action[] = $state([]);
  let handResult: HandResult | null = $state(null);
  let error: string | null = $state(null);
  let awaitingAI = $state(false);
  let matchOver = $state(false);

  let mode: Mode = $state("idle");
  let selected: number[] = $state([]);
  let selectedMeldIdx: number | null = $state(null);

  let opponent = $state("clean-split-close");
  let showOpponentPicker = $state(false);
  let opponentPickerIndex = $state(AGENTS.indexOf("clean-split-close"));
  let showHelp = $state(false);

  let matchSeed: bigint = $state(0n);
  let handNumber = $state(1);
  let dealer = $state(0);
  let matchScores: [number, number] = $state([0, 0]);

  let hint = $state("press ? for keys");

  const modeLabel: Record<Mode, string> = {
    idle: "",
    discard: "pick a card to discard (1-9, esc to cancel)",
    close: "pick a card to close with (1-9, esc to cancel)",
    meld: "pick cards for a meld (1-9 to toggle, enter to confirm, esc to cancel)",
    addmeld:
      "pick a table meld (1-9 on meld row) then a hand card (1-9, esc to cancel)",
  };

  onMount(async () => {
    try {
      engine = await loadEngine(wasmBase);
    } catch (e) {
      error = `failed to load engine: ${(e as Error).message ?? e}`;
      return;
    }
    const restored = restoreMatch();
    if (!restored) {
      startNewMatch();
    }
    window.addEventListener("keydown", onKey);
  });

  onDestroy(() => {
    window.removeEventListener("keydown", onKey);
    if (engine && handle) engine.free(handle);
  });

  function startNewMatch(): void {
    matchSeed = BigInt(Math.floor(Math.random() * 0xffff_ffff));
    handNumber = 1;
    dealer = 0;
    matchScores = [0, 0];
    matchOver = false;
    persistMatch();
    openHand();
  }

  function openHand(): void {
    if (!engine) return;
    if (handle) engine.free(handle);
    const seed = matchSeed + BigInt(handNumber);
    handle = engine.newGameWithScores(
      seed,
      "conga-standard",
      [...matchScores],
      dealer,
    );
    handResult = null;
    mode = "idle";
    selected = [];
    selectedMeldIdx = null;
    refreshObs();
    scheduleIfAI();
  }

  function refreshObs(): void {
    if (!engine || !handle) return;
    obs = engine.observation(handle, 0);
    legal = engine.legalActions(handle);
    handResult = engine.handResult(handle);
  }

  function scheduleIfAI(): void {
    if (!obs || obs.current_seat === 0 || handResult) return;
    awaitingAI = true;
    window.setTimeout(aiMove, AI_DELAY_MS);
  }

  function aiMove(): void {
    if (!engine || !handle || !obs) {
      awaitingAI = false;
      return;
    }
    if (handResult || obs.current_seat !== 1) {
      awaitingAI = false;
      return;
    }
    try {
      const action = engine.requestAiMove(handle, opponent);
      engine.submitAction(handle, action);
      hint = `${opponent}: ${actionLabel(action)}`;
    } catch (e) {
      error = `ai ${opponent} failed: ${(e as Error).message ?? e}`;
      awaitingAI = false;
      return;
    }
    awaitingAI = false;
    refreshObs();
    if (handResult) {
      finishHand();
    } else {
      scheduleIfAI();
    }
  }

  function finishHand(): void {
    if (!handResult) return;
    const [p0, p1] = handResult.points;
    matchScores = [matchScores[0] + p0, matchScores[1] + p1];
    const winner = matchScores.findIndex((s) => s > ELIMINATION_SCORE);
    if (winner !== -1) {
      matchOver = true;
      hint =
        winner === 0
          ? `match won: ${matchScores[0]} vs ${matchScores[1]}`
          : `match lost: ${matchScores[0]} vs ${matchScores[1]}`;
      persistMatch();
      return;
    }
    hint = `hand ${handNumber} done · ${p0} / ${p1} · next hand`;
    handNumber += 1;
    dealer = (dealer + 1) % 2;
    persistMatch();
    openHand();
  }

  function submitPlayerAction(action: Action): void {
    if (!engine || !handle) return;
    try {
      engine.submitAction(handle, action);
    } catch (e) {
      error = `illegal: ${(e as Error).message ?? e}`;
      return;
    }
    error = null;
    hint = `you: ${actionLabel(action)}`;
    refreshObs();
    mode = "idle";
    selected = [];
    selectedMeldIdx = null;
    if (handResult) {
      finishHand();
    } else {
      scheduleIfAI();
    }
  }

  function onKey(e: KeyboardEvent): void {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (showOpponentPicker) {
      handlePickerKey(e);
      return;
    }
    if (showHelp) {
      if (e.key === "Escape" || e.key === "?" || e.key === "Enter") {
        showHelp = false;
        e.preventDefault();
      }
      return;
    }
    switch (e.key) {
      case "?":
        showHelp = true;
        e.preventDefault();
        return;
      case "o":
        showOpponentPicker = true;
        opponentPickerIndex = Math.max(0, AGENTS.indexOf(opponent));
        e.preventDefault();
        return;
      case "n":
        if (matchOver) {
          startNewMatch();
          e.preventDefault();
        }
        return;
      case "Escape":
        mode = "idle";
        selected = [];
        selectedMeldIdx = null;
        e.preventDefault();
        return;
    }
    if (!obs || !handle || awaitingAI || matchOver) return;
    if (obs.current_seat !== 0) return;
    if (handResult) return;

    if (mode === "idle") {
      handleIdleKey(e);
    } else if (mode === "discard") {
      handleDiscardKey(e);
    } else if (mode === "close") {
      handleCloseKey(e);
    } else if (mode === "meld") {
      handleMeldKey(e);
    } else if (mode === "addmeld") {
      handleAddMeldKey(e);
    }
  }

  function handleIdleKey(e: KeyboardEvent): void {
    if (!obs) return;
    const phase = obs.phase;
    if (phase === "Draw") {
      if (e.key === "d") {
        trySubmit("DrawStock", e);
      } else if (e.key === "t") {
        trySubmit("DrawDiscard", e);
      }
    } else if (phase === "Discard") {
      if (e.key === "x") {
        mode = "discard";
        hint = modeLabel.discard;
        e.preventDefault();
      } else if (e.key === "c") {
        mode = "close";
        hint = modeLabel.close;
        e.preventDefault();
      }
    } else if (phase === "Showdown") {
      if (e.key === "m") {
        mode = "meld";
        hint = modeLabel.meld;
        e.preventDefault();
      } else if (e.key === "a") {
        mode = "addmeld";
        hint = modeLabel.addmeld;
        e.preventDefault();
      } else if (e.key === "p") {
        trySubmit("Pass", e);
      }
    }
  }

  function handleDiscardKey(e: KeyboardEvent): void {
    if (!obs) return;
    const idx = digitIndex(e.key);
    if (idx === null) return;
    const card = obs.own_hand[idx];
    if (!card) return;
    trySubmit({ Discard: card }, e);
  }

  function handleCloseKey(e: KeyboardEvent): void {
    if (!obs) return;
    const idx = digitIndex(e.key);
    if (idx === null) return;
    const card = obs.own_hand[idx];
    if (!card) return;
    trySubmit({ Close: card }, e);
  }

  function handleMeldKey(e: KeyboardEvent): void {
    if (!obs) return;
    if (e.key === "Enter") {
      if (!selected.length) return;
      const cards: Card[] = selected.map((i) => obs!.own_hand[i]).filter((c): c is Card => !!c);
      // Try Set first, then Run; let the engine reject the wrong one.
      const setAction: Action = { LayMeld: { kind: "Set", cards } };
      const runAction: Action = { LayMeld: { kind: "Run", cards } };
      if (actionInLegal(setAction)) {
        trySubmit(setAction, e);
      } else if (actionInLegal(runAction)) {
        trySubmit(runAction, e);
      } else {
        hint = "those cards do not form a legal meld";
        e.preventDefault();
      }
      return;
    }
    const idx = digitIndex(e.key);
    if (idx === null) return;
    if (!obs.own_hand[idx]) return;
    if (selected.includes(idx)) {
      selected = selected.filter((i) => i !== idx);
    } else {
      selected = [...selected, idx];
    }
    e.preventDefault();
  }

  function handleAddMeldKey(e: KeyboardEvent): void {
    if (!obs) return;
    if (selectedMeldIdx === null) {
      const idx = digitIndex(e.key);
      if (idx === null) return;
      if (!obs.melds_on_table[idx]) return;
      selectedMeldIdx = idx;
      hint = "pick a hand card (1-9) to add to that meld";
      e.preventDefault();
      return;
    }
    const idx = digitIndex(e.key);
    if (idx === null) return;
    const card = obs.own_hand[idx];
    if (!card) return;
    trySubmit({ AddToMeld: { card, meld_index: selectedMeldIdx } }, e);
  }

  function handlePickerKey(e: KeyboardEvent): void {
    switch (e.key) {
      case "j":
      case "ArrowDown":
        opponentPickerIndex = (opponentPickerIndex + 1) % AGENTS.length;
        e.preventDefault();
        break;
      case "k":
      case "ArrowUp":
        opponentPickerIndex =
          (opponentPickerIndex - 1 + AGENTS.length) % AGENTS.length;
        e.preventDefault();
        break;
      case "Enter": {
        const chosen = AGENTS[opponentPickerIndex] ?? opponent;
        if (chosen !== opponent) {
          opponent = chosen;
          startNewMatch();
        }
        showOpponentPicker = false;
        e.preventDefault();
        break;
      }
      case "Escape":
        showOpponentPicker = false;
        e.preventDefault();
        break;
    }
  }

  function trySubmit(action: Action, e: KeyboardEvent): void {
    if (actionInLegal(action)) {
      submitPlayerAction(action);
    } else {
      hint = `${actionLabel(action)} is not legal now`;
    }
    e.preventDefault();
  }

  function actionInLegal(action: Action): boolean {
    return legal.some((l) => sameAction(l, action));
  }

  function sameAction(a: Action, b: Action): boolean {
    if (typeof a === "string" || typeof b === "string") return a === b;
    const aKey = Object.keys(a)[0];
    const bKey = Object.keys(b)[0];
    if (aKey !== bKey) return false;
    return JSON.stringify(a) === JSON.stringify(b);
  }

  function actionLabel(action: Action): string {
    const tag = actionTag(action);
    const card = actionCard(action);
    if (card) return `${tag} ${card}`;
    return tag;
  }

  function digitIndex(key: string): number | null {
    if (!/^[1-9]$/.test(key)) return null;
    return Number.parseInt(key, 10) - 1;
  }

  function persistMatch(): void {
    try {
      window.localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({
          version: 1,
          opponent,
          matchSeed: matchSeed.toString(),
          handNumber,
          dealer,
          matchScores,
        }),
      );
    } catch {
      // storage is best-effort; a refresh resets the match on failure.
    }
  }

  function restoreMatch(): boolean {
    let raw: string | null = null;
    try {
      raw = window.localStorage.getItem(STORAGE_KEY);
    } catch {
      return false;
    }
    if (!raw) return false;
    try {
      const data = JSON.parse(raw);
      if (data.version !== 1) return false;
      if (!AGENTS.includes(data.opponent)) return false;
      opponent = data.opponent;
      matchSeed = BigInt(data.matchSeed);
      handNumber = data.handNumber;
      dealer = data.dealer;
      matchScores = data.matchScores;
      opponentPickerIndex = AGENTS.indexOf(opponent);
      openHand();
      return true;
    } catch {
      return false;
    }
  }

  const SUIT_GLYPHS: Record<string, string> = {
    Clubs: "♣",
    Diamonds: "♦",
    Hearts: "♥",
    Spades: "♠",
  };

  function suitGlyph(suit: string): string {
    return SUIT_GLYPHS[suit] ?? "?";
  }

  function clickHandCard(i: number): void {
    const evt = new KeyboardEvent("keydown", { key: String(i + 1) });
    onKey(evt);
  }
</script>

<div class="play-root">
  {#if error}
    <div class="play-error">
      {error}
    </div>
  {:else if !engine}
    <div class="play-loading">loading engine…</div>
  {:else if obs}
    {@const myHand = obs.own_hand}
    <header class="play-header">
      <span class="play-opponent">
        vs <strong>{opponent}</strong> &middot; hand {handNumber} &middot; dealer seat {dealer}
      </span>
      <span class="play-scores">
        you <strong>{matchScores[0]}</strong> · opp <strong>{matchScores[1]}</strong>
        <span class="play-score-sub">(hand: {obs.scores[0]} / {obs.scores[1]})</span>
      </span>
    </header>

    <section class="play-table">
      <div class="play-opp">
        <span class="play-opp-label">opp</span>
        <span class="play-opp-count">{obs.hand_sizes[1] ?? "?"} cards</span>
      </div>
      <div class="play-midrow">
        <div class="play-pile">
          <span class="play-pile-label">stock</span>
          <span class="play-pile-count mono">{obs.stock_size}</span>
        </div>
        <div class="play-pile">
          <span class="play-pile-label">discard</span>
          {#if obs.top_discard}
            {@const t = parseCard(obs.top_discard)}
            <span class="play-pile-card mono" class:red={t.isRed}>{t.rankLabel}{suitGlyph(t.suit)}</span>
          {:else}
            <span class="play-pile-card mono play-pile-empty">·</span>
          {/if}
        </div>
      </div>

      {#if obs.melds_on_table.length}
        <div class="play-melds">
          <span class="play-melds-label mono">melds on table</span>
          <ol class="play-melds-list">
            {#each obs.melds_on_table as meld, mi}
              <li>
                <span class="play-melds-idx mono">[{mi + 1}]</span>
                <span class="mono">{meld.kind}</span>
                <span class="play-melds-cards">
                  {#each meld.cards as card}
                    {@const p = parseCard(card)}
                    <span class="play-card-mini mono" class:red={p.isRed}>{p.rankLabel}{suitGlyph(p.suit)}</span>
                  {/each}
                </span>
              </li>
            {/each}
          </ol>
        </div>
      {/if}

      <div class="play-hand">
        <span class="play-hand-label">your hand · phase {obs.phase}</span>
        <ol class="play-hand-cards">
          {#each myHand as card, i}
            {@const p = parseCard(card)}
            <li>
              <button
                type="button"
                class="play-card mono"
                class:red={p.isRed}
                class:selected={mode === "meld" && selected.includes(i)}
                onclick={() => clickHandCard(i)}
                tabindex="-1"
              >
                <span class="play-card-key">{i + 1}</span>
                <span class="play-card-face">{p.rankLabel}{suitGlyph(p.suit)}</span>
              </button>
            </li>
          {/each}
        </ol>
      </div>

      <div class="play-hint mono" class:thinking={awaitingAI}>
        {#if matchOver}
          <strong>{hint}</strong> · press <span class="key">n</span> to start a new match
        {:else}
          {hint}
        {/if}
      </div>
    </section>
  {/if}

  {#if showOpponentPicker}
    <div class="overlay" role="dialog" aria-label="Pick opponent">
      <div class="overlay-box mono">
        <h2>Opponent</h2>
        <ul>
          {#each AGENTS as agent, i}
            <li class:on={i === opponentPickerIndex}>
              <span class="key">{i === opponentPickerIndex ? ">" : " "}</span>
              {agent}
            </li>
          {/each}
        </ul>
        <p class="overlay-hint"><span class="key">j</span>/<span class="key">k</span> navigate · <span class="key">Enter</span> select · <span class="key">Esc</span> cancel · changing the opponent starts a new match</p>
      </div>
    </div>
  {/if}

  {#if showHelp}
    <div class="overlay" role="dialog" aria-label="Help">
      <div class="overlay-box overlay-help mono">
        <h2>Keys</h2>
        <dl>
          <dt><span class="key">d</span> / <span class="key">t</span></dt>
          <dd>draw from stock / take top discard</dd>
          <dt><span class="key">x</span></dt>
          <dd>discard mode — then <span class="key">1</span>-<span class="key">9</span> pick card</dd>
          <dt><span class="key">c</span></dt>
          <dd>close mode — then <span class="key">1</span>-<span class="key">9</span> pick close card</dd>
          <dt><span class="key">m</span></dt>
          <dd>meld mode — toggle cards with <span class="key">1</span>-<span class="key">9</span>, confirm with <span class="key">Enter</span></dd>
          <dt><span class="key">a</span></dt>
          <dd>add-to-meld mode — table meld then hand card</dd>
          <dt><span class="key">p</span></dt>
          <dd>pass (showdown only)</dd>
          <dt><span class="key">o</span></dt>
          <dd>opponent picker</dd>
          <dt><span class="key">n</span></dt>
          <dd>new match (only available when a match has ended)</dd>
          <dt><span class="key">Esc</span></dt>
          <dd>cancel the current mode</dd>
          <dt><span class="key">?</span></dt>
          <dd>this help</dd>
        </dl>
      </div>
    </div>
  {/if}
</div>

<style>
  .play-root {
    width: 100%;
    max-width: 1280px;
    margin: 0 auto;
    padding: 32px 20px;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }
  .play-error {
    color: var(--cg-red);
  }
  .play-loading {
    color: var(--cg-sub);
    font-family: var(--cg-font-mono);
  }
  .play-header {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 16px;
    flex-wrap: wrap;
    font-family: var(--cg-font-mono);
    color: var(--cg-sub);
    font-size: 14px;
  }
  .play-header strong {
    color: var(--cg-text);
  }
  .play-score-sub {
    margin-left: 10px;
    color: var(--cg-ov);
  }
  .play-table {
    position: relative;
    border: 1px solid var(--cg-blue);
    border-radius: 4px;
    padding: 36px 24px 24px;
    display: flex;
    flex-direction: column;
    gap: 24px;
    background: var(--cg-base);
  }
  .play-table::before {
    content: "/play";
    position: absolute;
    top: -11px;
    left: 14px;
    padding: 0 8px;
    background: var(--cg-base);
    font-family: var(--cg-font-mono);
    font-size: 13px;
    color: var(--cg-blue);
  }
  .play-opp {
    display: flex;
    gap: 12px;
    align-items: baseline;
    font-family: var(--cg-font-mono);
    color: var(--cg-sub);
  }
  .play-opp-label {
    color: var(--cg-ov);
  }
  .play-opp-count {
    color: var(--cg-text);
  }
  .play-midrow {
    display: flex;
    gap: 32px;
  }
  .play-pile {
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: flex-start;
  }
  .play-pile-label {
    font-family: var(--cg-font-mono);
    font-size: 12px;
    color: var(--cg-sub);
  }
  .play-pile-count,
  .play-pile-card {
    display: inline-flex;
    width: 54px;
    height: 72px;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    font-size: 20px;
    color: var(--cg-text);
    background: var(--cg-mantle);
  }
  .play-pile-empty {
    color: var(--cg-ov);
  }
  .play-melds {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .play-melds-label {
    font-size: 12px;
    color: var(--cg-sub);
  }
  .play-melds-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .play-melds-list li {
    display: flex;
    gap: 10px;
    align-items: center;
    color: var(--cg-sub);
  }
  .play-melds-idx {
    color: var(--cg-blue);
  }
  .play-melds-cards {
    display: inline-flex;
    gap: 4px;
  }
  .play-card-mini {
    display: inline-flex;
    padding: 2px 6px;
    background: var(--cg-mantle);
    border-radius: 3px;
    color: var(--cg-text);
  }
  .play-hand {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .play-hand-label {
    font-family: var(--cg-font-mono);
    font-size: 12px;
    color: var(--cg-sub);
  }
  .play-hand-cards {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .play-card {
    position: relative;
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 54px;
    height: 72px;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    background: var(--cg-mantle);
    color: var(--cg-text);
    font-family: var(--cg-font-mono);
    font-size: 20px;
    cursor: pointer;
    padding: 0;
    gap: 4px;
  }
  .play-card.red {
    color: var(--cg-red);
  }
  .play-card.selected {
    border-color: var(--cg-blue);
    outline: 1px solid var(--cg-blue);
  }
  .play-card-key {
    font-size: 10px;
    color: var(--cg-ov);
  }
  .play-card-face {
    font-size: 22px;
  }
  .play-hint {
    font-size: 13px;
    color: var(--cg-sub);
    min-height: 18px;
  }
  .play-hint.thinking {
    color: var(--cg-peach);
  }
  .red {
    color: var(--cg-red);
  }

  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.5);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 10;
  }
  .overlay-box {
    background: var(--cg-base);
    border: 1px solid var(--cg-blue);
    border-radius: 4px;
    padding: 20px 24px;
    min-width: 320px;
    max-width: 480px;
    color: var(--cg-text);
  }
  .overlay-box h2 {
    margin: 0 0 12px;
    color: var(--cg-blue);
    font-size: 16px;
  }
  .overlay-box ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .overlay-box li {
    padding: 4px 8px;
    color: var(--cg-sub);
  }
  .overlay-box li.on {
    background: var(--cg-mantle);
    color: var(--cg-text);
  }
  .overlay-help dl {
    display: grid;
    grid-template-columns: 1fr 2fr;
    gap: 8px 16px;
    margin: 0;
  }
  .overlay-help dt {
    color: var(--cg-text);
  }
  .overlay-help dd {
    margin: 0;
    color: var(--cg-sub);
  }
  .key {
    color: var(--cg-blue);
  }
  .overlay-hint {
    margin-top: 12px;
    font-size: 12px;
    color: var(--cg-sub);
  }
</style>
