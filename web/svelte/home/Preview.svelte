<script lang="ts">
  // Home-page preview: the opening position of a fixed-seed game,
  // rendered by the same board component `/play` uses. Seed 5 is
  // curated — seat 0 is dealt a triple of eights (8C 8D 8S), the
  // meld the game is named after — so the preview shows a real
  // dealt hand rather than a mock.
  import { onMount, onDestroy } from "svelte";
  import { loadEngine, type Engine, type JsGameHandle, type Observation } from "../lib/engine";
  import Board from "../lib/board.svelte";

  interface Props {
    wasmBase: string;
  }

  let { wasmBase }: Props = $props();

  const PREVIEW_SEED = 5n;

  let engine: Engine | null = $state(null);
  let handle: JsGameHandle | null = $state(null);
  let obs: Observation | null = $state(null);
  let error: string | null = $state(null);

  onMount(async () => {
    try {
      engine = await loadEngine(wasmBase);
      handle = engine.newGame(PREVIEW_SEED, "conga-standard");
      obs = engine.observation(handle, 0);
    } catch (e) {
      error = `failed to load engine: ${(e as Error).message ?? e}`;
    }
  });

  onDestroy(() => {
    if (engine && handle) engine.free(handle);
  });
</script>

{#if error}
  <div class="preview-note mono">{error}</div>
{:else if obs}
  <Board {obs} label={null} />
  <p class="preview-keys mono">
    <span class="key">d</span>raw&nbsp;&nbsp;
    <span class="key">t</span>ake&nbsp;&nbsp;
    <span class="key">x</span>discard&nbsp;&nbsp;
    <span class="key">c</span>lose
  </p>
{:else}
  <div class="preview-note mono">loading engine…</div>
{/if}

<style>
  .preview-note {
    color: var(--cg-sub);
    min-height: 18px;
    font-size: 13px;
  }
  .preview-keys {
    margin: 12px 0 0;
    color: var(--cg-sub);
    font-size: 13px;
  }
  .key {
    color: var(--cg-blue);
  }
</style>
