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
    serializeMatch,
    sessionBar,
    swapCursorLeft,
    swapCursorRight,
    variantLabel,
    ELIMINATION_SCORE,
    type BarButton,
    type CursorPos,
    type Mode,
  } from "./logic";

  interface Props {
    wasmBase: string;
    rulesUrl: string;
  }

  let { wasmBase, rulesUrl }: Props = $props();

  const AGENTS = [
    "random",
    "greedy",
    "rule-based",
    "score-aware",
    "clean-split-close",
  ];

  const STORAGE_KEY = "conga-match-v1";
  const AI_DELAY_MS = 300;
  /// Newest-first; the bot's reply to your move stays readable even
  /// though it lands milliseconds later (D89).
  const MAX_LOG = 6;

  interface LogEntry {
    who: string;
    what: string;
  }

  let engine: Engine | null = $state(null);
  let handle: JsGameHandle | null = $state(null);
  let obs: Observation | null = $state(null);
  let legal: Action[] = $state([]);
  let handResult: HandResult | null = $state(null);
  let error: string | null = $state(null);
  let awaitingAI = $state(false);
  let matchOver = $state(false);

  // TUI-parity interaction state (D88).
  let cursor: CursorPos = $state("stock");
  let handOrder: Card[] = $state([]);
  let mode: Mode = $state("idle");
  let variants: Action[] = $state([]);
  let cycleIndex = $state(0);

  let opponent = $state("clean-split-close");
  let showOpponentPicker = $state(false);
  let opponentPickerIndex = $state(AGENTS.indexOf("clean-split-close"));
  let showHelp = $state(false);

  let matchSeed: bigint = $state(0n);
  let handNumber = $state(1);
  let dealer = $state(0);
  let matchScores: [number, number] = $state([0, 0]);

  let hint = $state("← → move · ↵ acts on the pointed tile");
  let log: LogEntry[] = $state([]);

  function pushLog(who: string, what: string): void {
    log = [{ who, what }, ...log].slice(0, MAX_LOG);
  }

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
    log = [];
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
    exitMode();
    refreshObs();
    scheduleIfAI();
  }

  function refreshObs(): void {
    if (!engine || !handle) return;
    obs = engine.observation(handle, 0);
    legal = engine.legalActions(handle);
    handResult = engine.handResult(handle);
    handOrder = rebuildHandOrder(handOrder, obs.own_hand);
    // Reset the cursor whenever the turn comes back to the player,
    // like the TUI does on AwaitAction.
    if (obs.current_seat === 0 && !handResult) {
      cursor = initialCursor(legal, handOrder.length);
    }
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
      pushLog(opponent, describeAction(action, obs.top_discard));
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
    pushLog("hand", `hand ${handNumber} done · ${p0} / ${p1}`);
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
    // The pre-action observation names the card a DrawDiscard takes.
    const top = obs?.top_discard ?? null;
    try {
      engine.submitAction(handle, action);
    } catch (e) {
      error = `illegal: ${(e as Error).message ?? e}`;
      return;
    }
    error = null;
    pushLog("you", describeAction(action, top));
    hint = `you: ${actionLabel(action)}`;
    refreshObs();
    exitMode();
    if (handResult) {
      finishHand();
    } else {
      scheduleIfAI();
    }
  }

  // --- cycle modes (ports of the TUI's LayMeldCycle / AddToMeldCycle) --

  function enterLayMeld(): void {
    const vs = layMeldVariants(legal);
    if (!vs.length) {
      hint = "no legal meld to lay right now";
      return;
    }
    mode = "laymeld";
    variants = vs;
    cycleIndex = 0;
  }

  function enterAddMeld(): void {
    const vs = addToMeldVariants(legal);
    if (!vs.length) {
      hint = "no meld on the table can take a card right now";
      return;
    }
    mode = "addmeld";
    variants = vs;
    cycleIndex = 0;
  }

  function commitCycle(): void {
    const variant = variants[cycleIndex];
    if (variant) submitPlayerAction(variant);
  }

  function exitMode(): void {
    mode = "idle";
    variants = [];
    cycleIndex = 0;
  }

  function openOpponentPicker(): void {
    showOpponentPicker = true;
    opponentPickerIndex = Math.max(0, AGENTS.indexOf(opponent));
  }

  // --- normal-mode actions (shared by keyboard, bar and mouse) ---------

  function attemptActivate(): void {
    const r = resolveActivate(cursor, handOrder, legal);
    if (r.ok && r.action) {
      submitPlayerAction(r.action);
    } else if (!r.ok && r.message) {
      hint = r.message;
    }
  }

  function attemptClose(): void {
    const r = resolveClose(cursor, handOrder, legal);
    if (r.ok && r.action) {
      submitPlayerAction(r.action);
    } else if (!r.ok && r.message) {
      hint = r.message;
    }
  }

  function submitOrHint(action: Action): void {
    if (actionInLegal(action, legal)) {
      submitPlayerAction(action);
    } else {
      hint = `${actionLabel(action)} is not legal now`;
    }
  }

  function onBarClick(b: BarButton): void {
    switch (b.click.type) {
      case "activate":
        attemptActivate();
        break;
      case "close":
        attemptClose();
        break;
      case "pass":
        submitOrHint("Pass");
        break;
      case "laymeld":
        enterLayMeld();
        break;
      case "addmeld":
        enterAddMeld();
        break;
      case "commit":
        commitCycle();
        break;
      case "cancel":
        exitMode();
        hint = "cancelled";
        break;
      case "newmatch":
        if (matchOver) startNewMatch();
        break;
      case "opponent":
        openOpponentPicker();
        break;
      case "help":
        showHelp = true;
        break;
    }
  }

  // --- mouse surfaces -------------------------------------------------

  /// Piles are unambiguous: clicking one points at it and acts.
  function clickTile(tile: "stock" | "discard"): void {
    cursor = tile;
    attemptActivate();
  }

  /// A hand card has several possible roles (discard, close, meld
  /// source), so a click only points at it; the bar's act/close
  /// buttons and the meld cycles commit.
  function clickHandCard(i: number): void {
    cursor = i;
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
    if (mode !== "idle") {
      handleCycleKey(e);
      return;
    }
    switch (e.key) {
      case "?":
        showHelp = true;
        e.preventDefault();
        return;
      case "o":
        openOpponentPicker();
        e.preventDefault();
        return;
      case "n":
        if (matchOver) {
          startNewMatch();
          e.preventDefault();
        }
        return;
    }
    if (!obs || !handle || awaitingAI || matchOver) return;
    if (obs.current_seat !== 0) return;
    if (handResult) return;
    handleNormalKey(e);
  }

  function handleNormalKey(e: KeyboardEvent): void {
    if (e.key === "ArrowLeft") {
      if (e.shiftKey) {
        const swap = swapCursorLeft(handOrder, cursor);
        if (swap) {
          handOrder = swap.order;
          cursor = swap.cursor;
        }
      } else {
        cursor = moveCursorLeft(cursor);
      }
      e.preventDefault();
      return;
    }
    if (e.key === "ArrowRight") {
      if (e.shiftKey) {
        const swap = swapCursorRight(handOrder, cursor);
        if (swap) {
          handOrder = swap.order;
          cursor = swap.cursor;
        }
      } else {
        cursor = moveCursorRight(cursor, handOrder.length);
      }
      e.preventDefault();
      return;
    }
    if (e.key === "Enter") {
      attemptActivate();
      e.preventDefault();
      return;
    }
    switch (e.key.toLowerCase()) {
      case "c":
        attemptClose();
        e.preventDefault();
        break;
      case "p":
        submitOrHint("Pass");
        e.preventDefault();
        break;
      case "m":
        enterLayMeld();
        e.preventDefault();
        break;
      case "a":
        enterAddMeld();
        e.preventDefault();
        break;
    }
  }

  /// Cycle-mode keys mirror the TUI: stray keys do not eject the user.
  function handleCycleKey(e: KeyboardEvent): void {
    if (e.key === "ArrowLeft") {
      cycleIndex = cycleStep(cycleIndex, variants.length, -1);
      e.preventDefault();
    } else if (e.key === "ArrowRight") {
      cycleIndex = cycleStep(cycleIndex, variants.length, 1);
      e.preventDefault();
    } else if (e.key === "Enter") {
      commitCycle();
      e.preventDefault();
    } else if (e.key === "Escape") {
      exitMode();
      hint = "cancelled";
      e.preventDefault();
    }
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
    // A saved match whose opponent already busted is over. Rendering
    // another hand of it was the restore bug: nothing deals until a
    // new match starts.
    matchOver = matchIsOver(matchScores);
    if (matchOver) {
      hint =
        matchScores[1] > ELIMINATION_SCORE
          ? `match won: ${matchScores[0]} vs ${matchScores[1]}`
          : `match lost: ${matchScores[0]} vs ${matchScores[1]}`;
      return true;
    }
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
  {:else if matchOver}
    <section class="match-over mono">
      <span class="match-over-label mono">match over</span>
      <p class="match-over-line">
        <strong class:win={matchScores[1] > ELIMINATION_SCORE}>{hint}</strong>
      </p>
      <p class="match-over-sub">final score: you {matchScores[0]} — {opponent} {matchScores[1]}</p>
      <div class="play-session">
        {#each sessionBar(matchOver) as b}
          <button type="button" class="kb" class:go={b.hot} disabled={!b.enabled} onclick={() => onBarClick(b)}>
            <span class="k">[{b.key}]</span>{b.label}
          </button>
        {/each}
      </div>
    </section>
  {:else if obs}
    {@const bar = actionBar({ cursor, handOrder, legal, mode })}
    <header class="play-header">
      <span class="play-opponent">
        <button type="button" class="opp-button mono" onclick={() => openOpponentPicker()} title="pick the opponent (key o)">
          vs <strong>{opponent}</strong> · change
        </button>
        <span>hand {handNumber} · dealer seat {dealer}</span>
      </span>
      <span class="play-scores">
        you <strong>{matchScores[0]}</strong> · opp <strong>{matchScores[1]}</strong>
        <span class="play-score-sub">(hand: {obs.scores[0]} / {obs.scores[1]})</span>
      </span>
    </header>

    <div class="play-session">
      {#each sessionBar(matchOver) as b}
        <button type="button" class="kb" class:go={b.hot} disabled={!b.enabled} onclick={() => onBarClick(b)}>
          <span class="k">[{b.key}]</span>{b.label}
        </button>
      {/each}
    </div>

    <Board {obs} {handOrder} {cursor} oncard={clickHandCard} ontile={clickTile} label="/play">
      {#if mode !== "idle"}
        <div class="play-variants">
          <span class="variants-label mono">
            {mode === "laymeld" ? "lay a meld" : "add to a meld"} — ←/→ cycle · ↵ or click commits · esc cancels
          </span>
          <ol class="variants-list">
            {#each variants as v, i}
              <li>
                <button
                  type="button"
                  class="variant mono"
                  class:on={i === cycleIndex}
                  onclick={() => submitPlayerAction(v)}
                  tabindex="-1"
                >{variantLabel(v)}</button>
              </li>
            {/each}
          </ol>
        </div>
      {/if}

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
        <span class="play-legend mono">←→ move · ⇧←→ reorder</span>
      </div>
      <div class="play-hint mono" class:thinking={awaitingAI}>
        {#if matchOver}
          <strong>{hint}</strong> · press <span class="key">n</span> or the button to start a new match
        {:else}
          {hint}
        {/if}
      </div>
    </Board>

    {#if log.length}
      <section class="play-log mono" aria-label="Action log">
        <span class="play-log-label mono">log</span>
        <ol>
          {#each log as entry}
            <li>
              <span
                class="log-who"
                class:you={entry.who === "you"}
                class:hand={entry.who === "hand"}
              >{entry.who}</span>
              <span class="log-what">{entry.what}</span>
            </li>
          {/each}
        </ol>
      </section>
    {/if}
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
        <h2>The game</h2>
        <p class="help-game">
          Draw one card — the stock, or the top discard — then discard one. Build your seven-card
          hand into <strong>sets</strong> (same rank) and <strong>runs</strong> (same suit,
          consecutive). You may close when at most two cards are left over and they sum to 5 or
          less: discard one face down. Points are bad — everyone counts what is left in hand,
          above 100 you are out, and the last player in wins.
        </p>
        <p class="help-game-rules">
          <a href={rulesUrl}>Never played? Read the full rules &rarr;</a>
        </p>
        <h2>Keys</h2>
        <dl>
          <dt><span class="key">←</span> / <span class="key">→</span></dt>
          <dd>move the cursor across stock, discard and your cards</dd>
          <dt><span class="key">⇧←</span> / <span class="key">⇧→</span></dt>
          <dd>swap the pointed card with its neighbour (reorder)</dd>
          <dt><span class="key">↵</span></dt>
          <dd>act on the pointed tile — draw, take or discard</dd>
          <dt><span class="key">c</span></dt>
          <dd>close with the pointed card</dd>
          <dt><span class="key">m</span></dt>
          <dd>lay a meld — cycle the legal variants, <span class="key">↵</span> commits</dd>
          <dt><span class="key">a</span></dt>
          <dd>add a card to a table meld — cycle, <span class="key">↵</span> commits</dd>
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
          <dd>click a pile to draw or take; click a card to point at it, then a bar button acts on it; click a meld variant to commit</dd>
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
  .opp-button {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .opp-button strong {
    color: var(--cg-text);
  }
  .opp-button:hover,
  .opp-button:hover strong {
    color: var(--cg-blue);
  }

  /* Restored finished match: no live hand, just the result and the
     way to start over (the slice-4e restore fix). */
  .match-over {
    position: relative;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    padding: 32px 24px 24px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    background: var(--cg-base);
  }
  .match-over-label {
    position: absolute;
    top: -11px;
    left: 14px;
    padding: 0 8px;
    background: var(--cg-base);
    font-size: 13px;
    color: var(--cg-ov);
  }
  .match-over-line strong {
    font-size: 18px;
    color: var(--cg-text);
  }
  .match-over-line strong.win {
    color: var(--cg-green, var(--cg-blue));
  }
  .match-over-sub {
    margin: 0;
    color: var(--cg-sub);
  }
  .play-score-sub {
    margin-left: 10px;
    color: var(--cg-ov);
  }

  /* Meld cycle list: every legal variant is a button; the cycle
     cursor highlights, a click commits. */
  .play-variants {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .variants-label {
    font-size: 12px;
    color: var(--cg-sub);
  }
  .variants-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .variant {
    align-self: flex-start;
    padding: 4px 10px;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    background: var(--cg-mantle);
    color: var(--cg-text);
    cursor: pointer;
  }
  .variant:hover,
  .variant.on {
    border-color: var(--cg-blue);
    outline: 1px solid var(--cg-blue);
  }

  /* Session row: page-level controls (opponent, new match, help) that
     are not moves in the current hand, kept outside the game tile. */
  .play-session {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }

  /* Action bar: always visible, keys printed on the buttons, enabled
     states are engine truth. */
  .play-actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    align-items: center;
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
  .play-legend {
    color: var(--cg-sub);
    font-size: 13px;
  }

  .play-hint {
    font-size: 13px;
    color: var(--cg-sub);
    min-height: 18px;
  }
  .play-hint.thinking {
    color: var(--cg-peach);
  }

  /* Action log: the last moves stay readable after the fact, newest
     first, so a fast bot reply cannot erase what you just played. */
  .play-log {
    position: relative;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    padding: 16px 20px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    background: var(--cg-base);
  }
  .play-log-label {
    position: absolute;
    top: -11px;
    left: 14px;
    padding: 0 8px;
    background: var(--cg-base);
    font-size: 13px;
    color: var(--cg-ov);
  }
  .play-log ol {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 13px;
  }
  .play-log li {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 12px;
    align-items: baseline;
  }
  .log-who {
    color: var(--cg-peach);
  }
  .log-who.you {
    color: var(--cg-blue);
  }
  .log-who.hand {
    color: var(--cg-ov);
  }
  .log-what {
    color: var(--cg-text);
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
  .overlay-help h2 {
    margin-top: 16px;
    font-size: 13px;
    color: var(--cg-sub);
  }
  .overlay-help h2:first-child {
    margin-top: 0;
  }
  .overlay-help .help-game {
    color: var(--cg-text);
    max-width: 52ch;
  }
  .overlay-help .help-game-rules {
    margin-top: 4px;
  }
  .overlay-help .help-game-rules a {
    color: var(--cg-blue);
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
