+++
title = "Clean-split close"
description = "When closing, prefer the close-card that leaves two perfect melds. Clears the m6 validation gate at 57.3% over 1000 paired deals."
date = 2026-11-28
template = "tactic.html"

[extra]
status = "validated"
milestone = "m6"
+++

{{ <tactic_header
    label="2:tactics — clean-split-close"
    title="Clean-split close"
    date="2026-11-28"
    status="validated"
    milestone="m6"
    milestone_href={get_url(path="/research/m6/", trailing_slash=true)} /> }}

{% <pane label="Idea" span="span-6"> %}
<p>When you have the option to close, prefer a close that leaves the remaining hand as two perfect melds. The <span class="chip mono">&minus;10</span> bonus at showdown is worth more than the cheapest available close.</p>
{% </pane> %}

{% <pane label="Why it works" span="span-6"> %}
<p>Conga rewards a terminal state where the closer has used every card. Closing early with a dirty hand costs points even on a win. The picker searches only among legal <code class="mono">Close</code> actions against a shared belief sample, so variance cancels in the relative comparison.</p>
{% </pane> %}

{% <pane label="Validation" span="span-12"> %}
{{ <stats
    rows={[
      "agent          vs rule-based         Wilson 95% CI",
      "─────────────────────────────────────────────────────",
      "rule-based     50.0%                 baseline",
      "clean-split    57.3%                 [54.21, 60.33]",
      "score-aware    57.9%                 [55.72, 60.05]",
    ]}
    note="Clean-split captures essentially all of the score-aware agent's edge. 1000 paired deals at seed 0x1." /> }}
{% </pane> %}

{% <pane label="When it fires" span="span-5"> %}
<ul class="checklist">
  <li><span class="mono checklist-tag">[1]</span><span>You have a legal <code class="mono">Close</code> action available.</span></li>
  <li><span class="mono checklist-tag">[2]</span><span>At least one close-card leaves two melds and no loose card.</span></li>
  <li><span class="mono checklist-tag">[3]</span><span>You are not so far behind that cheap wins no longer matter.</span></li>
</ul>
{% </pane> %}

{% <pane label="Rust signature" span="span-7"> %}
<pre class="mono code-block"><span class="syn-cm">// Picks the close-card that maximises the clean-split bonus</span>
<span class="syn-cm">// against a shared belief sample (D47, D50, slice 6 of m6).</span>
<span class="syn-kw">pub struct</span> <span class="syn-ty">CleanSplitCloseWrapper</span>&lt;<span class="syn-ty">P</span>: <span class="syn-ty">Player</span>&gt; {
    <span class="syn-dim">inner:</span> <span class="syn-ty">P</span>,
    <span class="syn-dim">samples:</span> <span class="syn-ty">u32</span>,
    <span class="syn-dim">seed:</span> <span class="syn-ty">u64</span>,
}</pre>
{% </pane> %}
