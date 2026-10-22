# NKNote

A local-first, end-to-end encrypted diary with rich text and serverless sync.
Android first; Web and Windows share the same UI.

> 本地优先、端到端加密、无需服务器即可多端同步的富文本日记。先做 Android，Web 和 Windows 共用同一套界面。

**English** · [简体中文](README.zh-CN.md)

<p align="center">
  <img src="docs/media/demo.gif" width="300" alt="Writing, search, calendar and dark mode">
  &nbsp;&nbsp;
  <img src="docs/media/sync.gif" width="420" alt="Two devices editing the same paragraph, merged without conflict">
</p>

---

## Download

Grab `NKNote-3.0.0.apk` from **[Releases](https://github.com/Evanscery/NKNote/releases/latest)** (Android 7.0 / API 24+, arm64).

## Features

- **Rich text diary** — title, bold / italic / underline / strikethrough, headings, quotes, bullet, numbered and task lists, and inline images. Images are compressed to WebP on import and get a ThumbHash placeholder, so the timeline never jumps.
- **Serverless sync** — your data lives in *your* storage: WebDAV (Jianguoyun / Nextcloud / Synology), Google Drive, or any synced folder (Syncthing / OneDrive / Dropbox). There is no NKNote server.
- **End-to-end encryption** — everything is encrypted before upload (Argon2id → XChaCha20-Poly1305). The storage provider sees neither text, titles nor images; blob names are HMACs, not content hashes. A recovery code lets you reset a forgotten password.
- **Conflict-free merging** — every entry is a Loro CRDT document. Two devices can edit the same paragraph offline; after sync both edits are kept character by character and the editor shows a "merged" hint. Changes arrive live in an open editor.
- **One-tap migration** — import `.txt` (single or many entries per file), `.md`, `.zip` (with images and folders), Day One JSON and photos. Detects encodings (incl. GBK), dates (incl. year inference for "5月3日"), splits by date, flags duplicates and near-duplicates, lets you review every item, and can undo a whole import.
- **Export** — all entries as Markdown + images in one zip.
- **Search** — SQLite FTS5 with CJK bigram tokenizing, results highlighted.
- **Calendar** — month grid with entry markers, swipe to change month.
- **App lock** — optional 4–8 digit PIN, asked on launch and after more than a minute in the background.
- **Trash** — deletions sync too; restore or delete forever.
- **Calm UI** — warm paper palette, light / dark / system theme, serif or sans body, adjustable font size, view transitions. Phone layout below 900 px, sidebar + editor above.

<p align="center"><img src="docs/media/wide.png" width="760" alt="Wide layout"></p>

## Screens

| Screen | Purpose |
|---|---|
| Home | Timeline / calendar switch, search with highlights, sync badge |
| Editor | Title, date, mood, rich text toolbar (top on wide screens, above the keyboard on phones), image insertion, merged-changes banner |
| Import | Pick files / folder / drag-drop → review (filters, bulk actions, new / append / skip per item) → done, with undo and history |
| Sync setup | Provider → credentials → create or join an encrypted vault → recovery code |
| Settings | Sync status and devices, appearance, app lock, import / export / trash |
| Trash | Restore or delete forever |
| Lock | PIN pad |

## Architecture

```
┌──────────── UI (Svelte 5 + TipTap/ProseMirror, shared by every platform) ────────────┐
│ loro-prosemirror binds the editor to a LoroDoc; only incremental updates go to core  │
└───────────────┬──────────────────────────────────────────────────────────────────────┘
                │ Tauri IPC (Android / Windows)  ·  HTTP (dev & web preview)
┌───────────────▼──────────────── diary-core (Rust) ───────────────────────────────────┐
│ doc.rs      entry document schema (loro-prosemirror compatible), index extraction    │
│ store.rs    SQLite: entry index, FTS5 (CJK bigrams), image blobs, sync cursors       │
│ crypto.rs   Argon2id → XChaCha20-Poly1305, recovery code, HMAC'd file names          │
│ sync.rs     one append-only log per device + periodic snapshots, lock-free on dumb   │
│             storage                                                                  │
│ remote/     folder / WebDAV / Google Drive adapters                                  │
│ importer/   encoding sniffing, date detection, splitting, dedup, Day One, EXIF       │
│ export.rs   Markdown zip                                                             │
└──────────────────────────────────────────────────────────────────────────────────────┘
```

Remote layout (every file is ciphertext):

```
vault.json                       KDF params + master key wrapped by password / recovery code
devices/<dev>/head.bin           latest sequence number and snapshot pointer of that device
devices/<dev>/log/<seq>.bin      incremental packs (Loro updates of many entries)
devices/<dev>/snap/<seq>.bin     compressed full snapshot (new devices start here)
blobs/<hmac>                     images
```

Key shape:

- **Dumb storage is enough** — each device only writes its own directory and reads the others, so WebDAV and cloud drives need no locks or compare-and-swap. A copied data directory (cloned device) is detected and gets a fresh device id.
- **One core, many shells** — all logic lives in the Rust crate `crates/core`; Tauri exposes it over IPC on device, `crates/devserver` exposes the same calls over HTTP for browser development and tests.
- **CRDT all the way** — the editor never sends whole documents. It pushes Loro update bytes; remote changes flow back into the open editor through the same binding.
- **Small package** — the release APK is about 7 MB (native lib stored compressed).

## Tech stack

| | |
|---|---|
| Core | Rust · Loro 1.16 (CRDT) · rusqlite 0.37 (bundled SQLite, FTS5) |
| Crypto | argon2 0.5 · chacha20poly1305 0.10 · hmac / sha2 · blake3 |
| Network | ureq 2 (WebDAV, Google Drive REST) |
| Import | encoding_rs · chardetng · zip 2 · imagesize |
| UI | Svelte 5 (runes) · TipTap 3 / ProseMirror · loro-prosemirror · ThumbHash |
| Shell | Tauri 2 (Android, Windows) |
| Build | Vite 8 · TypeScript 5.9 · Android compileSdk 36 / minSdk 24 · JDK 17 |
| Test | `cargo test` (unit + sync convergence) · Playwright two-device browser E2E |

## Build

Requirements: Rust 1.80+, Node 20+.

```bash
npm install
cargo run -p diary-devserver -- .devdata 8787   # Rust core over HTTP
npm run dev                                      # http://127.0.0.1:5173
cargo test -p diary-core                         # unit + integration tests
npm run check                                    # svelte-check
# browser E2E (two instances, sync, concurrent merge, import, PIN): see tests/e2e/README.md
# README preview GIFs are recorded from the running app by tests/preview/record.cjs
```

Android (needs `ANDROID_HOME`, `NDK_HOME`, `JAVA_HOME` = 17 and `rustup target add aarch64-linux-android`):

```bash
npx tauri android build --apk --target aarch64
# → src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

Release signing reads `src-tauri/gen/android/keystore.properties` (git-ignored) with `storeFile`, `storePassword`, `keyAlias`, `keyPassword`.

The app icon is hand-drawn SVG; sources and the render script live in [`design/icon`](design/icon).

## Sync setup

| Provider | Notes |
|---|---|
| WebDAV | Recommended. For Jianguoyun, create an app password under *Account → Security*; URL looks like `https://dav.jianguoyun.com/dav/Diary/` |
| Google Drive | To stay free of third-party servers you bring your own OAuth client: create a *Desktop app* client in Google Cloud Console, enable the Drive API, paste the Client ID / Secret into the app and authorize in the browser (loopback redirect) |
| Folder | Let Syncthing / OneDrive / Dropbox do the transport. Easiest on desktop; on Android only app-accessible paths for now |

The first device creates the encrypted vault and shows a **recovery code**; other devices join with the sync password.

## Known limitations

- The Google Drive adapter is implemented but not yet verified against a live account; WebDAV and folder sync are covered by automated tests.
- HEIC photos display only if the system WebView supports them.
- Large zip imports are read into memory.
- The app lock is UI-level; the local database is not encrypted at rest (relies on the Android app sandbox). Data in the cloud is always encrypted.
- Planned: Windows installer, OneDrive / Dropbox / S3 direct, LAN P2P, version history, Android folder picker (SAF); later a web PWA and wide-area P2P.

## Branching

- `main` — NKNote 3, the Rust + Tauri rewrite (this branch).
- `legacy` — NKNote 1–2, the Kotlin / Jetpack Compose app (last release: [v2.0.0](https://github.com/Evanscery/NKNote/releases/tag/v2.0.0)). Kept for history, no longer developed.
- `master` — the original beginner codebase, kept for history.

## License

Personal / educational project.
