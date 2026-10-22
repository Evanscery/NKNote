<script lang="ts">
  import { onMount } from "svelte";
  import { core, type EntrySummary } from "../lib/core";
  import { app } from "../lib/state.svelte";
  import { prettyDate } from "../lib/format";
  import Icon from "./Icon.svelte";
  import PageHead from "./PageHead.svelte";

  let items = $state<EntrySummary[] | null>(null);

  async function load() {
    const all = await core.listEntries(true);
    // Blank drafts that were auto-discarded aren't worth showing.
    items = all.filter((e) => e.title || e.preview || e.images);
  }
  onMount(load);

  async function restore(e: EntrySummary) {
    const s = await core.call<EntrySummary>("entries.restore", { id: e.id });
    app.upsert(s);
    items = items!.filter((x) => x.id !== e.id);
    app.notify("已恢复");
  }
</script>

<div class="page-wrap">
  <PageHead title="回收站" />
  <div class="scroll body">
    <p class="faint small note">删除的日记保留在这里，并会同步到其他设备的回收站。</p>
    {#if items && !items.length}
      <div class="empty faint"><Icon name="trash" size={30} stroke={1.4} /><p>回收站是空的</p></div>
    {/if}
    {#each items ?? [] as e (e.id)}
      <div class="card row">
        <div class="grow">
          <div class="t">{e.title || e.preview.split("\n")[0].slice(0, 30) || "无标题"}</div>
          <div class="faint small">{prettyDate(e.date)} · {e.words} 字{e.images ? ` · ${e.images} 张图` : ""}</div>
        </div>
        <button class="btn small" onclick={() => restore(e)}><Icon name="restore" size={16} />恢复</button>
      </div>
    {/each}
  </div>
</div>

<style>
  .page-wrap {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    animation: page-in 0.28s var(--ease);
  }
  .body {
    flex: 1;
    padding: 0 16px 48px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .body > * {
    width: 100%;
    max-width: 640px;
    margin-left: auto;
    margin-right: auto;
  }
  .note {
    margin: 0 auto 6px;
    padding: 0 4px;
  }
  .small {
    font-size: 12.5px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .t {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .empty {
    text-align: center;
    padding: 60px 0;
  }
</style>
