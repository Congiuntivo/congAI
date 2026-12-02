<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import {
    loadEngine,
    type Action,
    type Card,
    type Engine,
    type HandResult,
    type JsGameHandle,
    type Observation,
  } from "../lib/engine";
  import Board from "../lib/board.svelte";
  import {
    MODE_LABEL,
    actionBar,
    actionInLegal,
    actionLabel,
    digitIndex,
    hasAddToMeld,
    parseMatch,
    serializeMatch,
    type BarButton,
    type Mode,
  } from "./logic";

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

  // --- shared by keyboard and action bar (D87) -----------------------

  /// Submit when legal, otherwise say so in the hint line.
  function submitOrHint(action: Action): void {
    if (actionInLegal(action, legal)) {
      submitPlayerAction(action);
    } else {
      hint = `${actionLabel(action)} is not legal now`;
    }
  }

  function enterMode(next: Exclude<Mode, "idle">): void {
    mode = next;
    hint = MODE_LABEL[next];
  }

  function cancelMode(): void {
    mode = "idle";
    selected = [];
    selectedMeldIdx = null;
  }

  /// The meld `Enter`: try Set first, then Run; the legality check
  /// against the engine's own list is the source of truth.
  function confirmMeld(): void {
    if (!obs || !selected.length) return;
    const cards: Card[] = selected
      .map((i) => obs!.own_hand[i])
      .filter((c): c is Card => !!c);
    const setAction: Action = { LayMeld: { kind: "Set", cards } };
    const runAction: Action = { LayMeld: { kind: "Run", cards } };
    if (actionInLegal(setAction, legal)) {
      submitPlayerAction(setAction);
    } else if (actionInLegal(runAction, legal)) {
      submitPlayerAction(runAction);
    } else {
      hint = "those cards do not form a legal meld";
    }
  }

  function selectMeldRow(idx: number): void {
    if (!obs || !obs.melds_on_table[idx]) return;
    selectedMeldIdx = idx;
    hint = "pick a hand card (1-9) to add to that meld";
  }

  function onBarClick(b: BarButton): void {
    switch (b.click.type) {
      case "submit":
        submitOrHint(b.click.action);
        break;
      case "mode":
        enterMode(b.click.mode);
        break;
      case "confirm":
        confirmMeld();
        break;
      case "cancel":
        cancelMode();
        break;
      case "newmatch":
        if (matchOver) startNewMatch();
        break;
    }
  }

  // --- mouse surfaces -------------------------------------------------

  /// Hand cards route through the same key the digit would press, so
  /// click and keyboard behave identically in every mode.
  function clickHandCard(i: number): void {
    const evt = new KeyboardEvent("keydown", { key: String(i + 1) });
    onKey(evt);
  }

  /// Clicking a meld row is the mouse path into add-to-meld: from
  /// idle it enters the mode and targets that row, in the mode it
  /// targets it.
  function clickMeldRow(i: number): void {
    if (!obs || !obs.melds_on_table[i]) return;
    if (mode === "addmeld" && selectedMeldIdx === null) {
      selectMeldRow(i);
      return;
    }
    if (mode === "idle" && hasAddToMeld(legal)) {
      enterMode("addmeld");
      selectMeldRow(i);
    }
  }

  function pickOpponent(i: number): void {
    const chosen = AGENTS[i];
    if (!chosen) return;
    opponentPickerIndex = i;
    if (chosen !== opponent) {
      opponent = chosen;
      startNewMatch();
    }
    showOpponentPicker = false;
  }

  // --- keyboard -------------------------------------------------------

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
        cancelMode();
        e.preventDefault();
        return;
    }
    if (!obs || !handle || awaitingAI || matchOver) return;
    if (obs.current_seat !== 0) return;
    if (handResult) return;

    if (mode === "idle") {
      handleIdleKey(e);
    } else if (mode === "discard") {
      handlePickCardKey(e, (card) => submitOrHint({ Discard: card }));
    } else if (mode === "close") {
      handlePickCardKey(e, (card) => submitOrHint({ Close: card }));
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
        submitOrHint("DrawStock");
        e.preventDefault();
      } else if (e.key === "t") {
        submitOrHint("DrawDiscard");
        e.preventDefault();
      }
    } else if (phase === "Discard") {
      if (e.key === "x") {
        enterMode("discard");
        e.preventDefault();
      } else if (e.key === "c") {
        enterMode("close");
        e.preventDefault();
      }
    } else if (phase === "Showdown") {
      if (e.key === "m") {
        enterMode("meld");
        e.preventDefault();
      } else if (e.key === "a") {
        enterMode("addmeld");
        e.preventDefault();
      } else if (e.key === "p") {
        submitOrHint("Pass");
        e.preventDefault();
      }
    }
  }

  /// Shared digit handling for discard and close modes.
  function handlePickCardKey(e: KeyboardEvent, submit: (card: Card) => void): void {
    if (!obs) return;
    const idx = digitIndex(e.key);
    if (idx === null) return;
    const card = obs.own_hand[idx];
    if (!card) return;
    submit(card);
    e.preventDefault();
  }

  function handleMeldKey(e: KeyboardEvent): void {
    if (!obs) return;
    if (e.key === "Enter") {
      confirmMeld();
      e.preventDefault();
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
      selectMeldRow(idx);
      if (selectedMeldIdx !== null) e.preventDefault();
      return;
    }
    const idx = digitIndex(e.key);
    if (idx === null) return;
    const card = obs.own_hand[idx];
    if (!card) return;
    submitOrHint({ AddToMeld: { card, meld_index: selectedMeldIdx } });
    e.preventDefault();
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
      case "Enter":
        pickOpponent(opponentPickerIndex);
        e.preventDefault();
        break;
      case "Escape":
        showOpponentPicker = false;
        e.preventDefault();
        break;
    }
  }

  // --- persistence ----------------------------------------------------

  function persistMatch(): void {
    try {
      window.localStorage.setItem(
        STORAGE_KEY,
        serializeMatch({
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
    const snapshot = parseMatch(raw, AGENTS);
    if (!snapshot) return false;
    opponent = snapshot.opponent;
    matchSeed = BigInt(snapshot.matchSeed);
    handNumber = snapshot.handNumber;
    dealer = snapshot.dealer;
    matchScores = snapshot.matchScores;
    opponentPickerIndex = AGENTS.indexOf(opponent);
    openHand();
    return true;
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
    {@const bar = actionBar(obs.phase, legal, mode, selected.length, matchOver)}
    <header class="play-header">
      <span class="play-opponent">
        vs <strong>{opponent}</strong> &middot; hand {handNumber} &middot; dealer seat {dealer}
      </span>
      <span class="play-scores">
        you <strong>{matchScores[0]}</strong> · opp <strong>{matchScores[1]}</strong>
        <span class="play-score-sub">(hand: {obs.scores[0]} / {obs.scores[1]})</span>
      </span>
    </header>

    <Board
      {obs}
      label="/play"
      selected={mode === "meld" ? selected : []}
      oncard={clickHandCard}
      onmeld={clickMeldRow}
      selectedMeld={mode === "addmeld" ? selectedMeldIdx : null}
    >
      <div class="play-actions">
        {#each bar as b}
          <button
            type="button"
            class="kb"
            class:go={b.hot}
            disabled={!b.enabled}
            onclick={() => onBarClick(b)}
          >
            <span class="k">[{b.key}]</span>{b.label}
          </button>
        {/each}
      </div>
      <div class="play-hint mono" class:thinking={awaitingAI}>
        {#if matchOver}
          <strong>{hint}</strong> · press <span class="key">n</span> or the button to start a new match
        {:else}
          {hint}
        {/if}
      </div>
    </Board>
  {/if}

  {#if showOpponentPicker}
    <div class="overlay" role="dialog" aria-label="Pick opponent">
      <div class="overlay-box mono">
        <h2>Opponent</h2>
        <ul>
          {#each AGENTS as agent, i}
            <li class:on={i === opponentPickerIndex}>
              <button type="button" class="picker-row" onclick={() => pickOpponent(i)} tabindex="-1">
                <span class="key">{i === opponentPickerIndex ? ">" : " "}</span>
                {agent}
              </button>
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
          <dt>mouse</dt>
          <dd>every key has a button; cards, meld rows and the opponent list are clickable</dd>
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

  /* Action bar (the mockup's [d]raw buttons, D87): always visible,
     keys printed on the buttons, enabled states are engine truth. */
  .play-actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .kb {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 14px;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    background: var(--cg-base);
    color: var(--cg-text);
    font-family: var(--cg-font-mono);
    font-size: 14px;
    font-weight: 500;
    cursor: pointer;
  }
  .kb:hover:not(:disabled) {
    border-color: var(--cg-blue);
    color: var(--cg-blue);
  }
  .kb:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .kb .k {
    color: var(--cg-blue);
  }
  .kb.go {
    border-color: var(--cg-blue);
  }

  .play-hint {
    font-size: 13px;
    color: var(--cg-sub);
    min-height: 18px;
  }
  .play-hint.thinking {
    color: var(--cg-peach);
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
    cursor: pointer;
  }
  .overlay-box li.on {
    background: var(--cg-mantle);
    color: var(--cg-text);
  }
  .picker-row {
    display: inline-flex;
    gap: 8px;
    align-items: baseline;
    width: 100%;
    padding: 4px 8px;
    border: 0;
    background: transparent;
    color: inherit;
    font-family: var(--cg-font-mono);
    font-size: inherit;
    cursor: pointer;
    text-align: left;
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
