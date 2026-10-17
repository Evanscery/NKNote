<script lang="ts">
  import { onMount } from "svelte";
  import type { Editor } from "@tiptap/core";
  import type { LoroMap, LoroText } from "loro-crdt";
  import { core } from "../lib/core";
  import { app, onDocChanged } from "../lib/state.svelte";
  import { DocSession, createEditor, insertImages, undo, redo } from "../lib/editor";
  import { prettyDate, weekday, MOODS, moodEmoji } from "../lib/format";
  import Icon from "./Icon.svelte";

  let { id }: { id: string } = $props();

  // The view is {#key}ed on id, so capturing the initial value is intended — and required:
  // during teardown the prop already reads the parent's new value (null).
  // svelte-ignore state_referenced_locally
  const entryId = id;
  const session = new DocSession(entryId);
  let host: HTMLDivElement | undefined = $state();
  let titleEl: HTMLTextAreaElement | undefined = $state();
  let fileEl: HTMLInputElement | undefined = $state();
  let editor: Editor | null = null;
  let ready = $state(false);
  let failed = $state("");
  let saving = $state(false);
  let tick = $state(0); // bumps on every editor transaction so toolbar state re-derives
  let title = $state("");
  let date = $state("");
  let mood = $state<string | null>(null);
  let moodOpen = $state(false);
  let composing = false;

  let meta: LoroMap;
  let titleText: LoroText;

  const summary = $derived(app.byId(entryId));

  function readMeta() {
    date = (meta.get("date") as string) ?? "";
    mood = (meta.get("mood") as string) || null;
    const t = titleText.toString();
    if (t !== title && document.activeElement !== titleEl) title = t;
  }

  /** Minimal diff so concurrent title edits on two devices merge instead of overwrite. */
  function applyTitle(next: string) {
    const cur = titleText.toString();
    if (cur === next) return;
    let s = 0;
    while (s < cur.length && s < next.length && cur[s] === next[s]) s++;
    let e = 0;
    while (e < cur.length - s && e < next.length - s && cur[cur.length - 1 - e] === next[next.length - 1 - e]) e++;
    const del = cur.length - s - e;
    if (del > 0) titleText.delete(s, del);
    const ins = next.slice(s, next.length - e);
    if (ins) titleText.insert(s, ins);
    session.doc.commit();
  }

  function onTitleInput(e: Event) {
    autosize();
    if (composing || (e as InputEvent).isComposing) return;
    applyTitle(title.replace(/\n/g, " "));
  }
  function onTitleKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      editor?.commands.focus("start");
    }
  }
  function autosize() {
    if (!titleEl) return;
    titleEl.style.height = "auto";
    titleEl.style.height = titleEl.scrollHeight + "px";
  }

  function setDate(v: string) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(v) || v === date) return;
    meta.set("date", v);
    session.doc.commit();
    date = v;
  }
  function setMood(k: string | null) {
    if (k) meta.set("mood", k);
    else meta.delete("mood");
    session.doc.commit();
    mood = k;
    moodOpen = false;
  }

  async function remove() {
    const ok = await app.ask({ title: "删除这篇日记？", text: "会移到回收站，可以恢复。", ok: "删除", danger: true });
    if (!ok) return;
    await session.flush();
    await core.call("entries.delete", { id: entryId });
    app.notify("已移到回收站");
    if (app.wide) app.openId = null;
    else app.back();
  }

  async function ackMerged() {
    await core.call("entries.ackMerged", { id: entryId });
    app.refreshOne(entryId);
  }

  async function pickImages() {
    const files = fileEl?.files;
    if (!files?.length || !editor) return;
    const list = [...files];
    fileEl!.value = "";
    app.notify(list.length > 1 ? `正在处理 ${list.length} 张图片…` : "正在处理图片…");
    try {
      await insertImages(editor, list);
    } catch (e) {
      app.notify("图片添加失败：" + e, "error");
    }
  }

  onMount(() => {
    let dead = false;
    let offMeta: (() => void) | undefined;
    session.onSaved = (p) => (saving = p);
    session
      .load()
      .then(() => {
        if (dead) return;
        meta = session.doc.getMap("meta");
        titleText = session.doc.getText("title");
        title = titleText.toString();
        readMeta();
        offMeta = session.doc.subscribe(() => readMeta());
        editor = createEditor(host!, session, () => tick++);
        ready = true;
        queueMicrotask(autosize);
        // Fresh entry → straight into writing.
        if (!title && isBlank()) editor.commands.focus("end");
      })
      .catch((e) => (failed = String(e?.message ?? e)));

    const offDoc = onDocChanged((changed) => {
      if (changed === entryId && ready) session.pull().catch(() => {});
    });
    const vis = () => {
      if (document.visibilityState === "hidden") session.flush();
    };
    document.addEventListener("visibilitychange", vis);
    window.addEventListener("pagehide", vis);

    return () => {
      dead = true;
      offDoc();
      offMeta?.();
      document.removeEventListener("visibilitychange", vis);
      window.removeEventListener("pagehide", vis);
      const empty = ready && !titleText.toString().trim() && isBlank();
      editor?.destroy();
      session.close().then(() => {
        // Don't leave blank entries behind when someone opens "new" and backs out.
        if (empty) core.call("entries.delete", { id: entryId }).catch(() => {});
      });
    };
  });

  function isBlank() {
    if (!editor) return false;
    const doc = editor.state.doc;
    let media = false;
    doc.descendants((n) => {
      if (n.type.name === "image") media = true;
      return !media;
    });
    return !media && !doc.textContent.trim();
  }

  const is = (name: string, attrs?: Record<string, unknown>) => {
    tick;
    return editor?.isActive(name, attrs) ?? false;
  };
  const run = (f: (c: any) => any) => () => {
    if (editor) f(editor.chain().focus()).run();
  };
  const tools = [
    { icon: "bold", label: "粗体", act: run((c) => c.toggleBold()), on: () => is("bold") },
    { icon: "italic", label: "斜体", act: run((c) => c.toggleItalic()), on: () => is("italic") },
    { icon: "underline", label: "下划线", act: run((c) => c.toggleUnderline()), on: () => is("underline") },
    { icon: "strike", label: "删除线", act: run((c) => c.toggleStrike()), on: () => is("strike") },
    null,
    { icon: "h1", label: "标题", act: run((c) => c.toggleHeading({ level: 2 })), on: () => is("heading", { level: 2 }) },
    { icon: "h2", label: "小标题", act: run((c) => c.toggleHeading({ level: 3 })), on: () => is("heading", { level: 3 }) },
    { icon: "quote", label: "引用", act: run((c) => c.toggleBlockquote()), on: () => is("blockquote") },
    null,
    { icon: "bullets", label: "列表", act: run((c) => c.toggleBulletList()), on: () => is("bulletList") },
    { icon: "ordered", label: "编号列表", act: run((c) => c.toggleOrderedList()), on: () => is("orderedList") },
    { icon: "tasks", label: "待办", act: run((c) => c.toggleTaskList()), on: () => is("taskList") },
  ];
  const doUndo = () => editor && undo(editor.state, editor.view.dispatch);
  const doRedo = () => editor && redo(editor.state, editor.view.dispatch);
