<script lang="ts">
  import { onMount } from "svelte";
  import { core, type RemoteConfig } from "../lib/core";
  import { app } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import PageHead from "./PageHead.svelte";

  type Kind = "webdav" | "gdrive" | "folder";
  type Step = "provider" | "creds" | "vault" | "done";

  let step = $state<Step>("provider");
  let kind = $state<Kind>("webdav");
  let busy = $state(false);
  let error = $state("");

  // WebDAV
  let url = $state("https://dav.jianguoyun.com/dav/Diary/");
  let username = $state("");
  let davPass = $state("");
  // Google Drive (user supplies their own OAuth "Desktop app" client — no shared server)
  let clientId = $state("");
  let clientSecret = $state("");
  let refreshToken = $state("");
  let folder = $state("Diary");
  let authWaiting = $state(false);
  // Folder
  let path = $state("");

  let vaultExists = $state(false);
  let password = $state("");
  let password2 = $state("");
  let useRecovery = $state(false);
  let recovery = $state("");
  let recoveryCode = $state("");
  let copied = $state(false);
  let acknowledged = $state(false);

  onMount(() =>
    core.on("gdrive-auth", (r) => {
      authWaiting = false;
      if (r.ok) {
        refreshToken = r.refreshToken;
        app.notify("Google 账号已授权");
      } else error = r.error;
    }),
  );

  const providers: { k: Kind; name: string; desc: string; icon: string }[] = [
    { k: "webdav", name: "WebDAV", desc: "坚果云、Nextcloud、群晖、InfiniCLOUD 等，推荐", icon: "cloud" },
    { k: "gdrive", name: "Google Drive", desc: "需要你自己的 OAuth 客户端 ID（桌面应用类型）", icon: "cloud" },
    { k: "folder", name: "本地文件夹", desc: "配合 Syncthing、OneDrive、坚果云客户端等同步盘使用", icon: "folder" },
  ];

  function config(): RemoteConfig {
    if (kind === "webdav") return { kind, url: url.trim(), username: username.trim(), password: davPass };
    if (kind === "gdrive")
      return { kind, client_id: clientId.trim(), client_secret: clientSecret.trim(), refresh_token: refreshToken, folder: folder.trim() || "Diary" };
    return { kind, path: path.trim() };
  }

  async function authorize() {
    error = "";
    try {
      const u = await core.gdriveAuth(clientId.trim(), clientSecret.trim());
      authWaiting = true;
      await core.openUrl(u);
    } catch (e) {
      error = String(e);
    }
  }

  async function test() {
    error = "";
    busy = true;
    try {
      const r = await core.call<{ ok: boolean; vaultExists: boolean }>("sync.test", { config: config() });
      vaultExists = r.vaultExists;
      step = "vault";
    } catch (e) {
      error = "连接失败：" + e;
    } finally {
      busy = false;
    }
  }

  const pwOk = $derived(
    vaultExists && !useRecovery ? password.length > 0 : password.length >= 8 && password === password2,
  );

  async function connect() {
    error = "";
    busy = true;
    try {
      const r = await core.call<{ created: boolean; recoveryCode: string | null }>("sync.connect", {
        config: config(),
        password,
        recovery: useRecovery ? recovery.trim() : null,
      });
      password = password2 = "";
      await app.refreshSync();
      core.call("sync.now").catch(() => {});
      if (r.created && r.recoveryCode) {
        recoveryCode = r.recoveryCode;
        step = "done";
      } else {
        app.notify("已连接，正在同步");
        app.back();
      }
    } catch (e) {
      error = String(e).replace(/^Error: /, "");
    } finally {
      busy = false;
    }
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(recoveryCode);
      copied = true;
    } catch {
      app.notify("复制失败，请手动抄写", "error");
    }
  }

  const credsOk = $derived(
    kind === "webdav" ? /^https?:\/\//.test(url.trim()) : kind === "gdrive" ? !!refreshToken : path.trim().length > 0,
  );
</script>

