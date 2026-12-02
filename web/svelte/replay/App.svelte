<script lang="ts">
  // Replay viewer (m11 slice 5, D81): fetches a committed JSON-lines
  // match log, replays the chosen hand through WASM and renders both
  // seats' boards — hidden information included, since the game is
  // over. Scrubbing follows the plan's keys: n/p step, Home/End jump,
  // g opens a go-to-action prompt.
  import { onMount, onDestroy } from "svelte";
  import {
    loadEngine,
    type Engine,
    type ReplaySnapshot,
  } from "../lib/engine";
  import Board from "../lib/board.svelte";
  import { describeAction } from "../play/logic";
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
    type ScrubPos,
  } from "./logic";

  interface Props {
    logPath: string;
    agents: [string, string];
    wasmBase: string;
  }

  let { logPath, agents, wasmBase }: Props = $props();

  let engine: Engine | null = $state(null);
  let match: ReplayMatch | null = $state(null);
  let pos: ScrubPos = $state({ hand: 0, step: 0 });
  let snapshot: ReplaySnapshot | null = $state(null);
  let prevSnapshot: ReplaySnapshot | null = $state(null);
  let error: string | null = $state(null);
  let showGoto = $state(false);
  let gotoText = $state("");

  onMount(async () => {
    try {
      engine = await loadEngine(wasmBase);
      const res = await fetch(logPath);
      if (!res.ok) throw new Error(`fetch ${logPath}: ${res.status}`);
      const parsed = parseReplayLog(await res.text());
      if (!parsed) throw new Error("log does not parse as a match");
      match = parsed;
      pos = scrubHome();
      window.addEventListener("keydown", onKey);
    } catch (e) {
      error = `${(e as Error).message ?? e}`;
    }
  });

  onDestroy(() => {
    window.removeEventListener("keydown", onKey);
  });

  /// Replay the pointed hand to the current step and keep the frame
  /// before it, so the frame line can name the card a take picked up.
  $effect(() => {
    if (!engine || !match) return;
    const hand = match.hands[pos.hand];
    if (!hand) return;
    const logJson = handGameLogJson(match, hand);
    if (pos.step > 0) {
      prevSnapshot = engine.replayLogToStep(logJson, pos.step - 1);
    } else {
      prevSnapshot = null;
    }
    snapshot = engine.replayLogToStep(logJson, pos.step);
  });

  function move(next: ScrubPos): void {
    pos = next;
  }

  function onKey(e: KeyboardEvent): void {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (showGoto) {
      if (e.key === "Escape") {
        showGoto = false;
        e.preventDefault();
      } else if (e.key === "Enter") {
        if (match) {
          const target = scrubGoto(match, gotoText);
          if (target) pos = target;
        }
        showGoto = false;
        gotoText = "";
        e.preventDefault();
      }
      return;
    }
    if (!match) return;
    switch (e.key) {
      case "n":
        move(scrubNext(match, pos));
        e.preventDefault();
        break;
      case "p":
        move(scrubPrev(match, pos));
        e.preventDefault();
        break;
      case "Home":
        move(scrubHome());
        e.preventDefault();
        break;
      case "End":
        move(scrubEnd(match));
        e.preventDefault();
        break;
      case "g":
        showGoto = true;
        gotoText = String(globalActionIndex(match, pos));
        e.preventDefault();
        break;
    }
  }

  function scrubClick(target: ScrubPos | null): void {
    if (target) pos = target;
  }

  function gotoSubmit(): void {
    if (match) {
      const target = scrubGoto(match, gotoText);
      if (target) pos = target;
    }
    showGoto = false;
    gotoText = "";
  }

  /// The discard top before the current frame's action, as seen by
  /// the seat that acted.
  const prevTopDiscard = $derived.by(() => {
    if (!match || !prevSnapshot) return null;
    const rec = frameAction(match, pos);
    if (!rec) return null;
    return (
      prevSnapshot.observations_per_seat[rec.seat]?.top_discard ?? null
    );
  });

  const frameLine = $derived.by(() => {
    if (!match) return "";
    return describeFrame(match, pos, agents, prevTopDiscard, describeAction);
  });

  const handLabel = $derived.by(() => {
    if (!match) return "";
    const hand = match.hands[pos.hand];
    if (!hand) return "";
    return `hand ${hand.index + 1}/${match.hands.length} · action ${pos.step}/${hand.actions.length}`;
  });

  const scoreLine = $derived.by(() => {
    if (!match) return "";
    const scores = matchScoresAt(match, pos);
    return `${agents[0]} ${scores[0]} — ${agents[1]} ${scores[1]}`;
  });

  const globalLabel = $derived.by(() => {
    if (!match) return "";
    return `action ${globalActionIndex(match, pos)}/${totalActions(match)}`;
  });
