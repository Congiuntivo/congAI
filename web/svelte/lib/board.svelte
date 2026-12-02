<script lang="ts">
  // Shared board renderer (the plan's slice-5 `board.svelte`, promoted
  // early so the home preview can reuse it). Renders one seat's view
  // of the table: opponent, stock/discard piles, melds on table and
  // the own hand. `/play` mounts it live with interactive cards;
  // `/replays` will mount it on `replay_log_to_step` snapshots; the
  // home preview mounts it on a fixed-seed opening observation.
  import { parseCard, suitGlyph, type Observation } from "./engine";
  import type { Snippet } from "svelte";

  interface Props {
    obs: Observation;
    /** Hand positions highlighted as selected (meld mode in /play). */
    selected?: number[];
    /** When set, hand cards render as buttons that report clicks. */
    oncard?: (index: number) => void;
    /** When set, meld rows render as buttons that report clicks. */
    onmeld?: (index: number) => void;
    /** Meld row highlighted as the add-to-meld target. */
    selectedMeld?: number | null;
    /** Cutout label on the table border. `null` hides it. */
    label?: string | null;
    /** Optional extra row at the bottom of the box (/play's hint). */
    children?: Snippet;
  }

  let { obs, selected = [], oncard, onmeld, selectedMeld = null, label = "/play", children }: Props =
    $props();
</script>

<section class="table">
  {#if label}
    <span class="table-label mono">{label}</span>
  {/if}

  <div class="opp">
    <span class="opp-label">opp</span>
    <span class="opp-count">{obs.hand_sizes[1] ?? "?"} cards</span>
  </div>

  <div class="midrow">
    <div class="pile">
      <span class="pile-label">stock</span>
      <span class="pile-count mono">{obs.stock_size}</span>
    </div>
    <div class="pile">
      <span class="pile-label">discard</span>
      {#if obs.top_discard}
        {@const t = parseCard(obs.top_discard)}
        <span class="pile-card mono" class:red={t.isRed}>{t.rankLabel}{suitGlyph(t.suit)}</span>
      {:else}
        <span class="pile-card mono pile-empty">·</span>
      {/if}
    </div>
  </div>

  {#if obs.melds_on_table.length}
    <div class="melds">
      <span class="melds-label mono">melds on table</span>
      <ol class="melds-list">
        {#each obs.melds_on_table as meld, mi}
          <li>
            {#if onmeld}
              <button
                type="button"
                class="meld-row mono"
                class:selected={selectedMeld === mi}
                onclick={() => onmeld?.(mi)}
                tabindex="-1"
              >
                <span class="melds-idx">[{mi + 1}]</span>
                <span>{meld.kind}</span>
                <span class="melds-cards">
                  {#each meld.cards as card}
                    {@const p = parseCard(card)}
                    <span class="card-mini mono" class:red={p.isRed}>{p.rankLabel}{suitGlyph(p.suit)}</span>
                  {/each}
                </span>
              </button>
            {:else}
              <span class="melds-idx mono">[{mi + 1}]</span>
              <span class="mono">{meld.kind}</span>
              <span class="melds-cards">
                {#each meld.cards as card}
                  {@const p = parseCard(card)}
                  <span class="card-mini mono" class:red={p.isRed}>{p.rankLabel}{suitGlyph(p.suit)}</span>
                {/each}
              </span>
            {/if}
          </li>
        {/each}
      </ol>
    </div>
  {/if}

  <div class="hand">
    <span class="hand-label">your hand · phase {obs.phase}</span>
    <ol class="hand-cards">
      {#each obs.own_hand as card, i}
        {@const p = parseCard(card)}
        <li>
          {#if oncard}
            <button
              type="button"
              class="card mono"
              class:red={p.isRed}
              class:selected={selected.includes(i)}
              onclick={() => oncard?.(i)}
              tabindex="-1"
            >
              <span class="card-key">{i + 1}</span>
              <span class="card-face">{p.rankLabel}{suitGlyph(p.suit)}</span>
            </button>
          {:else}
            <span class="card mono" class:red={p.isRed}>
              <span class="card-face">{p.rankLabel}{suitGlyph(p.suit)}</span>
            </span>
          {/if}
        </li>
      {/each}
    </ol>
  </div>

  {@render children?.()}
</section>

<style>
  .table {
    position: relative;
    border: 1px solid var(--cg-blue);
    border-radius: 4px;
    padding: 36px 24px 24px;
    display: flex;
    flex-direction: column;
    gap: 24px;
    background: var(--cg-base);
  }
  .table-label {
    position: absolute;
    top: -11px;
    left: 14px;
    padding: 0 8px;
    background: var(--cg-base);
    font-size: 13px;
    color: var(--cg-blue);
  }
  .opp {
    display: flex;
    gap: 12px;
    align-items: baseline;
    font-family: var(--cg-font-mono);
    color: var(--cg-sub);
  }
  .opp-label {
    color: var(--cg-ov);
  }
  .opp-count {
    color: var(--cg-text);
  }
  .midrow {
    display: flex;
    gap: 32px;
  }
  .pile {
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: flex-start;
  }
  .pile-label {
    font-family: var(--cg-font-mono);
    font-size: 12px;
    color: var(--cg-sub);
  }
  .pile-count,
  .pile-card {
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
  .pile-empty {
    color: var(--cg-ov);
  }
  .melds {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .melds-label {
    font-size: 12px;
    color: var(--cg-sub);
  }
  .melds-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .melds-list li {
    display: flex;
    gap: 10px;
    align-items: center;
    color: var(--cg-sub);
  }
  .meld-row {
    display: inline-flex;
    gap: 10px;
    align-items: center;
    padding: 2px 6px;
    border: 1px solid transparent;
    border-radius: 4px;
    background: transparent;
    color: var(--cg-sub);
    font-family: var(--cg-font-mono);
    cursor: pointer;
  }
  .meld-row:hover {
    color: var(--cg-text);
  }
  .meld-row.selected {
    border-color: var(--cg-blue);
    color: var(--cg-text);
  }
  .melds-idx {
    color: var(--cg-blue);
  }
  .melds-cards {
    display: inline-flex;
    gap: 4px;
  }
  .card-mini {
    display: inline-flex;
    padding: 2px 6px;
    background: var(--cg-mantle);
    border-radius: 3px;
    color: var(--cg-text);
  }
  .hand {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .hand-label {
    font-family: var(--cg-font-mono);
    font-size: 12px;
    color: var(--cg-sub);
  }
  .hand-cards {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .card {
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
    padding: 0;
    gap: 4px;
  }
  button.card {
    cursor: pointer;
  }
  .card.red {
    color: var(--cg-red);
  }
  .card.selected {
    border-color: var(--cg-blue);
    outline: 1px solid var(--cg-blue);
  }
  .card-key {
    font-size: 10px;
    color: var(--cg-ov);
  }
  .card-face {
    font-size: 22px;
  }
  .red {
    color: var(--cg-red);
  }
</style>
