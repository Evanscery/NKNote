<script lang="ts">
  import { app } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  let pin = $state("");
  let shake = $state(false);
  let checking = false;

  async function press(d: string) {
    if (checking || shake || pin.length >= 8) return;
    pin += d;
    const len = app.lock?.len;
    if (len ? pin.length === len : pin.length >= 4) {
      checking = true;
      const ok = await app.unlock(pin);
      checking = false;
      if (ok) return;
      if (len || pin.length >= 8) fail();
    }
  }
  function fail() {
    shake = true;
    setTimeout(() => {
      shake = false;
      pin = "";
    }, 420);
  }
  function del() {
    pin = pin.slice(0, -1);
  }
  function key(e: KeyboardEvent) {
    if (/^\d$/.test(e.key)) press(e.key);
    else if (e.key === "Backspace") del();
    else if (e.key === "Enter" && pin) fail();
  }
</script>

<svelte:window onkeydown={key} />

<div class="lock">
  <div class="mark"><Icon name="lock" size={28} /></div>
  <h2>输入 PIN 解锁</h2>
  <div class="dots" class:shake>
    {#each Array(app.lock?.len ?? Math.max(4, pin.length)) as _, i}<i class:on={i < pin.length}></i>{/each}
  </div>
  <div class="pad">
    {#each ["1", "2", "3", "4", "5", "6", "7", "8", "9"] as d}
      <button onclick={() => press(d)}>{d}</button>
    {/each}
    <span></span>
    <button onclick={() => press("0")}>0</button>
    <button aria-label="删除" onclick={del}><Icon name="back" size={22} /></button>
  </div>
</div>

<style>
  .lock {
    position: fixed;
    inset: 0;
    z-index: 200;
    background: var(--paper);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 24px;
    animation: fade-in 0.2s var(--ease);
  }
  .mark {
    width: 64px;
    height: 64px;
    border-radius: 20px;
    background: var(--accent-soft);
    color: var(--accent);
    display: grid;
    place-items: center;
  }
  h2 {
    font-size: 17px;
    margin: 18px 0 18px;
  }
  .dots {
    display: flex;
    gap: 14px;
    height: 16px;
    margin-bottom: 36px;
  }
  .dots i {
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: 1.5px solid var(--ink-faint);
    transition: background 0.15s, border-color 0.15s;
  }
  .dots i.on {
    background: var(--accent);
    border-color: var(--accent);
  }
  .shake {
    animation: shake 0.4s var(--ease);
  }
  @keyframes shake {
    20%,
    60% {
      transform: translateX(-9px);
    }
    40%,
    80% {
      transform: translateX(9px);
    }
  }
  .pad {
    display: grid;
    grid-template-columns: repeat(3, 72px);
    gap: 14px 26px;
  }
  .pad button {
    width: 72px;
    height: 72px;
    border-radius: 50%;
    font-size: 26px;
    font-weight: 500;
    display: grid;
    place-items: center;
    background: var(--paper-2);
    transition: transform 0.12s var(--ease), background 0.15s;
  }
  .pad button:active {
    transform: scale(0.9);
    background: var(--paper-3);
  }
  .pad button:last-child {
    background: none;
  }
</style>
