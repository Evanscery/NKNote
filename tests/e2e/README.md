# Browser end-to-end test

Two independent instances (A and B) share one encrypted vault through the "folder" sync provider. The run covers: writing, formatting, images, mood, blank-draft discard, import (splitting, date inference, dedup), CJK search, calendar, vault creation, recovery code, no plaintext on the remote, wrong password, joining, live merge of concurrent edits, delete propagation, PIN lock and the wide layout.

```bash
npm run build && cargo build -p diary-devserver
target/debug/diary-devserver /tmp/e2eA 18787 &
target/debug/diary-devserver /tmp/e2eB 18788 &
DIARY_API=http://127.0.0.1:18787 npx vite preview --port 14173 --strictPort &
DIARY_API=http://127.0.0.1:18788 npx vite preview --port 14174 --strictPort &
E2E_OUT=/tmp/e2e-out node tests/e2e/e2e.cjs     # needs playwright-core and the chromium headless shell
```

Both data directories must be empty before each run.
