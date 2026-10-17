<script lang="ts">
  import { app } from "../lib/state.svelte";
  import { core } from "../lib/core";
  import Icon from "./Icon.svelte";

  const s = $derived(app.sync);
  const state = $derived(
    !s?.configured ? "off" : s.running ? "running" : s.lastError ? "error" : s.pendingEntries + s.pendingBlobs > 0 ? "pending" : "ok",
  );
  const label = $derived(
    {
      off: "未开启同步",
      running: "正在同步…",
      error: "同步出错：" + (s?.lastError ?? ""),
      pending: "有改动等待同步",
      ok: "已同步",
    }[state],
  );

  function click() {
    if (state === "off") app.openPage("sync");
    else if (state === "error") app.openPage("settings");
    else core.call("sync.now").catch((e) => app.notify(String(e), "error"));
  }
</script>

<button class="icon-btn badge {state}" aria-label={label} title={label} onclick={click}>
  {#if state === "off"}
    <Icon name="cloudoff" />
  {:else if state === "running"}
    <span class="spin"><Icon name="refresh" /></span>
  {:else if state === "error"}
    <Icon name="alert" />
  {:else}
    <Icon name="cloud" />
  {/if}
  {#if state === "pending" || state === "ok"}<i></i>{/if}
</button>

<style>
  .badge {
    position: relative;
  }
  .badge.error {
    color: var(--danger);
  }
  .badge.off {
    color: var(--ink-faint);
  }
  i {
    position: absolute;
    right: 8px;
    bottom: 9px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
    border: 1.5px solid var(--paper);
  }
  .pending i {
    background: var(--warn);
  }
  .spin {
    display: grid;
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
