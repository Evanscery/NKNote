<script lang="ts">
  import { onMount } from "svelte";
  import { core } from "../lib/core";
  import { app } from "../lib/state.svelte";
  import { bytes, prettyDate } from "../lib/format";
  import Icon from "./Icon.svelte";
  import PageHead from "./PageHead.svelte";

  type Item = {
    key: string;
    date: string;
    dateSource: string;
    title: string;
    preview: string;
    words: number;
    images: number;
    source: string;
    status: "new" | "duplicate" | "similar" | "sameDay";
    matchId: string | null;
    matchTitle: string | null;
    score: number;
    decision: "new" | "skip" | "append";
  };
  type Analysis = { planId: string; items: Item[]; files: number; skipped: string[] };
  type History = { id: string; created: number; summary: string; undone: boolean };

  let step = $state<"pick" | "reading" | "review" | "done">("pick");
  let progress = $state({ done: 0, total: 0, bytes: 0 });
  let plan = $state<Analysis | null>(null);
  let decisions = $state<Record<string, Item["decision"]>>({});
  let filter = $state<"all" | Item["status"]>("all");
  let shown = $state(60);
  let result = $state<{ id: string; created: number; appended: number; skipped: number } | null>(null);
  let history = $state<History[]>([]);
  let busy = $state(false);
  let dragging = $state(false);
  let fileEl: HTMLInputElement | undefined = $state();
  let dirEl: HTMLInputElement | undefined = $state();

  onMount(loadHistory);
  async function loadHistory() {
    history = await core.call("import.history").catch(() => []);
  }

  async function ingest(files: File[]) {
    files = files.filter((f) => f.size > 0);
    if (!files.length) return;
    step = "reading";
    progress = { done: 0, total: files.length, bytes: 0 };
    try {
      await core.call("import.reset");
      for (const f of files) {
        const name = (f as any).webkitRelativePath || f.name;
        await core.bin("import.add", { name, modified: f.lastModified || null }, new Uint8Array(await f.arrayBuffer()));
        progress.done++;
        progress.bytes += f.size;
      }
      const a = await core.call<Analysis>("import.analyze", { tzOffsetMin: -new Date().getTimezoneOffset() });
      plan = a;
      decisions = Object.fromEntries(a.items.map((i) => [i.key, i.decision]));
      filter = "all";
      shown = 60;
      step = "review";
    } catch (e) {
      app.notify("读取失败：" + e, "error");
      step = "pick";
    }
  }

  function onPick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const files = [...(input.files ?? [])];
    input.value = "";
    ingest(files);
  }
  function onDrop(e: DragEvent) {
    e.preventDefault();
    dragging = false;
    ingest([...(e.dataTransfer?.files ?? [])]);
  }

  const counts = $derived.by(() => {
    const c = { all: 0, new: 0, duplicate: 0, similar: 0, sameDay: 0 };
    for (const i of plan?.items ?? []) {
      c.all++;
      c[i.status]++;
    }
    return c;
  });
  const chosen = $derived.by(() => {
    const c = { new: 0, append: 0, skip: 0 };
    for (const d of Object.values(decisions)) c[d]++;
    return c;
  });
  const visible = $derived((plan?.items ?? []).filter((i) => filter === "all" || i.status === filter));

  function setAll(status: Item["status"], d: Item["decision"]) {
    for (const i of plan?.items ?? []) if (i.status === status && (d !== "append" || i.matchId)) decisions[i.key] = d;
  }

  async function commit() {
    busy = true;
    try {
      result = await core.call("import.commit", { planId: plan!.planId, decisions: $state.snapshot(decisions) });
      step = "done";
      loadHistory();
    } catch (e) {
      app.notify("导入失败：" + e, "error");
    } finally {
      busy = false;
    }
  }

  async function undo(id: string) {
    const ok = await app.ask({
      title: "撤销这次导入？",
      text: "新建的日记会移到回收站，追加进已有日记的段落会被移除。导入之后你自己写的内容不受影响。",
      ok: "撤销",
      danger: true,
    });
    if (!ok) return;
    const r = await core.call<{ reverted: number }>("import.undo", { id });
    app.notify(`已撤销（${r.reverted} 篇）`);
    loadHistory();
    if (step === "done") {
      step = "pick";
      result = null;
    }
  }

  const statusLabel: Record<Item["status"], string> = { new: "新", duplicate: "重复", similar: "相似", sameDay: "同日已有" };
  const statusChip: Record<Item["status"], string> = { new: "ok", duplicate: "", similar: "warn", sameDay: "accent" };
  const sourceLabel: Record<string, string> = {
    heading: "",
    filename: "日期取自文件名",
    modified: "日期取自修改时间",
    exif: "日期取自照片",
    today: "未识别日期",
    dayone: "",
    frontmatter: "",
  };
</script>