</script>

<div class="replay-root">
  {#if error}
    <div class="replay-error mono">{error}</div>
  {:else if !engine || !match || !snapshot}
    <div class="replay-loading mono">loading replay…</div>
  {:else}
    <header class="replay-header mono">
      <span>{scoreLine}</span>
      <span>{handLabel}</span>
      <span>{globalLabel}</span>
    </header>

    <div class="replay-boards">
      {#each snapshot.observations_per_seat as obs, seat}
        <Board {obs} label={"seat " + seat + " · " + agents[seat]} />
      {/each}
    </div>

    <div class="replay-scrub">
      <div class="replay-actions">
        <button type="button" class="kb" onclick={() => scrubClick(scrubHome())}><span class="k">[Home]</span>start</button>
        <button type="button" class="kb" onclick={() => scrubClick(match ? scrubPrev(match, pos) : null)}><span class="k">[p]</span>back</button>
        <button type="button" class="kb" onclick={() => scrubClick(match ? scrubNext(match, pos) : null)}><span class="k">[n]</span>next</button>
        <button type="button" class="kb" onclick={() => scrubClick(match ? scrubEnd(match) : null)}><span class="k">[End]</span>end</button>
        <button type="button" class="kb" onclick={() => { showGoto = true; gotoText = match ? String(globalActionIndex(match, pos)) : ""; }}><span class="k">[g]</span>goto</button>
      </div>
      <p class="replay-frame mono">{frameLine}</p>
    </div>
  {/if}

  {#if showGoto}
    <div class="overlay" role="dialog" aria-label="Go to action">
      <div class="overlay-box mono">
        <h2>Go to action</h2>
        <p class="overlay-hint">global action index — <span class="key">Enter</span> jumps, <span class="key">Esc</span> cancels</p>
        <input
          class="goto-input mono"
          type="number"
          min="0"
          bind:value={gotoText}
        />
      </div>
    </div>
  {/if}
</div>

<style>
  .replay-root {
    width: 100%;
    max-width: 1280px;
    margin: 0 auto;
    padding: 32px 20px;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }
  .replay-error {
    color: var(--cg-red);
  }
  .replay-loading {
    color: var(--cg-sub);
  }
  .replay-header {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    color: var(--cg-sub);
    font-size: 14px;
  }
  .replay-boards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(420px, 1fr));
    gap: 24px;
  }
  .replay-scrub {
    position: relative;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    padding: 16px 20px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    background: var(--cg-base);
  }
  .replay-scrub::before {
    content: "scrubber";
    position: absolute;
    top: -11px;
    left: 14px;
    padding: 0 8px;
    background: var(--cg-base);
    font-family: var(--cg-font-mono);
    font-size: 13px;
    color: var(--cg-ov);
  }
  .replay-actions {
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
  .kb:hover {
    border-color: var(--cg-blue);
    color: var(--cg-blue);
  }
  .kb .k {
    color: var(--cg-blue);
  }
  .replay-frame {
    margin: 0;
    color: var(--cg-sub);
    font-size: 13px;
    min-height: 18px;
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
    color: var(--cg-text);
  }
  .overlay-box h2 {
    margin: 0 0 8px;
    color: var(--cg-blue);
    font-size: 16px;
  }
  .overlay-hint {
    margin: 0 0 12px;
    font-size: 12px;
    color: var(--cg-sub);
  }
  .key {
    color: var(--cg-blue);
  }
  .goto-input {
    width: 160px;
    padding: 8px 10px;
    border: 1px solid var(--cg-ov);
    border-radius: 4px;
    background: var(--cg-mantle);
    color: var(--cg-text);
    font-size: 14px;
  }
</style>
