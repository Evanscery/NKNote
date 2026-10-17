<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  let { title, actions }: { title: string; actions?: Snippet } = $props();
</script>

<header class="head">
  <button class="icon-btn" aria-label="返回" onclick={() => app.back()}><Icon name="back" size={22} /></button>
  <h2>{title}</h2>
  {@render actions?.()}
</header>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 12px 6px;
    min-height: 58px;
  }
  h2 {
    flex: 1;
    margin: 0;
    font-size: 18px;
    font-weight: 700;
  }
</style>
