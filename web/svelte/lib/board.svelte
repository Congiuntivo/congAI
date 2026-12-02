<script lang="ts">
  // Shared board renderer (the plan's slice-5 `board.svelte`, promoted
  // early so the home preview can reuse it). Renders one seat's view
  // of the table: opponent, stock/discard piles, melds on table and
  // the own hand. `/play` mounts it with the TUI-parity cursor
  // interaction (D88): piles and cards highlight under the cursor and
  // report clicks; `/replays` will mount it on `replay_log_to_step`
  // snapshots; the home preview mounts it on a fixed-seed opening
  // observation.
  import { parseCard, suitGlyph, type Card, type Observation } from "./engine";

  interface Props {
    obs: Observation;
    /** Display order of the own hand (reorder in /play). Defaults to
     *  the observation's canonical order. */
    handOrder?: Card[];
    /** Where the /play cursor sits: a pile tile or a hand index. */
    cursor?: "stock" | "discard" | number | null;
    /** When set, hand cards report clicks (the /play pointer). */
    oncard?: (index: number) => void;
    /** When set, the stock and discard tiles report clicks. */
    ontile?: (tile: "stock" | "discard") => void;
    /** Cutout label on the table border. `null` hides it. */
    label?: string | null;
    /** Optional extra row at the bottom of the box (/play's hint). */
    children?: import("svelte").Snippet;
  }

  let {
    obs,
    handOrder = obs.own_hand,
    cursor = null,
    oncard,
    ontile,
    label = "/play",
    children,
  }: Props = $props();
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
      {#if ontile}
        <button
          type="button"
          class="pile-tile mono"
          class:hovered={cursor === "stock"}
          onclick={() => ontile?.("stock")}
          tabindex="-1"
        >{obs.stock_size}</button>
      {:else}
        <span class="pile-count mono">{obs.stock_size}</span>
      {/if}
    </div>
    <div class="pile">
      <span class="pile-label">discard</span>
      {#if ontile}
        <button
          type="button"
          class="pile-tile mono"
          class:hovered={cursor === "discard"}
          class:red={obs.top_discard ? parseCard(obs.top_discard).isRed : false}
          onclick={() => ontile?.("discard")}
          tabindex="-1"
        >
          {#if obs.top_discard}
            {@const t = parseCard(obs.top_discard)}
            {t.rankLabel}{suitGlyph(t.suit)}
          {:else}
            ·
          {/if}
        </button>
      {:else if obs.top_discard}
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
            <span class="melds-idx mono">[{mi + 1}]</span>
            <span class="mono">{meld.kind}</span>
            <span class="melds-cards">
              {#each meld.cards as card}
                {@const p = parseCard(card)}
                <span class="card-mini mono" class:red={p.isRed}>{p.rankLabel}{suitGlyph(p.suit)}</span>
              {/each}
            </span>
          </li>
        {/each}
      </ol>
    </div>
  {/if}

  <div class="hand">
    <span class="hand-label">your hand · phase {obs.phase}</span>
    <ol class="hand-cards">
      {#each handOrder as card, i}
        {@const p = parseCard(card)}
        <li>
          {#if oncard}
            <button
              type="button"
              class="card mono"
              class:red={p.isRed}
              class:hovered={cursor === i}
              onclick={() => oncard?.(i)}
              tabindex="-1"
            >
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
  .pile-card,
  .pile-tile {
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
  .pile-tile {
    cursor: pointer;
  }
  .pile-tile.hovered,
  .pile-tile:hover {
    border-color: var(--cg-blue);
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
  .card.hovered,
  .card:hover {
    border-color: var(--cg-blue);
    outline: 1px solid var(--cg-blue);
  }
  .card-face {
    font-size: 22px;
  }
  .red {
    color: var(--cg-red);
  }
</style>
