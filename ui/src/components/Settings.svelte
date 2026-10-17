<script lang="ts">
  import { onMount } from "svelte";
  import { core } from "../lib/core";
  import { app, type Theme } from "../lib/state.svelte";
  import { ago } from "../lib/format";
  import Icon from "./Icon.svelte";
  import PageHead from "./PageHead.svelte";

  let info = $state<{ version: string; deviceName: string; dataDir: string } | null>(null);
  let deviceName = $state("");
  let exporting = $state(false);
  let pinForm = $state(false);
  let pin1 = $state("");
  let pin2 = $state("");
  const pinOk = $derived(/^\d{4,8}$/.test(pin1) && pin1 === pin2);

  async function savePin() {
    await app.setPin(pin1);
    pinForm = false;
    pin1 = pin2 = "";
    app.notify("应用锁已开启");
  }
  async function clearPin() {
    const ok = await app.ask({ title: "关闭应用锁？", ok: "关闭" });
    if (!ok) return;
    await app.setPin(null);
    app.notify("应用锁已关闭");
  }

  onMount(async () => {
    app.refreshSync();
    info = await core.call("app.info");
    deviceName = info!.deviceName;
  });

  const s = $derived(app.sync);
  const kindLabel: Record<string, string> = { webdav: "WebDAV", gdrive: "Google Drive", folder: "文件夹" };

  async function saveName() {
    const n = deviceName.trim();
    if (!n || n === info?.deviceName) return;
    await core.call("sync.setDeviceName", { name: n });
    info = { ...info!, deviceName: n };
    app.notify("设备名已保存");
  }

  async function syncNow() {
    try {
      await core.syncRun();
    } catch (e) {
      app.notify(String(e), "error");
    }
    await app.refreshSync();
    if (app.sync?.lastError) app.notify("同步失败：" + app.sync.lastError, "error");
    else app.notify("同步完成");
  }

  async function disconnect() {
    const ok = await app.ask({
      title: "断开同步？",
      text: "本机日记保留不动；云端数据也不会删除，之后可以用同一密码重新连接。",
      ok: "断开",
      danger: true,
    });
    if (!ok) return;
    await core.call("sync.disconnect");
    app.refreshSync();
    app.notify("已断开同步");
  }

  async function exportAll() {
    exporting = true;
    try {
      const where = await core.exportSave();
      app.notify("已导出：" + where);
    } catch (e) {
      app.notify("导出失败：" + e, "error");
    } finally {
      exporting = false;
    }
  }

  const themes: { k: Theme; l: string }[] = [
    { k: "system", l: "跟随系统" },
    { k: "light", l: "浅色" },
    { k: "dark", l: "深色" },
  ];
</script>

