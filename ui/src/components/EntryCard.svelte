<script lang="ts">
  import type { EntrySummary } from "../lib/core";
  import { core } from "../lib/core";
  import { app } from "../lib/state.svelte";
  import { parseDate, weekday, moodEmoji } from "../lib/format";
  import Icon from "./Icon.svelte";

  let { entry, selected = false, highlight = "" }: { entry: EntrySummary; selected?: boolean; highlight?: string } =
    $props();

  const d = $derived(parseDate(entry.date));
  // Untitled entries: a short first paragraph stands in as the heading; a long one is shown as body text.
  const shown = $derived.by(() => {
    const lines = entry.preview.split("\n");
    if (entry.title) return { title: entry.title, preview: lines.join(" ") };
    if (!entry.preview) return { title: entry.images ? "" : "无标题", preview: "" };
    if (lines[0].length <= 40 && (lines.length > 1 || lines[0].length <= 24))
      return { title: lines[0], preview: lines.slice(1).join(" ") };
    return { title: "", preview: lines.join(" ") };
  });
  const title = $derived(shown.title);
  const preview = $derived(shown.preview);

  function parts(text: string, q: string) {
    if (!q.trim()) return [{ t: text, m: false }];
    const needle = q.trim().toLowerCase();
    const out: { t: string; m: boolean }[] = [];
    const lower = text.toLowerCase();
    let i = 0;
    for (;;) {
      const j = lower.indexOf(needle, i);
      if (j < 0) break;
      if (j > i) out.push({ t: text.slice(i, j), m: false });
      out.push({ t: text.slice(j, j + needle.length), m: true });
      i = j + needle.length;
    }
    out.push({ t: text.slice(i), m: false });
    return out;
  }
</script>

<button class="card entry" class:selected onclick={() => app.open(entry.id)}>
  <div class="date">
    <b>{d.getDate()}</b>
    <span>{weekday(entry.date)}</span>
  </div>
  <div class="body">
    {#if title || entry.mood}
      <div class="title">
        {#each parts(title, highlight) as p}{#if p.m}<mark>{p.t}</mark>{:else}{p.t}{/if}{/each}
        {#if entry.mood}<span class="mood">{moodEmoji(entry.mood)}</span>{/if}
      </div>
    {/if}
    {#if preview}
      <div class="preview" class:solo={!title}>
        {#each parts(preview, highlight) as p}{#if p.m}<mark>{p.t}</mark>{:else}{p.t}{/if}{/each}
      </div>
    {/if}
    <div class="meta">
      {#if highlight}<span>{entry.date}</span>{/if}
      {#if entry.merged}<span class="chip warn"><Icon name="merge" size={12} />已合并</span>{/if}
      {#if entry.images}<span><Icon name="image" size={13} /> {entry.images}</span>{/if}
      {#if entry.words}<span>{entry.words} 字</span>{/if}
    </div>
  </div>
  {#if entry.cover}
    <div class="cover"><img src={core.blobUrl(entry.cover)} alt="" loading="lazy" decoding="async" /></div>
  {/if}
</button>

<style>
  .entry {
    display: flex;
    gap: 14px;
    align-items: stretch;
    text-align: left;
    padding: 14px 14px 12px 12px;
    width: 100%;
    content-visibility: auto;
    contain-intrinsic-size: auto 96px;
    transition: transform 0.16s var(--ease), box-shadow 0.2s var(--ease), border-color 0.2s;
  }
  .entry:hover {
    box-shadow: var(--shadow);
  }
  .entry:active {
    transform: scale(0.985);
  }
  .entry.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent), var(--shadow-sm);
  }
  .date {
    width: 40px;
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding-top: 1px;
  }
  .date b {
    font-size: 24px;
    line-height: 1.1;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .date span {
    font-size: 11.5px;
    color: var(--ink-faint);
    margin-top: 2px;
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 650;
    font-size: 15.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mood {
    margin-left: 4px;
    font-size: 14px;
  }
  .preview {
    margin-top: 3px;
    font-size: 13.5px;
    color: var(--ink-soft);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    line-height: 1.55;
  }
  .preview.solo {
    margin-top: 0;
    color: var(--ink);
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    margin-top: 7px;
    font-size: 12px;
    color: var(--ink-faint);
  }
  .meta span {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .cover {
    width: 72px;
    height: 72px;
    flex: none;
    border-radius: 10px;
    overflow: hidden;
    background: var(--paper-2);
    align-self: center;
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  mark {
    background: var(--accent-soft);
    color: var(--accent);
    border-radius: 3px;
    padding: 0 1px;
  }
</style>
