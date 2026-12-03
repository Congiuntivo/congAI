+++
title = "Rules"
template = "rules.html"
description = "Conga from zero: the game as played in Uruguay, then exactly what this engine encodes."
+++

{% <pane label="1:rules" accent={true} span="span-12"> %}
<div>
  <h1 class="pane-hero">Rules</h1>
  <p>Conga in one page. First the game as any Uruguayan table plays it, then the exact rulings this engine encodes. New to the game? Read top to bottom, then open a <a href="{{ get_url(path='/replays/', trailing_slash=true) }}">replay</a> with both hands face up.</p>
  <p class="mono pane-sub" style="margin-top: 12px; padding-top: 12px; border-top: 1px dashed var(--cg-ov);">
    <span style="color: var(--cg-blue)">act 1</span> the game &nbsp;·&nbsp;
    <span style="color: var(--cg-blue)">act 2</span> this engine's variation &nbsp;·&nbsp;
    <span style="color: var(--cg-blue)">appendix</span> the full reference
  </p>
</div>
{% </pane> %}

{% <pane label="1:the game" span="span-12" anchor="game"> %}
<p>Conga is a meld-building card game from Uruguay, in the Rummy family, for two to four players with a single 40-card deck. Each turn you draw a card and throw one away, slowly assembling your hand into sets and runs. When your hand is nearly perfect you <em>close</em>: everyone counts what they are still holding, and those points count <em>against</em> them. Points are bad. The match ends when players cross 100 and drop out; the last player left wins.</p>
<p class="pane-sub">You see your own hand, the discard pile and whatever was laid down at the showdown. Everything the other players do is inference from what they took and what they threw. That imperfect information is the reason this AI project exists.</p>
{% </pane> %}

{% <pane label="1:the deck" span="span-6"> %}
<p>Forty cards: ranks 1 to 10 in each of four suits, no jokers.</p>
<p class="mono" style="font-size: 14px; line-height: 1.9;">
  1♠ 2♠ 3♠ 4♠ 5♠ 6♠ 7♠ 8♠ 9♠ 10♠<br>
  1<span class="suit-red">♥</span> 2<span class="suit-red">♥</span> … 10<span class="suit-red">♥</span> &nbsp;
  1<span class="suit-red">♦</span> 2<span class="suit-red">♦</span> … 10<span class="suit-red">♦</span> &nbsp;
  1♣ 2♣ … 10♣
</p>
<p>Every card counts its face value: the 4 is worth 4, the 10 is worth 10. There is no ace-is-one special case; the 1 is simply the lowest card.</p>
{% </pane> %}

{% <pane label="1:the deal and the turn" span="span-6"> %}
<p>Each player is dealt <strong>seven</strong> cards. On your turn:</p>
<ol>
  <li><strong>Draw</strong> — take the top card of the stock, or take the top card of the discard pile. Your choice.</li>
  <li><strong>Discard</strong> — throw exactly one card face up onto the discard pile, where the next player can take it.</li>
</ol>
<p class="pane-sub">That is the whole turn. The skill is in the two choices: what you take reveals what you are building, and what you throw feeds it to the next player.</p>
{% </pane> %}

{% <pane label="1:melds" span="span-12" anchor="melds"> %}
<p>Your hand is good when it is made of melds. There are exactly two shapes:</p>
<ul>
  <li><strong>A set</strong> — three or four cards of the same rank.</li>
  <li><strong>A run</strong> — three or more consecutive cards of the same suit. No wrapping: 9 10 1 is not a run.</li>
