import "./styles.css";
import initLoro from "loro-crdt";
import loroWasm from "../../node_modules/loro-crdt/web/loro_wasm_bg.wasm?url";
import { mount } from "svelte";
import { initCore } from "./lib/core";
import App from "./App.svelte";

// The alias in vite.config points "loro-crdt" at the web build, whose default export is the wasm initializer.
const initLoroWasm = initLoro as unknown as (opts: { module_or_path: string }) => Promise<unknown>;

async function boot() {
  // loro-crdt's web build needs explicit wasm init; the same instance is shared with loro-prosemirror.
  await Promise.all([initLoroWasm({ module_or_path: loroWasm }), initCore()]);
  mount(App, { target: document.getElementById("app")! });
}

boot().catch((e) => {
  console.error(e);
  document.getElementById("app")!.innerHTML = `<pre style="padding:24px;white-space:pre-wrap">启动失败：${String(e?.message ?? e)}</pre>`;
});
