<script lang="ts">
  import type { EntrySummary } from "../lib/core";
  import { app } from "../lib/state.svelte";
  import { monthKey, monthLabel } from "../lib/format";
  import EntryCard from "./EntryCard.svelte";

  let {
    entries,
    grouped = true,
    highlight = "",
  }: { entries: EntrySummary[]; grouped?: boolean; highlight?: string } = $props();

  // Render progressively: long imported diaries can have thousands of entries.
  let limit = $state(80);
  let sentinel: HTMLElement | undefined = $state();
  $effect(() => {
    if (!sentinel) return;
    const io = new IntersectionObserver((xs) => {
      if (xs.some((x) => x.isIntersecting)) limit += 120;
    });
    io.observe(sentinel);
    return () => io.disconnect();
  });

  const groups = $derived.by(() => {
    const shown = entries.slice(0, limit);
    if (!grouped) return [{ key: "", items: shown }];
    const out: { key: string; items: EntrySummary[] }[] = [];
    for (const e of shown) {
      const k = monthKey(e.date);
      if (out.at(-1)?.key !== k) out.push({ key: k, items: [] });
      out.at(-1)!.items.push(e);
    }
    return out;
  });
</script>

{#each groups as g (g.key)}
  {#if g.key}
    <div class="month">
      <span>{monthLabel(g.key)}</span>
    </div>
  {/if}
  <div class="items">
    {#each g.items as e (e.id)}
      <EntryCard entry={e} selected={app.wide && app.openId === e.id} {highlight} />
    {/each}
  </div>
{/each}
{#if entries.length > limit}
  <div bind:this={sentinel} class="more faint">…</div>
{/if}

<style>
  .month {
    position: sticky;
    top: 0;
    z-index: 2;
    padding: 14px 8px 8px;
    background: linear-gradient(var(--paper) 70%, transparent);
  }
  .month span {
    font-size: 13px;
    font-weight: 700;
    color: var(--ink-soft);
    letter-spacing: 0.04em;
  }
  .items {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .more {
    text-align: center;
    padding: 20px;
  }
</style>
