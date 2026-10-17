<script lang="ts">
  import { app } from "../lib/state.svelte";
  import { core, type EntrySummary } from "../lib/core";
  import { localDate, prettyDate } from "../lib/format";
  import Icon from "./Icon.svelte";
  import EntryCard from "./EntryCard.svelte";

  const today = localDate();
  let picked = $state(today);
  let dir = $state(0);

  const byDate = $derived.by(() => {
    const m = new Map<string, EntrySummary[]>();
    for (const e of app.entries) {
      const l = m.get(e.date);
      if (l) l.push(e);
      else m.set(e.date, [e]);
    }
    return m;
  });

  const cells = $derived.by(() => {
    const [y, mo] = app.calMonth.split("-").map(Number);
    const first = new Date(y, mo - 1, 1);
    const lead = (first.getDay() + 6) % 7; // Monday first
    const days = new Date(y, mo, 0).getDate();
    const out: (string | null)[] = Array(lead).fill(null);
    for (let d = 1; d <= days; d++) out.push(`${app.calMonth}-${String(d).padStart(2, "0")}`);
    while (out.length % 7) out.push(null);
    return out;
  });

  const monthCount = $derived(app.entries.filter((e) => e.date.startsWith(app.calMonth)).length);

  function shift(n: number) {
    const [y, m] = app.calMonth.split("-").map(Number);
    const d = new Date(y, m - 1 + n, 1);
    dir = n;
    app.calMonth = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  }
  function goToday() {
    dir = 0;
    app.calMonth = today.slice(0, 7);
    picked = today;
  }

  // Horizontal swipe changes month.
  let sx = 0,
    sy = 0;
  function ts(e: TouchEvent) {
    sx = e.touches[0].clientX;
    sy = e.touches[0].clientY;
  }
  function te(e: TouchEvent) {
    const dx = e.changedTouches[0].clientX - sx;
    const dy = e.changedTouches[0].clientY - sy;
    if (Math.abs(dx) > 60 && Math.abs(dx) > Math.abs(dy) * 1.5) shift(dx < 0 ? 1 : -1);
  }

  const [cy, cm] = $derived(app.calMonth.split("-").map(Number));
  const pickedEntries = $derived(byDate.get(picked) ?? []);
</script>

<div class="cal">
  <div class="head">
    <button class="icon-btn" aria-label="上个月" onclick={() => shift(-1)}><Icon name="left" /></button>
    <div class="title">
      <b>{cy}年{cm}月</b>
      <span class="faint">{monthCount} 篇</span>
    </div>
    <button class="icon-btn" aria-label="下个月" onclick={() => shift(1)}><Icon name="right" /></button>
  </div>
  <div class="week faint">
    {#each ["一", "二", "三", "四", "五", "六", "日"] as w}<span>{w}</span>{/each}
  </div>
  {#key app.calMonth}
    <div class="grid" role="group" style="--dir:{dir}" ontouchstart={ts} ontouchend={te}>
      {#each cells as c}
        {#if c}
          {@const es = byDate.get(c)}
          {@const cover = es?.find((e) => e.cover)?.cover}
          <button
            class="day"
            class:has={!!es}
            class:today={c === today}
            class:picked={c === picked}
            class:future={c > today}
            onclick={() => (picked = c)}
          >
            {#if cover}<img src={core.blobUrl(cover)} alt="" loading="lazy" />{/if}
            <span>{Number(c.slice(8))}</span>
          </button>
        {:else}
          <i></i>
        {/if}
      {/each}
    </div>
  {/key}
  <div class="picked">
    <div class="picked-head">
      <b>{prettyDate(picked)}</b>
      {#if app.calMonth !== today.slice(0, 7) || picked !== today}
        <button class="btn ghost small" onclick={goToday}>回到今天</button>
      {/if}
      <span class="sp"></span>
      <button class="btn small" onclick={() => app.newEntry(picked)}><Icon name="plus" size={16} />写这天</button>
    </div>
    <div class="picked-list">
      {#each pickedEntries as e (e.id)}
        <EntryCard entry={e} selected={app.wide && app.openId === e.id} />
      {:else}
        <p class="faint none">这天还没有日记</p>
      {/each}
    </div>
  </div>
</div>

<style>
  .cal {
    padding: 4px 4px 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-bottom: 6px;
  }
  .title {
    flex: 1;
    text-align: center;
  }
  .title b {
    font-size: 16px;
  }
  .title span {
    font-size: 12px;
    margin-left: 6px;
  }
  .week,
  .grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 5px;
  }
  .week span {
    text-align: center;
    font-size: 12px;
    padding: 4px 0;
  }
  .grid {
    animation: slide 0.28s var(--ease);
    touch-action: pan-y;
  }
  @keyframes slide {
    from {
      opacity: 0;
      transform: translateX(calc(var(--dir) * 24px));
    }
  }
  .day {
    aspect-ratio: 1;
    border-radius: 11px;
    position: relative;
    overflow: hidden;
    display: grid;
    place-items: center;
    font-size: 14px;
    font-variant-numeric: tabular-nums;
    transition: background 0.15s var(--ease), transform 0.12s var(--ease);
  }
  .day:active {
    transform: scale(0.92);
  }
  .day:hover {
    background: var(--paper-2);
  }
  .day.future {
    color: var(--ink-faint);
  }
  .day.has {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 700;
  }
  .day img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.85;
  }
  .day:has(img) span {
    position: relative;
    color: #fff;
    text-shadow: 0 1px 4px rgba(0, 0, 0, 0.6);
  }
  .day.today {
    box-shadow: inset 0 0 0 1.5px var(--accent);
  }
  .day.picked {
    box-shadow: 0 0 0 2px var(--accent);
  }
  .picked {
    margin-top: 18px;
  }
  .picked-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 4px 10px;
  }
  .sp {
    flex: 1;
  }
  .picked-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .none {
    text-align: center;
    padding: 18px 0;
    margin: 0;
  }
</style>