</script>

<div class="view" class:wide={app.wide}>
  <header class="bar">
    {#if !app.wide}
      <button class="icon-btn" aria-label="返回" onclick={() => app.back()}><Icon name="back" size={22} /></button>
    {/if}
    <label class="date">
      <span class="d">{date ? prettyDate(date) : "…"}</span>
      {#if date}<span class="w faint">{weekday(date)}</span>{/if}
      <input type="date" value={date} onchange={(e) => setDate(e.currentTarget.value)} aria-label="修改日期" />
    </label>
    <span class="status faint">{saving ? "保存中…" : ready ? "已保存" : ""}</span>
    <div class="mood-wrap">
      <button class="icon-btn" class:on={!!mood} aria-label="心情" onclick={() => (moodOpen = !moodOpen)}>
        {#if mood}<span class="emoji">{moodEmoji(mood)}</span>{:else}<Icon name="smile" />{/if}
      </button>
      {#if moodOpen}
        <div class="scrim" role="presentation" onclick={() => (moodOpen = false)}></div>
        <div class="moods card">
          {#each MOODS as m}
            <button class:on={mood === m.key} onclick={() => setMood(mood === m.key ? null : m.key)} title={m.label}>
              <span class="emoji">{m.emoji}</span><small>{m.label}</small>
            </button>
          {/each}
        </div>
      {/if}
    </div>
    <button class="icon-btn" aria-label="删除" onclick={remove}><Icon name="trash" /></button>
  </header>

  {#if app.wide}
    {@render toolbar()}
  {/if}

  <div class="scroll page">
    {#if summary?.merged}
      <div class="merged">
        <Icon name="merge" size={18} />
        <span>这篇日记在多台设备上同时被修改过，已自动合并，请看一眼内容是否符合预期。</span>
        <button class="btn small" onclick={ackMerged}>知道了</button>
      </div>
    {/if}
    {#if failed}
      <p class="fail">打不开这篇日记：{failed}</p>
    {/if}
    <textarea
      bind:this={titleEl}
      bind:value={title}
      class="title"
      rows="1"
      placeholder="标题"
      oninput={onTitleInput}
      oncompositionstart={() => (composing = true)}
      oncompositionend={() => {
        composing = false;
        applyTitle(title.replace(/\n/g, " "));
      }}
      onblur={() => applyTitle(title.replace(/\n/g, " "))}
      onkeydown={onTitleKey}
    ></textarea>
    <div class="host" bind:this={host} class:ready></div>
  </div>

  {#if !app.wide}
    {@render toolbar()}
  {/if}
  <input bind:this={fileEl} type="file" accept="image/*" multiple hidden onchange={pickImages} />
</div>

{#snippet toolbar()}
  <div class="toolbar" role="toolbar" aria-label="格式">
    <div class="tools">
      <button class="icon-btn" aria-label="撤销" onmousedown={(e) => e.preventDefault()} onclick={doUndo}><Icon name="undo" /></button>
      <button class="icon-btn" aria-label="重做" onmousedown={(e) => e.preventDefault()} onclick={doRedo}><Icon name="redo" /></button>
      <span class="sep"></span>
      <button class="icon-btn img" aria-label="插入图片" onclick={() => fileEl?.click()}><Icon name="image" /></button>
      <span class="sep"></span>
      {#each tools as t}
        {#if t}
          <button
            class="icon-btn"
            class:on={t.on()}
            aria-label={t.label}
            title={t.label}
            onmousedown={(e) => e.preventDefault()}
            onclick={t.act}><Icon name={t.icon} /></button
          >
        {:else}
          <span class="sep"></span>
        {/if}
      {/each}
    </div>
  </div>
{/snippet}

<style>
  .view {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    animation: page-in 0.28s var(--ease);
  }
  .view.wide {
    animation: fade-in 0.22s var(--ease);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 10px 10px 6px;
    min-height: 58px;
  }
  .wide .bar {
    padding: 12px 24px 6px;
  }
  .date {
    position: relative;
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 10px;
    cursor: pointer;
    transition: background 0.16s var(--ease);
  }
  .date:hover {
    background: var(--paper-2);
  }
  .date .d {
    font-weight: 700;
    font-size: 16.5px;
  }
  .date .w {
    font-size: 13px;
  }
  .date input {
    position: absolute;
    inset: 0;
    opacity: 0;
    width: 100%;
    cursor: pointer;
  }
  .status {
    flex: 1;
    font-size: 12px;
    padding-left: 4px;
  }
  .emoji {
    font-size: 19px;
    line-height: 1;
  }
  .mood-wrap {
    position: relative;
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 30;
  }
  .moods {
    position: absolute;
    right: 0;
    top: 44px;
    z-index: 31;
    display: grid;
    grid-template-columns: repeat(3, 64px);
    gap: 4px;
    padding: 8px;
    box-shadow: var(--shadow-lg);
    animation: pop 0.22s var(--spring);
    transform-origin: top right;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.92);
    }
  }
  .moods button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 8px 0 6px;
    border-radius: 10px;
  }
  .moods button:hover {
    background: var(--paper-2);
  }
  .moods button.on {
    background: var(--accent-soft);
  }
  .moods small {
    font-size: 11px;
    color: var(--ink-soft);
  }
  .page {
    flex: 1;
    min-height: 0;
    padding: 4px 22px 40vh;
  }
  .wide .page {
    padding: 8px 48px 40vh;
  }
  .page > * {
    max-width: 720px;
    margin-left: auto;
    margin-right: auto;
  }
  .title {
    display: block;
    width: 100%;
    border: 0;
    background: none;
    outline: none;
    resize: none;
    overflow: hidden;
    font-family: var(--body-font);
    font-size: calc(var(--body-size) * 1.45);
    font-weight: 700;
    line-height: 1.35;
    padding: 6px 0 10px;
    color: var(--ink);
  }
  .title::placeholder {
    color: var(--ink-faint);
  }
  .host {
    opacity: 0;
    transition: opacity 0.25s var(--ease);
  }
  .host.ready {
    opacity: 1;
  }
  .merged {
    display: flex;
    gap: 10px;
    align-items: center;
    background: var(--warn-soft);
    color: var(--warn);
    border-radius: 12px;
    padding: 10px 12px;
    font-size: 13.5px;
    margin-bottom: 10px;
    animation: page-up 0.3s var(--ease);
  }
  .merged span {
    flex: 1;
    color: var(--ink);
  }
  .fail {
    color: var(--danger);
  }
  .toolbar {
    border-top: 1px solid var(--line);
    background: color-mix(in srgb, var(--paper) 92%, transparent);
    backdrop-filter: blur(12px);
    padding: 4px 6px calc(4px + env(safe-area-inset-bottom));
  }
  .wide .toolbar {
    border-top: 0;
    border-bottom: 1px solid var(--line);
    padding: 2px 40px 6px;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 2px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .wide .tools {
    max-width: 760px;
    margin: 0 auto;
  }
  .tools::-webkit-scrollbar {
    display: none;
  }
  .sep {
    width: 1px;
    height: 20px;
    background: var(--line);
    margin: 0 4px;
    flex: none;
  }
  .img {
    color: var(--accent);
  }
</style>
