<script lang="ts">
  import { app } from "../lib/state.svelte";

  const d = $derived(app.dialog);
  function key(e: KeyboardEvent) {
    if (!d) return;
    if (e.key === "Escape") d.resolve(false);
    if (e.key === "Enter") d.resolve(true);
  }
</script>

<svelte:window onkeydown={key} />

{#if d}
  <div class="scrim" role="presentation" onclick={() => d.resolve(false)}></div>
  <div class="dialog card" role="alertdialog" aria-modal="true" aria-label={d.title}>
    <h3>{d.title}</h3>
    {#if d.text}<p class="muted">{d.text}</p>{/if}
    <div class="row">
      <button class="btn ghost" onclick={() => d.resolve(false)}>{d.cancel ?? "取消"}</button>
      <button class="btn {d.danger ? 'danger' : 'primary'}" onclick={() => d.resolve(true)}>{d.ok ?? "确定"}</button>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    background: rgba(20, 16, 10, 0.36);
    z-index: 90;
    animation: fade-in 0.2s var(--ease);
  }
  .dialog {
    position: fixed;
    z-index: 91;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    width: min(400px, calc(100vw - 40px));
    padding: 22px 22px 16px;
    box-shadow: var(--shadow-lg);
    animation: pop 0.26s var(--spring);
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translate(-50%, -46%) scale(0.96);
    }
  }
  h3 {
    margin: 0 0 8px;
    font-size: 17px;
  }
  p {
    margin: 0 0 16px;
    font-size: 14px;
    white-space: pre-wrap;
  }
  .row {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
