import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
// Dev/preview talk to diary-devserver; DIARY_API lets two instances run side by side (sync testing).
const api = process.env.DIARY_API ?? "http://127.0.0.1:8787";

export default defineConfig({
  root: "ui",
  base: "./",
  plugins: [svelte()],
  resolve: {
    // One Loro instance for both our code and loro-prosemirror (instanceof checks),
    // loaded via the explicit-init web build so no wasm bundler plugin is needed.
    alias: [{ find: /^loro-crdt$/, replacement: here("./node_modules/loro-crdt/web/index.js") }],
  },
  build: { outDir: "../dist", emptyOutDir: true, target: "es2022", chunkSizeWarningLimit: 1200 },
  server: {
    port: 5173,
    strictPort: true,
    host: "127.0.0.1",
    proxy: { "/api": api, "/blob": api },
  },
  clearScreen: false,
});