<div class="page-wrap">
  <PageHead title="导入日记" />
  <div class="scroll body">
    {#if step === "pick"}
      <div
        class="drop card"
        class:dragging
        role="region"
        aria-label="拖放文件"
        ondragover={(e) => {
          e.preventDefault();
          dragging = true;
        }}
        ondragleave={() => (dragging = false)}
        ondrop={onDrop}
      >
        <div class="hero"><Icon name="upload" size={28} /></div>
        <h3>把旧日记搬进来</h3>
        <p class="muted small">
          支持单个或多个 <b>txt / md</b>、<b>zip</b> 压缩包（可含图片和文件夹）、<b>Day One</b> 导出、以及直接选择<b>照片</b>。会自动识别日期、拆分成单篇、检测重复，导入前可以逐条确认。
        </p>
        <div class="btns">
          <button class="btn primary" onclick={() => fileEl?.click()}><Icon name="folder" size={18} />选择文件</button>
          {#if core.platform !== "android"}
            <button class="btn" onclick={() => dirEl?.click()}>选择整个文件夹</button>
          {/if}
        </div>
        <input bind:this={fileEl} type="file" multiple hidden accept=".txt,.md,.markdown,.text,.zip,.json,image/*" onchange={onPick} />
        <input bind:this={dirEl} type="file" multiple hidden webkitdirectory onchange={onPick} />
      </div>
      <div class="tips small faint">
        <p>能识别的日期写法：2023-05-01、2023.5.1、2023年5月1日、二〇二三年五月一日、5月1日 星期一、May 1, 2023、20230501 …</p>
        <p>GBK / GB18030 编码的老文本会自动转换。</p>
      </div>

      {#if history.length}
        <div class="section-title">导入记录</div>
        <div class="card hist">
          {#each history as h (h.id)}
            <div class="hrow">
              <div class="grow">
                <div>{h.summary}</div>
                <div class="faint small">{new Date(h.created).toLocaleString()}</div>
              </div>
              {#if h.undone}
                <span class="chip">已撤销</span>
              {:else}
                <button class="btn small ghost" onclick={() => undo(h.id)}><Icon name="restore" size={16} />撤销</button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    {:else if step === "reading"}
      <div class="card center-card">
        <div class="spinner"></div>
        <h3>{progress.done < progress.total ? "正在读取文件…" : "正在分析…"}</h3>
        <p class="muted small">{progress.done} / {progress.total} 个文件 · {bytes(progress.bytes)}</p>
        <div class="bar"><i style="width:{progress.total ? (progress.done / progress.total) * 100 : 0}%"></i></div>
      </div>
    {:else if step === "review" && plan}
      <div class="summary card">
        <div>
          <b>识别出 {counts.all} 篇</b>
          <span class="faint small">来自 {plan.files} 个文件</span>
        </div>
        <div class="faint small">
          将新建 {chosen.new} 篇 · 追加 {chosen.append} 篇 · 跳过 {chosen.skip} 篇
        </div>
      </div>

      <div class="filters">
        {#each [["all", "全部"], ["new", "新"], ["duplicate", "重复"], ["similar", "相似"], ["sameDay", "同日已有"]] as [k, l]}
          {#if k === "all" || counts[k as keyof typeof counts]}
            <button class="chip filter" class:on={filter === k} onclick={() => ((filter = k as any), (shown = 60))}>
              {l} {counts[k as keyof typeof counts]}
            </button>
          {/if}
        {/each}
      </div>

      {#if filter === "similar" || filter === "sameDay"}
        <div class="bulk">
          <span class="faint small">批量：</span>
          <button class="btn small" onclick={() => setAll(filter as any, "append")}>都追加到已有</button>
          <button class="btn small" onclick={() => setAll(filter as any, "new")}>都单独新建</button>
          <button class="btn small" onclick={() => setAll(filter as any, "skip")}>都跳过</button>
        </div>
      {/if}

      <div class="items">
        {#each visible.slice(0, shown) as it (it.key)}
          <div class="card item" class:skip={decisions[it.key] === "skip"}>
            <div class="ihead">
              <b class="date">{prettyDate(it.date)}</b>
              <span class="faint small">{it.date}</span>
              {#if sourceLabel[it.dateSource]}<span class="chip {it.dateSource === 'today' ? 'danger' : ''}">{sourceLabel[it.dateSource]}</span>{/if}
              <span class="grow"></span>
              <span class="chip {statusChip[it.status]}">{statusLabel[it.status]}</span>
            </div>
            {#if it.title}<div class="ititle">{it.title}</div>{/if}
            <div class="ipreview">{it.preview || "（空）"}</div>
            <div class="imeta faint small">
              <span>{it.words} 字</span>
              {#if it.images}<span><Icon name="image" size={12} /> {it.images}</span>{/if}
              <span class="src">{it.source}</span>
            </div>
            {#if it.matchId}
              <div class="match small">
                <Icon name="merge" size={14} />
                {it.status === "duplicate" ? "和已有日记相同" : it.status === "similar" ? `和已有日记相似（${Math.round(it.score * 100)}%）` : "当天已有日记"}：
                <b>{it.matchTitle || "无标题"}</b>
              </div>
            {/if}
            <div class="seg dec">
              <button class:on={decisions[it.key] === "new"} onclick={() => (decisions[it.key] = "new")}>新建</button>
              <button class:on={decisions[it.key] === "append"} disabled={!it.matchId} onclick={() => (decisions[it.key] = "append")}>追加到已有</button>
              <button class:on={decisions[it.key] === "skip"} onclick={() => (decisions[it.key] = "skip")}>跳过</button>
            </div>
          </div>
        {/each}
        {#if visible.length > shown}
          <button class="btn block" onclick={() => (shown += 200)}>再显示 {Math.min(200, visible.length - shown)} 条</button>
        {/if}
      </div>

      {#if plan.skipped.length}
        <details class="skipped small">
          <summary class="faint">{plan.skipped.length} 个文件无法识别，已忽略</summary>
          <ul>
            {#each plan.skipped as s}<li>{s}</li>{/each}
          </ul>
        </details>
      {/if}
    {:else if step === "done" && result}
      <div class="card center-card">
        <div class="hero ok"><Icon name="check" size={28} /></div>
        <h3>导入完成</h3>
        <p class="muted">新建 {result.created} 篇 · 追加 {result.appended} 篇 · 跳过 {result.skipped} 篇</p>
        <div class="btns">
          <button class="btn" onclick={() => undo(result!.id)}><Icon name="restore" size={18} />撤销这次导入</button>
          <button class="btn primary" onclick={() => app.back()}>去看看</button>
        </div>
      </div>
    {/if}
  </div>
  {#if step === "review" && plan}
    <div class="footer">
      <button class="btn ghost" onclick={() => ((step = "pick"), (plan = null))}>取消</button>
      <button class="btn primary grow" onclick={commit} disabled={busy || chosen.new + chosen.append === 0}>
        {busy ? "正在导入…" : `导入 ${chosen.new + chosen.append} 篇`}
      </button>
    </div>
  {/if}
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
    padding: 4px 16px 48px;
  }
  .body > * {
    max-width: 680px;
    margin-left: auto;
    margin-right: auto;
  }
  .small {
    font-size: 12.5px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .drop {
    padding: 28px 20px 24px;
    text-align: center;
    border-style: dashed;
    border-width: 1.5px;
    transition: border-color 0.2s, background 0.2s;
    animation: page-up 0.3s var(--ease);
  }
  .drop.dragging {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .drop h3,
  .center-card h3 {
    margin: 0 0 8px;
    font-size: 18px;
  }
  .drop p {
    line-height: 1.7;
    margin: 0 0 18px;
  }
  .hero {
    width: 60px;
    height: 60px;
    border-radius: 18px;
    background: var(--accent-soft);
    color: var(--accent);
    display: grid;
    place-items: center;
    margin: 0 auto 14px;
  }
  .hero.ok {
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .btns {
    display: flex;
    gap: 10px;
    justify-content: center;
    flex-wrap: wrap;
  }
  .tips {
    padding: 12px 6px 0;
    line-height: 1.6;
  }
  .tips p {
    margin: 0 0 4px;
  }
  .hist {
    padding: 4px 6px;
  }
  .hrow {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 8px;
    font-size: 14px;
  }
  .hrow + .hrow {
    border-top: 1px solid var(--line);
  }
  .center-card {
    padding: 32px 20px;
    text-align: center;
    animation: page-up 0.3s var(--ease);
  }
  .spinner {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    border: 3px solid var(--paper-3);
    border-top-color: var(--accent);
    margin: 0 auto 16px;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--paper-2);
    overflow: hidden;
    margin-top: 12px;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.2s var(--ease);
  }
  .summary {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .summary b {
    font-size: 16px;
    margin-right: 8px;
  }
  .filters {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin: 14px 0 10px;
  }
  .filter {
    font-size: 13px;
    padding: 5px 12px;
    cursor: pointer;
    border: 1px solid transparent;
  }
  .filter.on {
    background: var(--ink);
    color: var(--paper);
  }
  .bulk {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
    margin-bottom: 10px;
  }
  .items {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .item {
    padding: 12px 14px;
    transition: opacity 0.2s;
    content-visibility: auto;
    contain-intrinsic-size: auto 170px;
  }
  .item.skip {
    opacity: 0.55;
  }
  .ihead {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .date {
    font-size: 15px;
  }
  .ititle {
    font-weight: 650;
    margin-top: 6px;
  }
  .ipreview {
    color: var(--ink-soft);
    font-size: 13.5px;
    margin-top: 4px;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    white-space: pre-line;
  }
  .imeta {
    display: flex;
    gap: 12px;
    margin-top: 6px;
    align-items: center;
  }
  .imeta span {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .src {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
    display: block !important;
  }
  .match {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
    padding: 6px 10px;
    background: var(--paper-2);
    border-radius: 8px;
    color: var(--ink-soft);
    flex-wrap: wrap;
  }
  .dec {
    margin-top: 10px;
  }
  .skipped {
    margin-top: 16px;
  }
  .skipped ul {
    margin: 6px 0 0;
    padding-left: 18px;
    color: var(--ink-soft);
    overflow-wrap: anywhere;
  }
  .footer {
    display: flex;
    gap: 10px;
    padding: 10px 16px calc(10px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line);
    background: var(--paper);
  }
  .footer > * {
    max-width: 680px;
  }
</style>
