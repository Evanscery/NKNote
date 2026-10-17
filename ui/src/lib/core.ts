// Single client for diary-core. Two transports with the same surface:
//  - Tauri (Android / Windows): in-process Rust via IPC
//  - HTTP (dev / browser):      diary-devserver behind Vite's proxy

export type EntrySummary = {
  id: string;
  date: string;
  title: string;
  preview: string;
  cover: string | null;
  images: number;
  words: number;
  mood: string | null;
  updated: number;
  merged: boolean;
  deleted: boolean;
};

export type SyncStatus = {
  configured: boolean;
  kind: "folder" | "webdav" | "gdrive" | null;
  label: string | null;
  running: boolean;
  lastSync: number | null;
  lastError: string | null;
  device: string | null;
  deviceName: string;
  pendingEntries: number;
  pendingBlobs: number;
  peers: { id: string; name: string; seq: number; seen: number }[];
};

export type RemoteConfig =
  | { kind: "webdav"; url: string; username: string; password: string }
  | { kind: "gdrive"; client_id: string; client_secret: string; refresh_token: string; folder: string }
  | { kind: "folder"; path: string };

type Listener = (payload: any) => void;

interface Transport {
  call(method: string, params: unknown): Promise<any>;
  bin(method: string, params: unknown, body?: Uint8Array): Promise<Uint8Array>;
  blobUrl(hash: string): string;
  listen(event: string, cb: Listener): () => void;
  syncRun(): Promise<any>;
  gdriveAuth(clientId: string, clientSecret: string): Promise<string>;
  openUrl(url: string): Promise<void>;
  exportSave(): Promise<string>;
  platform: "android" | "windows" | "desktop" | "web";
}

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function tauriTransport(): Promise<Transport> {
  const { invoke, convertFileSrc } = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  const ua = navigator.userAgent;
  const platform = /Android/i.test(ua) ? "android" : /Windows/i.test(ua) ? "windows" : "desktop";
  return {
    platform,
    call: (method, params) => invoke("core_call", { method, params: params ?? {} }),
    async bin(method, params, body) {
      const out = await invoke<ArrayBuffer>("core_bin", body ?? new Uint8Array(), {
        headers: { "x-method": method, "x-params": encodeURIComponent(JSON.stringify(params ?? {})) },
      });
      return new Uint8Array(out);
    },
    blobUrl: (hash) => convertFileSrc(hash, "diary"),
    listen(event, cb) {
      const un = listen(event, (e) => cb(e.payload));
      return () => {
        un.then((f) => f());
      };
    },
    syncRun: () => invoke("sync_run"),
    gdriveAuth: (clientId, clientSecret) => invoke("gdrive_auth", { clientId, clientSecret }),
    async openUrl(url) {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
    },
    exportSave: () => invoke("export_save"),
  };
}

function httpTransport(): Transport {
  const listeners = new Map<string, Listener[]>();
  let since = 0;
  let polling = false;
  async function poll() {
    if (polling) return;
    polling = true;
    for (;;) {
      try {
        const r = await fetch(`/api/events?since=${since}`);
        const j = await r.json();
        if (since === 0) {
          // First response only establishes the cursor.
          since = j.seq;
          continue;
        }
        since = j.seq;
        for (const e of j.events) for (const cb of listeners.get(e.event) ?? []) cb(e.payload);
      } catch {
        await new Promise((r) => setTimeout(r, 2000));
      }
    }
  }
  async function unwrap(r: Response) {
    const j = await r.json();
    if (!j.ok) throw new Error(j.error);
    return j.data;
  }
  return {
    platform: "web",
    call: (method, params) =>
      fetch("/api/call", { method: "POST", body: JSON.stringify({ method, params: params ?? {} }) }).then(unwrap),
    async bin(method, params, body) {
      const q = `method=${encodeURIComponent(method)}&params=${encodeURIComponent(JSON.stringify(params ?? {}))}`;
      const r = await fetch(`/api/bin?${q}`, { method: "POST", body: (body ?? new Uint8Array()) as BodyInit });
      if (!r.ok) throw new Error(await r.text());
      return new Uint8Array(await r.arrayBuffer());
    },
    blobUrl: (hash) => `/blob/${hash}`,
    listen(event, cb) {
      listeners.set(event, [...(listeners.get(event) ?? []), cb]);
      poll();
      return () => listeners.set(event, (listeners.get(event) ?? []).filter((x) => x !== cb));
    },
    syncRun: () => fetch("/api/sync-run", { method: "POST" }).then((r) => r.json()),
    gdriveAuth: (clientId, clientSecret) =>
      fetch("/api/gdrive-auth", { method: "POST", body: JSON.stringify({ clientId, clientSecret }) }).then(unwrap),
    async openUrl(url) {
      window.open(url, "_blank", "noopener");
    },
    async exportSave() {
      const bytes = await this.bin("export.markdown", {});
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "application/zip" }));
      a.download = `diary-export-${new Date().toISOString().slice(0, 10)}.zip`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
      return a.download;
    },
  };
}

let transport: Transport;

export async function initCore() {
  transport = isTauri ? await tauriTransport() : httpTransport();
}

export const core = {
  get platform() {
    return transport.platform;
  },
  call<T = any>(method: string, params: unknown = {}): Promise<T> {
    return transport.call(method, params);
  },
  bin(method: string, params: unknown = {}, body?: Uint8Array) {
    return transport.bin(method, params, body);
  },
  blobUrl: (hash: string) => transport.blobUrl(hash),
  on: (event: string, cb: Listener) => transport.listen(event, cb),
  syncRun: () => transport.syncRun(),
  gdriveAuth: (id: string, secret: string) => transport.gdriveAuth(id, secret),
  openUrl: (url: string) => transport.openUrl(url),
  exportSave: () => transport.exportSave(),

  listEntries: (deleted = false) => transport.call("entries.list", { deleted }) as Promise<EntrySummary[]>,
  search: (q: string) => transport.call("entries.search", { q }) as Promise<EntrySummary[]>,
  createEntry: (date: string) => transport.call("entries.create", { date }) as Promise<EntrySummary>,
  syncStatus: () => transport.call("sync.status", {}) as Promise<SyncStatus>,
};
