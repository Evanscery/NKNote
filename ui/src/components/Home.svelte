<script lang="ts">
  import { app } from "../lib/state.svelte";
  import { core } from "../lib/core";
  import Icon from "./Icon.svelte";
  import Timeline from "./Timeline.svelte";
  import Calendar from "./Calendar.svelte";
  import SyncBadge from "./SyncBadge.svelte";

  let searching = $state(!!app.query);
  let q = $state(app.query);
  let timer: ReturnType<typeof setTimeout>;
  let input: HTMLInputElement | undefined = $state();

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(() => app.runSearch(q), 160);
  }
  function openSearch() {
    searching = true;
    queueMicrotask(() => input?.focus());
  }
  function closeSearch() {
    searching = false;
    q = "";
    app.runSearch("");
  }
  const total = $derived(app.entries.length);
</script>

<header class="bar">
  {#if searching}
    <div class="search">
      <Icon name="search" size={18} />
      <input
        bind:this={input}
        bind:value={q}
        oninput={onInput}
        placeholder="搜索标题和正文"
        enterkeyhint="search"
        onkeydown={(e) => e.key === "Escape" && closeSearch()}
      />
      <button class="icon-btn" aria-label="关闭搜索" onclick={closeSearch}><Icon name="x" size={18} /></button>
    </div>
  {:else}
    <h1>日记</h1>
    <div class="actions">
      <SyncBadge />
      <button class="icon-btn" aria-label="搜索" onclick={openSearch}><Icon name="search" /></button>
      <button class="icon-btn" class:on={app.page === "settings"} aria-label="设置" onclick={() => app.openPage("settings")}>
        <Icon name="settings" />
      </button>
    </div>
  {/if}
</header>

{#if !searching}
  <div class="sub">
    <div class="seg">
      <button class:on={app.home === "timeline"} onclick={() => (app.home = "timeline")}>时间线</button>
      <button class:on={app.home === "calendar"} onclick={() => (app.home = "calendar")}>日历</button>
    </div>
    <span class="count faint">{total} 篇</span>
    {#if app.wide}
      <button class="btn primary small" onclick={() => app.newEntry()}><Icon name="plus" size={16} />新日记</button>
    {/if}
  </div>
{/if}

<div class="list scroll">
  {#if searching && app.results}
    {#if app.results.length}
      <Timeline entries={app.results} grouped={false} highlight={q} />
    {:else}
      <p class="none">没有找到 “{q}”</p>
    {/if}
  {:else if searching}
    <p class="none faint">输入关键词，支持中文</p>
  {:else if app.home === "calendar"}
    <Calendar />
  {:else if app.loaded && !app.entries.length}
    <div class="welcome">
      <div class="mark"><Icon name="pen" size={30} stroke={1.5} /></div>
      <h2>开始写第一篇日记</h2>
      <p class="muted">内容保存在本机；开启同步后，上传前会端到端加密。</p>
      <div class="welcome-actions">
        <button class="btn primary" onclick={() => app.newEntry()}><Icon name="plus" size={18} />写今天</button>
        <button class="btn" onclick={() => app.openPage("import")}><Icon name="upload" size={18} />从旧日记导入</button>
      </div>
    </div>
  {:else}
    <Timeline entries={app.entries} grouped={true} />
  {/if}
</div>

{#if !app.wide && !searching}
  <button class="fab" aria-label="写日记" onclick={() => app.newEntry()}><Icon name="plus" size={26} stroke={2.2} /></button>
{/if}

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 12px 6px 20px;
    min-height: 60px;
  }
  h1 {
    font-size: 24px;
    font-weight: 800;
    letter-spacing: 0.02em;
    margin: 0;
    flex: 1;
  }
  .actions {
    display: flex;
    gap: 2px;
    align-items: center;
  }
  .search {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    background: var(--paper-2);
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 0 0 0 12px;
    color: var(--ink-faint);
    animation: fade-in 0.2s var(--ease);
  }
  .search input {
    flex: 1;
    border: 0;
    background: none;
    outline: none;
    padding: 10px 0;
    color: var(--ink);
    font-size: 15px;
    min-width: 0;
  }
  .sub {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 4px 20px 10px;
  }
  .count {
    flex: 1;
    font-size: 13px;
  }
  .list {
    flex: 1;
    min-height: 0;
    padding: 0 12px calc(96px + env(safe-area-inset-bottom));
  }
  .none {
    text-align: center;
    padding: 48px 0;
    color: var(--ink-soft);
  }
  .welcome {
    text-align: center;
    padding: 56px 16px;
    animation: page-up 0.4s var(--ease);
  }
  .welcome .mark {
    width: 68px;
    height: 68px;
    margin: 0 auto 16px;
    border-radius: 20px;
    background: var(--accent-soft);
    color: var(--accent);
    display: grid;
    place-items: center;
  }
  .welcome h2 {
    margin: 0 0 6px;
    font-size: 19px;
  }
  .welcome p {
    margin: 0 0 22px;
    font-size: 14px;
  }
  .welcome-actions {
    display: flex;
    gap: 10px;
    justify-content: center;
    flex-wrap: wrap;
  }
  .fab {
    position: fixed;
    right: 20px;
    bottom: calc(24px + env(safe-area-inset-bottom));
    width: 58px;
    height: 58px;
    border-radius: 19px;
    background: var(--accent);
    color: var(--accent-ink);
    display: grid;
    place-items: center;
    box-shadow: 0 8px 24px color-mix(in srgb, var(--accent) 40%, transparent), var(--shadow);
    transition: transform 0.2s var(--spring);
    z-index: 20;
  }
  .fab:active {
    transform: scale(0.9);
  }
</style>
