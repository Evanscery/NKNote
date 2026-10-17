import { core, type EntrySummary, type SyncStatus } from "./core";
import { localDate } from "./format";

export type Page = "settings" | "import" | "trash" | "sync";
export type Theme = "system" | "light" | "dark";

export type Dialog = {
  title: string;
  text?: string;
  ok?: string;
  cancel?: string;
  danger?: boolean;
  resolve: (ok: boolean) => void;
};

class AppState {
  entries = $state<EntrySummary[]>([]);
  loaded = $state(false);
  openId = $state<string | null>(null);
  page = $state<Page | null>(null);
  home = $state<"timeline" | "calendar">("timeline");
  query = $state("");
  results = $state<EntrySummary[] | null>(null);
  sync = $state<SyncStatus | null>(null);
  toast = $state<{ text: string; kind: "info" | "error"; id: number } | null>(null);
  theme = $state<Theme>("system");
  serif = $state(false);
  fontSize = $state(17);
  wide = $state(false);
  calMonth = $state(localDate().slice(0, 7));
  dialog = $state<Dialog | null>(null);
  /** PIN lock: a salted SHA-256 of the PIN. It keeps casual eyes out; it does not encrypt local data. */
  lock = $state<{ salt: string; hash: string; len?: number } | null>(null);
  locked = $state(false);

  byId(id: string | null) {
    return id ? this.entries.find((e) => e.id === id) : undefined;
  }

  async refresh() {
    this.entries = await core.listEntries();
    this.loaded = true;
    if (this.query) await this.runSearch(this.query);
  }

  upsert(e: EntrySummary) {
    const i = this.entries.findIndex((x) => x.id === e.id);
    if (e.deleted) {
      if (i >= 0) this.entries.splice(i, 1);
      return;
    }
    if (i >= 0) this.entries[i] = e;
    else {
      this.entries.push(e);
    }
    this.entries.sort((a, b) => (a.date === b.date ? 0 : a.date < b.date ? 1 : -1));
  }

  async runSearch(q: string) {
    this.query = q;
    if (!q.trim()) {
      this.results = null;
      return;
    }
    try {
      this.results = await core.search(q.trim());
    } catch {
      this.results = [];
    }
  }

  /** Re-reads one summary after the core changed it behind our back. */
  async refreshOne(id: string) {
    try {
      const e = await core.call<EntrySummary | null>("entries.get", { id });
      if (e) this.upsert(e);
      else this.entries = this.entries.filter((x) => x.id !== id);
    } catch {}
  }

  async refreshSync() {
    try {
      this.sync = await core.syncStatus();
    } catch {}
  }

  notify(text: string, kind: "info" | "error" = "info") {
    const id = Date.now();
    this.toast = { text, kind, id };
    setTimeout(() => {
      if (this.toast?.id === id) this.toast = null;
    }, kind === "error" ? 5200 : 2600);
  }

  /** In-app confirm dialog (window.confirm is unreliable inside Android WebViews). */
  ask(d: Omit<Dialog, "resolve">): Promise<boolean> {
    return new Promise((resolve) => {
      this.dialog = {
        ...d,
        resolve: (ok) => {
          this.dialog = null;
          resolve(ok);
        },
      };
    });
  }

  async newEntry(date = localDate()) {
    const e = await core.createEntry(date);
    this.upsert(e);
    this.open(e.id);
    return e;
  }

  // Navigation is mirrored into history so Android's back button and browser back work.
  open(id: string) {
    navigate(() => {
      this.openId = id;
      this.page = null;
    });
    history.pushState({ entry: id }, "");
  }
  openPage(p: Page) {
    navigate(() => {
      this.page = p;
      if (!this.wide) this.openId = null;
    });
    history.pushState({ page: p }, "");
  }
  back() {
    history.back();
  }

  applyAppearance() {
    const root = document.documentElement;
    if (this.theme === "system") root.removeAttribute("data-theme");
    else root.dataset.theme = this.theme;
    root.style.setProperty("--body-font", this.serif ? "var(--font-serif)" : "var(--font)");
    root.style.setProperty("--body-size", `${this.fontSize}px`);
    const dark = this.theme === "dark" || (this.theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
    document.querySelectorAll('meta[name="theme-color"]').forEach((m) => m.setAttribute("content", dark ? "#191817" : "#fbfaf7"));
  }

  async loadPrefs() {
    const [theme, serif, size, lock] = await Promise.all([
      core.call("settings.get", { key: "theme" }),
      core.call("settings.get", { key: "serif" }),
      core.call("settings.get", { key: "fontSize" }),
      core.call("settings.get", { key: "lock" }),
    ]);
    if (lock?.hash) {
      this.lock = lock;
      this.locked = true;
    }
    if (theme) this.theme = theme;
    if (typeof serif === "boolean") this.serif = serif;
    if (typeof size === "number") this.fontSize = size;
    this.applyAppearance();
  }

  async setPin(pin: string | null) {
    if (pin === null) {
      this.lock = null;
    } else {
      const salt = crypto.getRandomValues(new Uint8Array(16)).reduce((a, b) => a + b.toString(16).padStart(2, "0"), "");
      this.lock = { salt, hash: await pinHash(salt, pin), len: pin.length };
    }
    await core.call("settings.set", { key: "lock", value: this.lock });
  }

  async unlock(pin: string) {
    if (!this.lock) return true;
    const ok = (await pinHash(this.lock.salt, pin)) === this.lock.hash;
    if (ok) this.locked = false;
    return ok;
  }

  async setPref(key: "theme" | "serif" | "fontSize", value: any) {
    (this as any)[key] = value;
    this.applyAppearance();
    await core.call("settings.set", { key, value });
  }
}

export const app = new AppState();

async function pinHash(salt: string, pin: string) {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`diary-pin:${salt}:${pin}`));
  return [...new Uint8Array(d)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Re-lock after the app has been in the background for a while.
let hiddenAt = 0;
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") hiddenAt = Date.now();
  else if (app.lock && hiddenAt && Date.now() - hiddenAt > 60_000) app.locked = true;
});

/** Wraps a state change in a View Transition when the platform supports it. */
export function navigate(change: () => void) {
  const doc = document as any;
  if (doc.startViewTransition && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
    // Transitions abort when the viewport changes mid-flight (e.g. the soft keyboard opening);
    // the state change still applies, so the rejections are just noise.
    const t = doc.startViewTransition(change);
    for (const p of [t.ready, t.finished, t.updateCallbackDone]) p?.catch(() => {});
  } else change();
}

window.addEventListener("popstate", (ev) => {
  const s = ev.state ?? {};
  navigate(() => {
    app.page = s.page ?? null;
    app.openId = s.entry ?? (app.wide && !s.page ? app.openId : null);
  });
});

// Entry docs changed underneath an open editor (sync, import append, undo…).
const docListeners = new Set<(id: string) => void>();
export function onDocChanged(cb: (id: string) => void) {
  docListeners.add(cb);
  return () => {
    docListeners.delete(cb);
  };
}
export function emitDocChanged(id: string) {
  for (const cb of docListeners) cb(id);
}