</ul>
<p>Every card sits in at most one meld; a card cannot do double duty.</p>
<div class="rules-cards-row">
  <figure class="rules-figure">
    <svg viewBox="0 0 168 70" width="168" height="70" role="img" aria-label="A set: the 8 of spades, the 8 of hearts and the 8 of diamonds.">
      <g transform="translate(2,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">8</text><text class="rules-suit" x="24" y="52">♠</text></g>
      <g transform="translate(60,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">8</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(118,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">8</text><text class="rules-suit rules-suit-red" x="24" y="52">♦</text></g>
    </svg>
    <figcaption class="mono pane-sub">a set: three 8s</figcaption>
  </figure>
  <figure class="rules-figure">
    <svg viewBox="0 0 168 70" width="168" height="70" role="img" aria-label="A run: the 6, 7 and 8 of hearts.">
      <g transform="translate(2,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">6</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(60,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">7</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(118,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">8</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
    </svg>
    <figcaption class="mono pane-sub">a run: 6 7 8, one suit</figcaption>
  </figure>
</div>
<p class="pane-sub">Melds stay in your hand during play. They hit the table only at the showdown — there is no laying out melds as you go, unlike most Rummy variants. Your hand is a secret until the end.</p>
{% </pane> %}

{% <pane label="1:closing" span="span-6" anchor="closing"> %}
<p>You close by discarding your card <strong>face down</strong> instead of face up. It is legal only when your remaining hand is nearly perfect:</p>
<p>at most <strong>two unmatched cards, summing to at most 5</strong>.</p>
<p class="pane-sub">With seven cards and melds of at least three, only three hand shapes can close:</p>
<table class="rules-table">
  <tr><th>Unmatched</th><th>Melds needed</th><th>Limit on the unmatched</th></tr>
  <tr><td>0</td><td>a meld of 3 plus a meld of 4, or one 7-card run</td><td>none</td></tr>
  <tr><td>1</td><td>two melds of 3, or one 6-card run</td><td>value 1 to 5</td></tr>
  <tr><td>2</td><td>one 5-card run</td><td>1+1, 1+2, 1+3, 1+4, 2+2 or 2+3</td></tr>
</table>
<p class="pane-sub">Closing is a decision, never an obligation. You may always play on — sometimes to build a bigger bonus, sometimes to hurt someone who is about to cross 100.</p>
{% </pane> %}

{% <pane label="1:scoring a hand" span="span-6" anchor="scoring"> %}
<p>After the showdown, each player adds the face value of every card still in hand. Cards on the table cost nothing. Points are bad.</p>
<p>Two bonuses reward a perfect close: closing with <strong>zero unmatched cards</strong> scores <span class="chip mono">&minus;10</span>, and closing with a <strong>7-card run in one suit</strong> — a <em>conga</em> — scores <span class="chip mono">&minus;50</span>. Scores can go below zero, and that is normal.</p>
<p class="pane-sub">The exact workings of both bonuses are in <a href="#bonuses">act two</a>; the short version is that they belong to the closer alone.</p>
{% </pane> %}

{% <pane label="1:the showdown" span="span-12" anchor="showdown"> %}
<p>The close does not end the hand quietly. Play stops and the showdown runs:</p>
<ol>
  <li>The closer discards face down and play stops.</li>
  <li>Starting with the closer and following turn order, each player may lay down any number of melds from their hand, and add any number of single cards to melds already on the table.</li>
  <li>Rounds continue around the table until a full round passes with no card placed.</li>
  <li>Everyone counts the cards still in hand. Cards on the table cost nothing.</li>
</ol>
<p>This is the last fight of the hand: every meld you lay down gives the next players places to shed their own cards, and every card you keep counts against you. A close is not the end — it is an ambush with a timer.</p>
{% </pane> %}

{% <pane label="1:the match" span="span-12" anchor="match"> %}
<p>Hands repeat, the dealer rotates, and points accumulate. A player who goes <strong>above 100</strong> is out; <strong>exactly 100</strong> stays in. The match ends when one player remains, and that player wins. If all remaining players cross together, the lowest score wins.</p>
<p class="pane-sub">So every hand asks two questions in tension: shed points now, or hold cards back and gamble on a cheaper close later? The tactics pages are about exactly that tension.</p>
{% </pane> %}

{% <pane label="1:if you know rummy" span="span-12"> %}
<p>Then Conga is a close relative with three sharp differences:</p>
<ul>
  <li>The turn loop and the melds (sets and runs) are standard Rummy fare, and closing is kin to knocking.</li>
  <li>But melds stay <em>hidden in hand</em> until the showdown. There is no open tableau during play, unlike Canasta or Burako. All your building is private, and so is everyone else's.</li>
  <li>And the match is an elimination race past 100, not a single hand or a cumulative target you race <em>to</em>. You are trying to score nothing while the others bleed.</li>
</ul>
<p class="pane-sub">If you know Burako or Canasta, the closest mental model is: the entire match is one long build toward each hand's final lay-down, with a knock that anyone can throw when their hand is nearly clean.</p>
{% </pane> %}

{% <pane label="1:this engine" accent={true} span="span-12" anchor="variation"> %}
<h1 class="pane-hero">This engine's variation</h1>
<p>Everything above is the game any Conga table recognizes. The engine encodes one specific version of it — <code class="mono">conga-standard</code> version 1 — with the exact rulings below. Each ruling matches the engine's behavior, and where one of the <a href="{{ get_url(path='/replays/', trailing_slash=true) }}">curated replays</a> shows it in action, there is a link to the moment.</p>
<p class="pane-sub">If this page and the engine ever disagree, the engine wins and this page is a bug. The repo's <code class="mono">docs/design.md</code> is the source of truth this page mirrors.</p>
{% </pane> %}

{% <pane label="1:the starter's eighth card" span="span-6"> %}
<p>The player after the dealer starts, and is dealt <strong>eight</strong> cards — the hand size everyone else reaches only after their first draw.</p>
<p>There is no face-up card to start the hand: the discard pile begins <strong>empty</strong>, and the starter's first move is a discard, not a draw.</p>
<p class="pane-sub">The rest of the table follows the standard draw-then-discard turn. And the first-turn close ban below still applies to everyone, on their own first turn.</p>
{% </pane> %}

{% <pane label="1:no free pass" span="span-6"> %}
<p>Taking the top discard and throwing <em>the same card</em> straight back is forbidden — no free look at a card you don't intend to use.</p>
<p>Closing with the card you just took from the discard <em>is</em> legal. A close is a face-down discard that ends the hand, which is not what the free-pass ban is about.</p>
{% </pane> %}

{% <pane label="1:first turns" span="span-6"> %}
<p>Closing is forbidden on each player's <strong>own first turn</strong> of the hand — even if you were dealt a hand that could already close.</p>
<p class="pane-sub">Hands dealt ready to close are rare but real, and the ban guarantees every hand has at least one full round of play.</p>
{% </pane> %}

{% <pane label="1:the showdown's fine print" span="span-6" anchor="showdown-rules"> %}
<p><strong>The closer must show a closing split.</strong> At the showdown the closer cannot simply pass: they must physically lay down melds that meet the closing condition. A pass is legal only when what remains of their hand already is a closing residual — two cards or fewer, summing to five or less.</p>
<p><strong>Hands stay hidden</strong> until the count; only cards on the table are public.</p>
<p class="pane-sub">You may also <em>keep</em> a meld in hand to give the others nothing to build on. It just costs you those points.</p>
{% </pane> %}

{% <pane label="1:the bonuses" span="span-12" anchor="bonuses"> %}
<p>The two bonuses belong to the <strong>closer alone</strong>. A close with zero unmatched cards scores <span class="chip mono">&minus;10</span>; a 7-card run in one suit — a <em>conga</em> — scores <span class="chip mono">&minus;50</span> instead, and does not end the match. Nobody else earns either bonus: emptying your hand during the showdown does <em>not</em> earn the &minus;10, because the bonus is judged at the moment of closing.</p>
<div class="rules-cards-row">
  <figure class="rules-figure">
    <svg viewBox="0 0 456 70" width="456" height="70" role="img" aria-label="A clean-split close: four 7s, the 3 4 5 of hearts, and the close card discarded face down.">
      <g transform="translate(2,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">7</text><text class="rules-suit" x="24" y="52">♠</text></g>
      <g transform="translate(60,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">7</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(118,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">7</text><text class="rules-suit rules-suit-red" x="24" y="52">♦</text></g>
      <g transform="translate(176,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">7</text><text class="rules-suit" x="24" y="52">♣</text></g>
      <g transform="translate(234,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">3</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(292,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">4</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(350,2)"><rect class="rules-card" width="48" height="66" rx="6"/><text class="rules-rank" x="8" y="20">5</text><text class="rules-suit rules-suit-red" x="24" y="52">♥</text></g>
      <g transform="translate(408,2)"><rect class="rules-card rules-card-back" width="48" height="66" rx="6"/><path class="rules-card-slash" d="M418 60 L446 12"/></g>
    </svg>
    <figcaption class="mono pane-sub">the &minus;10 close: all seven kept cards in melds, the throw is face down</figcaption>
  </figure>
</div>
<p><a href="{{ get_url(path='/replays/clean-split-close/', trailing_slash=true) }}">See it</a> — the clean-split replay: two &minus;10 closes, one of them a 33-point swing hand.</p>
{% </pane> %}

{% <pane label="1:stock and stalemate" span="span-12" anchor="stalemate"> %}
<p>Only the <strong>top</strong> card of the discard pile can be taken; everything under it is public history you may count. When the stock runs out, the discard pile — except its top card — is shuffled into a new stock.</p>
<p>This engine caps the cycle: after <strong>three reshuffles in one hand</strong>, or when nothing is left to reshuffle, the hand is a <em>stalemate</em>. Nobody scores anything, no bonus, and the dealer rotates normally. It is the guarantee that every hand ends no matter how stubborn the players are.</p>
<p><a href="{{ get_url(path='/replays/stalemate/', trailing_slash=true) }}">See it</a> — the stalemate war: two agents that never close, hand after hand cycling to the cap.</p>
{% </pane> %}

{% <pane label="1:seats and elimination" span="span-12"> %}
<p>A random first dealer, then rotation; the player after the dealer starts each hand. Above 100 you are eliminated — and at three and four seats, eliminated means <strong>out of the game</strong>: you leave the table and the others play on, three becoming two. There is no re-entry in this version.</p>
<p class="pane-sub">At two seats none of this shows: the first elimination ends the match. The engine supports 3 and 4 player matches with this exact leaving-the-table semantics.</p>
{% </pane> %}

{% <pane label="1:watch it happen" span="span-12"> %}
<p>Every curated replay demonstrates one or more of the rulings above, with both hands face up:</p>
<ul>
  <li><a href="{{ get_url(path='/replays/clean-split-close/', trailing_slash=true) }}">Clean split closes the match</a> — the &minus;10 bonus and the close-card choice that earns it.</li>
  <li><a href="{{ get_url(path='/replays/comeback/', trailing_slash=true) }}">Score-aware digs out of a 45-point hole</a> — close selection against the running match score, hand by hand.</li>
  <li><a href="{{ get_url(path='/replays/stalemate/', trailing_slash=true) }}">The stalemate war</a> — the reshuffle cap ending hand after hand at zero.</li>
</ul>
{% </pane> %}

{% <pane label="1:appendix" accent={true} span="span-12" anchor="appendix"> %}
<h1 class="pane-hero">The full reference</h1>
<p>The exact tables this engine encodes, mirroring the repo's <code class="mono">docs/design.md</code>. For the reasoning behind each ruling, that document and <code class="mono">docs/decisions.md</code> carry the full record.</p>
{% </pane> %}

{% <pane label="1:appendix — fixed" span="span-6"> %}
<table class="rules-table">
  <tr><th>Rule</th><th>Value</th></tr>
  <tr><td>Deck</td><td>40 cards, ranks 1 to 10 in each of four suits</td></tr>
  <tr><td>Jokers</td><td>None</td></tr>
  <tr><td>Players</td><td>2 to 4</td></tr>
  <tr><td>Closing condition</td><td>At most 2 unmatched cards, with their values summing to at most 5</td></tr>
  <tr><td>First turn</td><td>Closing is forbidden</td></tr>
</table>
{% </pane> %}

{% <pane label="1:appendix — the sixteen rules" span="span-6"> %}
<table class="rules-table">
  <tr><th>#</th><th>Rule</th></tr>
  <tr><td>1</td><td>Hands are 7 cards, 8 after drawing</td></tr>
  <tr><td>2</td><td>Melds: a set is 3 or 4 of one rank; a run is 3 or more consecutive of one suit, no wrap from 10 to 1; each card sits in one meld</td></tr>
  <tr><td>3</td><td>Card values: face value, 1 to 10</td></tr>
  <tr><td>4</td><td>A turn: draw from stock or take the top discard, then discard one card; closing is that discard placed face down</td></tr>
  <tr><td>5</td><td>"First turn" means each player's own first turn</td></tr>
  <tr><td>6</td><td>Taking the top discard and discarding the same card is forbidden</td></tr>
  <tr><td>7</td><td>Closing is not mandatory when possible</td></tr>
  <tr><td>8</td><td>Points at the close: each player adds the value of cards left in hand; a close with 0 unmatched scores &minus;10, or &minus;50 when the hand is a 7-card run</td></tr>
  <tr><td>9</td><td>Other players adding cards to table melds: on, in the showdown</td></tr>
  <tr><td>10</td><td>Each player chooses what to lay down at the showdown</td></tr>
  <tr><td>11</td><td>A conga (7-card run in one suit) scores &minus;50 and does not end the match</td></tr>
  <tr><td>12</td><td>A player is out above 100 points; exactly 100 stays in</td></tr>
  <tr><td>13</td><td>No re-entry after elimination</td></tr>
  <tr><td>14</td><td>Empty stock: shuffle the discard pile except its top card into a new stock</td></tr>
  <tr><td>15</td><td>Only the top discard can be taken; past discards are public knowledge</td></tr>
  <tr><td>16</td><td>Random first dealer, then rotation; the player after the dealer starts; if all remaining players go out together, the lowest score wins</td></tr>
</table>
{% </pane> %}

{% <pane label="1:appendix — showdown details" span="span-12"> %}
<table class="rules-table">
  <tr><th>#</th><th>Detail</th><th>Ruling</th></tr>
  <tr><td>a</td><td>Can the closer add cards to other players' melds in later showdown rounds?</td><td>Yes</td></tr>
  <tr><td>b</td><td>Does a closer who empties their hand during the showdown score &minus;10?</td><td>No. Minus 10 needs 0 unmatched cards at the moment of closing</td></tr>
  <tr><td>c</td><td>Must the closer lay down a split that meets the closing condition?</td><td>Yes, and the engine checks it</td></tr>
  <tr><td>d</td><td>Can a player keep a meld in hand to give the others nothing to build on?</td><td>Yes. The kept cards count as points</td></tr>
  <tr><td>e</td><td>Does anyone but the closer earn &minus;10 for an empty hand or &minus;50 for a 7-card run?</td><td>No. Both bonuses belong to the closer</td></tr>
  <tr><td>f</td><td>Are hands hidden during the showdown?</td><td>Yes. Only cards on the table are public until the count</td></tr>
</table>
{% </pane> %}

{% <pane label="1:appendix — engine clarifications" span="span-12"> %}
<table class="rules-table">
  <tr><th>#</th><th>Clarification</th></tr>
  <tr><td>C1</td><td>Closing with the card just taken from the discard pile is legal: rule 6 forbids only the face-up re-discard, and a close is face down</td></tr>
  <tr><td>C2</td><td>The closer's pass in their first showdown turn is legal only when their remaining hand is itself a closing residual; they must physically lay down the melds of some closing split</td></tr>
  <tr><td>C3</td><td>The starter (the seat after the dealer) is dealt one extra card, so 8; the discard pile begins empty and the starter's first action is a discard, not a draw</td></tr>
  <tr><td>C4</td><td>A hand ends as a stalemate on the 4th reshuffle (the count is capped at 3) or when nothing is left to reshuffle: every seat scores 0, no bonus, dealer rotates normally</td></tr>
  <tr><td>C5</td><td>An eliminated seat leaves the table; the remaining seats play on a smaller table until one is left, which wins</td></tr>
</table>
<p class="pane-sub">Source of truth: <code class="mono">docs/design.md</code> in the <a href="https://github.com/Congiuntivo/congAI">repository</a>. If this page and the engine disagree, the engine wins and this page is a bug.</p>
{% </pane> %}