<div class="page-wrap">
  <PageHead title="设置" />
  <div class="scroll body">
    <div class="section-title">同步</div>
    <div class="card group">
      {#if s?.configured}
        <div class="row">
          <div class="ic ok"><Icon name="cloud" /></div>
          <div class="grow">
            <b>{kindLabel[s.kind ?? ""] ?? s.kind}</b>
            <div class="sub faint">{s.label}</div>
          </div>
          <button class="btn small" onclick={syncNow} disabled={s.running}>
            {#if s.running}同步中…{:else}<Icon name="refresh" size={16} />立即同步{/if}
          </button>
        </div>
        <div class="kv">
          <span>上次同步</span><b>{ago(s.lastSync)}</b>
          <span>待上传</span><b>{s.pendingEntries} 篇 · {s.pendingBlobs} 张图片</b>
        </div>
        {#if s.lastError}
          <div class="err"><Icon name="alert" size={16} /><span>{s.lastError}</span></div>
        {/if}
        {#if s.peers.length}
          <div class="peers">
            <div class="faint small">其他设备</div>
            {#each s.peers as p}
              <div class="peer"><Icon name="devices" size={16} /><span>{p.name || p.id}</span><span class="faint">{ago(p.seen)}</span></div>
            {/each}
          </div>
        {/if}
        <div class="row end">
          <button class="btn ghost small danger-text" onclick={disconnect}>断开</button>
        </div>
      {:else}
        <div class="row">
          <div class="ic"><Icon name="cloudoff" /></div>
          <div class="grow">
            <b>未开启同步</b>
            <div class="sub faint">通过你自己的网盘在多台设备间同步，全程端到端加密，没有我们的服务器。</div>
          </div>
        </div>
        <button class="btn primary block" onclick={() => app.openPage("sync")}>设置同步</button>
      {/if}
      <label class="field name">
        <span>本机名称</span>
        <input class="input" bind:value={deviceName} onblur={saveName} onkeydown={(e) => e.key === "Enter" && saveName()} />
      </label>
    </div>

    <div class="section-title">外观</div>
    <div class="card group">
      <div class="row">
        <span class="grow">主题</span>
        <div class="seg">
          {#each themes as t}
            <button class:on={app.theme === t.k} onclick={() => app.setPref("theme", t.k)}>{t.l}</button>
          {/each}
        </div>
      </div>
      <div class="row">
        <span class="grow">正文字体</span>
        <div class="seg">
          <button class:on={!app.serif} onclick={() => app.setPref("serif", false)}>黑体</button>
          <button class:on={app.serif} onclick={() => app.setPref("serif", true)} style="font-family:var(--font-serif)">宋体</button>
        </div>
      </div>
      <div class="row">
        <span class="grow">字号 <span class="faint">{app.fontSize}</span></span>
        <input
          type="range"
          min="14"
          max="22"
          step="1"
          value={app.fontSize}
          oninput={(e) => app.setPref("fontSize", Number(e.currentTarget.value))}
        />
      </div>
      <p class="sample" style="font-family:var(--body-font);font-size:var(--body-size)">今天天气很好，适合写点什么。</p>
    </div>

    <div class="section-title">隐私</div>
    <div class="card group">
      <div class="row">
        <div class="ic" class:ok={!!app.lock}><Icon name="lock" /></div>
        <div class="grow">
          <b>应用锁</b>
          <div class="sub faint">{app.lock ? "已开启：打开 App 或离开超过 1 分钟后需要输入 PIN" : "打开 App 时需要输入 PIN"}</div>
        </div>
        {#if app.lock}
          <button class="btn small" onclick={clearPin}>关闭</button>
        {:else if !pinForm}
          <button class="btn small" onclick={() => (pinForm = true)}>设置 PIN</button>
        {/if}
      </div>
      {#if pinForm && !app.lock}
        <div class="pinform">
          <input class="input" type="password" inputmode="numeric" maxlength="8" placeholder="4–8 位数字" bind:value={pin1} />
          <input class="input" type="password" inputmode="numeric" maxlength="8" placeholder="再输一次" bind:value={pin2} />
          <div class="row end">
            <button class="btn ghost small" onclick={() => ((pinForm = false), (pin1 = pin2 = ""))}>取消</button>
            <button class="btn primary small" disabled={!pinOk} onclick={savePin}>开启</button>
          </div>
        </div>
      {/if}
    </div>

    <div class="section-title">数据</div>
    <div class="card group links">
      <button class="link" onclick={() => app.openPage("import")}>
        <Icon name="upload" /><span class="grow">导入旧日记</span><small class="faint">txt / zip / md / 图片</small><Icon name="right" size={16} />
      </button>
      <button class="link" onclick={exportAll} disabled={exporting}>
        <Icon name="download" /><span class="grow">{exporting ? "正在导出…" : "导出全部为 Markdown"}</span><Icon name="right" size={16} />
      </button>
      <button class="link" onclick={() => app.openPage("trash")}>
        <Icon name="trash" /><span class="grow">回收站</span><Icon name="right" size={16} />
      </button>
    </div>

    <div class="section-title">关于</div>
    <div class="card group about">
      <div class="kv">
        <span>版本</span><b>{info?.version ?? ""}</b>
        <span>数据位置</span><b class="mono">{info?.dataDir ?? ""}</b>
      </div>
      <p class="faint small">
        日记以 CRDT 文档保存在本机，多设备同时编辑会自动合并。同步内容使用 XChaCha20-Poly1305 加密后才写入网盘，网盘方看不到任何正文、标题或图片。
      </p>
    </div>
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
  }
  .body > * {
    max-width: 640px;
    margin-left: auto;
    margin-right: auto;
  }
  .group {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .row.end {
    justify-content: flex-end;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .sub {
    font-size: 12.5px;
    overflow-wrap: anywhere;
  }
  .ic {
    width: 40px;
    height: 40px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    background: var(--paper-2);
    color: var(--ink-faint);
    flex: none;
  }
  .ic.ok {
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .kv {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 16px;
    font-size: 13.5px;
  }
  .kv span {
    color: var(--ink-soft);
  }
  .kv b {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }
  .err {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    background: var(--danger-soft);
    color: var(--danger);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .err :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .peers {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .peer {
    display: flex;
    gap: 8px;
    align-items: center;
    font-size: 13.5px;
  }
  .peer span:first-of-type {
    flex: 1;
  }
  .small {
    font-size: 12.5px;
  }
  .danger-text {
    color: var(--danger);
  }
  .name {
    margin: 4px 0 0;
  }
  input[type="range"] {
    accent-color: var(--accent);
    width: 160px;
  }
  .sample {
    margin: 0;
    padding: 10px 12px;
    background: var(--paper-2);
    border-radius: 10px;
    line-height: 1.8;
  }
  .links {
    padding: 4px;
    gap: 0;
  }
  .link {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 13px 12px;
    border-radius: 10px;
    text-align: left;
    color: var(--ink);
  }
  .link:hover {
    background: var(--paper-2);
  }
  .link :global(svg:first-child) {
    color: var(--ink-soft);
  }
  .link small {
    font-size: 12px;
  }
  .pinform {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .about p {
    margin: 0;
    line-height: 1.6;
  }
</style>
