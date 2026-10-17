<script lang="ts">
  import { onMount } from "svelte";
  import { core } from "./lib/core";
  import { app, emitDocChanged } from "./lib/state.svelte";
  import { notifyBlobReady } from "./lib/editor";
  import Home from "./components/Home.svelte";
  import EditorView from "./components/EditorView.svelte";
  import Settings from "./components/Settings.svelte";
  import SyncSetup from "./components/SyncSetup.svelte";
  import ImportWizard from "./components/ImportWizard.svelte";
  import Trash from "./components/Trash.svelte";
  import Icon from "./components/Icon.svelte";
  import Dialog from "./components/Dialog.svelte";
  import LockScreen from "./components/LockScreen.svelte";

  // Nothing renders until prefs (theme, PIN lock) are known, so locked content never flashes.
  let booted = $state(false);

  onMount(() => {
    const mq = matchMedia("(min-width: 900px)");
    const setWide = () => (app.wide = mq.matches);
    setWide();
    mq.addEventListener("change", setWide);
    history.replaceState({}, "");

    core.on("entry-updated", (e) => app.upsert(e));
    core.on("entries-changed", () => app.refresh());
    core.on("doc-changed", ({ id }) => {
      emitDocChanged(id);
      app.refreshOne(id);
    });
    core.on("blob-ready", () => notifyBlobReady());
    core.on("sync-status", (s) => {
      if (s) app.sync = { ...(app.sync ?? ({} as any)), ...s };
    });

    // Pull when coming back to the app; the periodic worker covers the rest.
    const vis = () => {
      if (document.visibilityState === "visible" && app.sync?.configured) core.call("sync.now").catch(() => {});
    };
    document.addEventListener("visibilitychange", vis);

    app
      .loadPrefs()
      .catch(() => app.applyAppearance())
      .finally(() => (booted = true));
    app.refresh();
    app.refreshSync();
    const schemeMq = matchMedia("(prefers-color-scheme: dark)");
    const onScheme = () => app.applyAppearance();
    schemeMq.addEventListener("change", onScheme);
    return () => {
      mq.removeEventListener("change", setWide);
      schemeMq.removeEventListener("change", onScheme);
      document.removeEventListener("visibilitychange", vis);
    };
  });
</script>

{#snippet pageView()}
  {#if app.page === "settings"}
    <Settings />
  {:else if app.page === "sync"}
    <SyncSetup />
  {:else if app.page === "import"}
    <ImportWizard />
  {:else if app.page === "trash"}
    <Trash />
  {/if}
{/snippet}

{#if booted}
<div class="shell" class:wide={app.wide}>
  {#if app.wide}
    <aside class="side">
      <Home />
    </aside>
    <main class="main">
      {#if app.page}
        {@render pageView()}
      {:else if app.openId}
        {#key app.openId}
          <EditorView id={app.openId} />
        {/key}
      {:else}
        <div class="empty">
          <div class="empty-mark"><Icon name="book" size={34} stroke={1.4} /></div>
          <p>选一篇日记，或者</p>
          <button class="btn primary" onclick={() => app.newEntry()}><Icon name="plus" size={18} />写今天的日记</button>
        </div>
      {/if}
    </main>
  {:else if app.page}
    <div class="stack">{@render pageView()}</div>
  {:else if app.openId}
    <div class="stack">
      {#key app.openId}
        <EditorView id={app.openId} />
      {/key}
    </div>
  {:else}
    <div class="stack"><Home /></div>
  {/if}

  <Dialog />

  {#if app.toast}
    {#key app.toast.id}
      <div class="toast" class:error={app.toast.kind === "error"} role="status">{app.toast.text}</div>
    {/key}
  {/if}
</div>
{/if}

<!-- Opaque overlay rather than unmounting, so an open editor isn't torn down by a re-lock. -->
{#if booted && app.locked}
  <LockScreen />
{/if}

<style>
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .shell.wide {
    display: grid;
    grid-template-columns: minmax(320px, 380px) 1fr;
  }
  .side {
    border-right: 1px solid var(--line);
    background: var(--paper);
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .main {
    min-height: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--paper);
  }
  .stack {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    view-transition-name: stack;
  }
  .empty {
    margin: auto;
    text-align: center;
    color: var(--ink-faint);
    animation: fade-in 0.4s var(--ease);
  }
  .empty-mark {
    width: 72px;
    height: 72px;
    border-radius: 22px;
    margin: 0 auto 14px;
    display: grid;
    place-items: center;
    background: var(--paper-2);
    color: var(--ink-faint);
  }
  .empty p {
    margin: 0 0 14px;
  }
  .toast {
    position: fixed;
    left: 50%;
    bottom: calc(28px + env(safe-area-inset-bottom));
    transform: translateX(-50%);
    background: var(--ink);
    color: var(--paper);
    padding: 10px 18px;
    border-radius: 12px;
    font-size: 14px;
    font-weight: 500;
    box-shadow: var(--shadow-lg);
    z-index: 100;
    max-width: calc(100vw - 32px);
    animation: toast-in 0.32s var(--spring);
  }
  .toast.error {
    background: var(--danger);
    color: #fff;
  }
  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translate(-50%, 12px) scale(0.96);
    }
  }
</style>