<div class="page-wrap">
  <PageHead title="设置同步" />
  <div class="scroll body">
    {#if step === "provider"}
      <p class="lead muted">选择存放加密日记的位置。数据只在你的设备上解密，存储方只能看到一堆随机文件。</p>
      <div class="providers">
        {#each providers as p}
          <button class="card provider" class:on={kind === p.k} onclick={() => ((kind = p.k), (step = "creds"))}>
            <div class="pic"><Icon name={p.icon} size={22} /></div>
            <div class="grow">
              <b>{p.name}</b>
              <div class="faint small">{p.desc}</div>
            </div>
            <Icon name="right" size={18} />
          </button>
        {/each}
      </div>
    {:else if step === "creds"}
      <div class="card form">
        {#if kind === "webdav"}
          <label class="field">
            <span>服务器地址</span>
            <input class="input" bind:value={url} inputmode="url" autocapitalize="off" spellcheck="false" />
            <small>坚果云：在网页版「账户信息 → 安全选项」添加应用后得到应用密码；地址末尾的文件夹会自动创建。</small>
          </label>
          <label class="field">
            <span>用户名</span>
            <input class="input" bind:value={username} autocapitalize="off" autocomplete="username" spellcheck="false" />
          </label>
          <label class="field">
            <span>密码 / 应用密码</span>
            <input class="input" type="password" bind:value={davPass} autocomplete="current-password" />
          </label>
        {:else if kind === "gdrive"}
          <p class="small muted">
            为了不经过任何第三方服务器，需要你在 Google Cloud Console 创建一个「桌面应用」类型的 OAuth 客户端，并启用 Drive API。日记只写入一个你命名的文件夹。
          </p>
          <label class="field"><span>Client ID</span><input class="input" bind:value={clientId} autocapitalize="off" spellcheck="false" /></label>
          <label class="field"><span>Client Secret</span><input class="input" bind:value={clientSecret} autocapitalize="off" spellcheck="false" /></label>
          <label class="field"><span>网盘文件夹名</span><input class="input" bind:value={folder} /></label>
          {#if refreshToken}
            <div class="okline"><Icon name="check" size={18} />已授权</div>
          {:else}
            <button class="btn block" onclick={authorize} disabled={!clientId.trim() || authWaiting}>
              {authWaiting ? "等待浏览器中完成授权…" : "登录 Google 并授权"}
            </button>
          {/if}
        {:else}
          <label class="field">
            <span>文件夹路径</span>
            <input class="input" bind:value={path} placeholder={core.platform === "windows" ? "D:\\Sync\\Diary" : "/home/me/Sync/Diary"} spellcheck="false" />
            <small>把这个文件夹交给 Syncthing / OneDrive / Dropbox 等客户端同步即可。</small>
          </label>
        {/if}
        {#if error}<div class="err">{error}</div>{/if}
        <div class="row">
          <button class="btn ghost" onclick={() => ((step = "provider"), (error = ""))}>上一步</button>
          <span class="grow"></span>
          <button class="btn primary" onclick={test} disabled={!credsOk || busy}>{busy ? "正在连接…" : "连接"}</button>
        </div>
      </div>
    {:else if step === "vault"}
      <div class="card form">
        {#if vaultExists && !useRecovery}
          <div class="hero"><Icon name="lock" size={26} /></div>
          <h3>加入已有的日记库</h3>
          <p class="small muted">这里已经有其他设备创建的加密日记库。输入当初设置的同步密码。本机现有日记会和云端合并，不会丢失。</p>
          <label class="field">
            <span>同步密码</span>
            <input class="input" type="password" bind:value={password} autocomplete="current-password" onkeydown={(e) => e.key === "Enter" && pwOk && connect()} />
          </label>
          <button class="btn ghost small" onclick={() => (useRecovery = true)}>忘记密码？用恢复码</button>
        {:else if vaultExists}
          <div class="hero"><Icon name="key" size={26} /></div>
          <h3>用恢复码重设密码</h3>
          <label class="field">
            <span>恢复码</span>
            <input class="input mono" bind:value={recovery} placeholder="XXXX-XXXX-…" autocapitalize="characters" spellcheck="false" />
          </label>
          <label class="field"><span>新的同步密码（至少 8 位）</span><input class="input" type="password" bind:value={password} autocomplete="new-password" /></label>
          <label class="field"><span>再输一次</span><input class="input" type="password" bind:value={password2} autocomplete="new-password" /></label>
          <button class="btn ghost small" onclick={() => (useRecovery = false)}>我想起密码了</button>
        {:else}
          <div class="hero"><Icon name="lock" size={26} /></div>
          <h3>创建加密日记库</h3>
          <p class="small muted">设置一个同步密码，其他设备加入时需要它。密码不会离开你的设备，我们也无法帮你找回——下一步会给你一份恢复码。</p>
          <label class="field"><span>同步密码（至少 8 位）</span><input class="input" type="password" bind:value={password} autocomplete="new-password" /></label>
          <label class="field">
            <span>再输一次</span>
            <input class="input" type="password" bind:value={password2} autocomplete="new-password" onkeydown={(e) => e.key === "Enter" && pwOk && connect()} />
            {#if password2 && password !== password2}<small class="bad">两次输入不一致</small>{/if}
          </label>
        {/if}
        {#if error}<div class="err">{error}</div>{/if}
        <div class="row">
          <button class="btn ghost" onclick={() => ((step = "creds"), (error = ""))}>上一步</button>
          <span class="grow"></span>
          <button class="btn primary" onclick={connect} disabled={!pwOk || busy}>
            {busy ? "正在处理…" : vaultExists ? "加入并同步" : "创建并同步"}
          </button>
        </div>
        {#if busy}<p class="faint small center">正在派生密钥（为了抗暴力破解，会花几秒钟）</p>{/if}
      </div>
    {:else}
      <div class="card form">
        <div class="hero ok"><Icon name="check" size={26} /></div>
        <h3>同步已开启</h3>
        <p class="small muted">这是你的恢复码。忘记同步密码时，只有它能解开云端的日记。请抄在纸上或存进密码管理器。</p>
        <div class="code mono">{recoveryCode}</div>
        <button class="btn block" onclick={copy}><Icon name={copied ? "check" : "key"} size={18} />{copied ? "已复制" : "复制恢复码"}</button>
        <label class="ack"><input type="checkbox" bind:checked={acknowledged} /> 我已妥善保存恢复码</label>
        <button class="btn primary block" disabled={!acknowledged} onclick={() => app.back()}>完成</button>
      </div>
    {/if}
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
    padding: 4px 16px 48px;
  }
  .body > * {
    max-width: 560px;
    margin-left: auto;
    margin-right: auto;
  }
  .lead {
    font-size: 14px;
    margin: 4px auto 16px;
    padding: 0 4px;
  }
  .providers {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .provider {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 16px;
    text-align: left;
    transition: transform 0.14s var(--ease), box-shadow 0.2s;
  }
  .provider:hover {
    box-shadow: var(--shadow);
  }
  .provider:active {
    transform: scale(0.985);
  }
  .pic {
    width: 44px;
    height: 44px;
    border-radius: 13px;
    background: var(--accent-soft);
    color: var(--accent);
    display: grid;
    place-items: center;
    flex: none;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .small {
    font-size: 12.5px;
  }
  .form {
    padding: 20px 18px 16px;
    animation: page-up 0.28s var(--ease);
  }
  .form h3 {
    text-align: center;
    margin: 0 0 6px;
    font-size: 18px;
  }
  .form > p {
    margin: 0 0 16px;
    line-height: 1.6;
  }
  .hero {
    width: 56px;
    height: 56px;
    border-radius: 18px;
    background: var(--accent-soft);
    color: var(--accent);
    display: grid;
    place-items: center;
    margin: 0 auto 12px;
  }
  .hero.ok {
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
  }
  .err {
    background: var(--danger-soft);
    color: var(--danger);
    border-radius: 10px;
    padding: 9px 12px;
    font-size: 13px;
    margin-bottom: 10px;
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--danger) !important;
  }
  .okline {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--ok);
    font-weight: 600;
    margin-bottom: 10px;
  }
  .mono {
    font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
  }
  .code {
    font-size: 17px;
    letter-spacing: 0.04em;
    text-align: center;
    background: var(--paper-2);
    border: 1px dashed var(--line);
    border-radius: 12px;
    padding: 16px 10px;
    margin-bottom: 12px;
    word-break: break-all;
    user-select: all;
  }
  .ack {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    margin: 14px 0;
  }
  .ack input {
    accent-color: var(--accent);
    width: 18px;
    height: 18px;
  }
  .center {
    text-align: center;
    margin: 10px 0 0;
  }
</style>
