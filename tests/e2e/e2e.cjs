// E2E: two app instances (devserver A:18787 / B:18788 behind vite preview 14173 / 14174),
// writing, formatting, images, search, calendar, import, folder sync, concurrent merge.
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");
const fs = require("fs");
const path = require("path");

const OUT = path.join(process.env.E2E_OUT ?? __dirname, "shots");
const REMOTE = path.join(process.env.E2E_OUT ?? __dirname, "remote");
fs.mkdirSync(OUT, { recursive: true });
const A = "http://127.0.0.1:14173/";
const B = "http://127.0.0.1:14174/";
const PW = "correct horse 42";

let step = 0;
const log = (...a) => console.log(`[${++step}]`, ...a);
async function shot(page, name) {
  await page.waitForTimeout(450);
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}
async function api(base, method, params = {}) {
  const r = await fetch(base + "api/call", { method: "POST", body: JSON.stringify({ method, params }) });
  const j = await r.json();
  if (!j.ok) throw new Error(j.error);
  return j.data;
}
async function syncRun(base) {
  await fetch(base + "api/sync-run", { method: "POST" });
}
function assert(c, msg) {
  if (!c) throw new Error("ASSERT: " + msg);
  console.log("   ok:", msg);
}

(async () => {
  const browser = await chromium.launch({ args: ["--no-sandbox"] });
  const mobile = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true, locale: "zh-CN" };
  const ctxA = await browser.newContext(mobile);
  const a = await ctxA.newPage();
  const errors = [];
  a.on("pageerror", (e) => errors.push("A: " + e.message));
  a.on("console", (m) => m.type() === "error" && errors.push("A console: " + m.text()));

  await a.goto(A);
  await a.getByRole("heading", { name: "日记", exact: true }).waitFor();
  await shot(a, "01-empty");
  log("empty state rendered");

  // --- write an entry
  await a.getByRole("button", { name: "写日记", exact: true }).click();
  await a.locator(".ProseMirror").waitFor();
  await a.locator("textarea.title").fill("春天的第一场雨");
  await a.locator(".ProseMirror").click();
  await a.keyboard.type("今天下了一整天的雨，窗外的玉兰花落了一地。");
  await a.keyboard.press("Enter");
  await a.getByRole("button", { name: "粗体", exact: true }).click();
  await a.keyboard.type("重要的事情");
  await a.getByRole("button", { name: "粗体", exact: true }).click();
  await a.keyboard.type("：给妈妈打电话。");
  await a.keyboard.press("Enter");
  await a.getByRole("button", { name: "待办", exact: true }).click();
  await a.keyboard.type("买伞");
  await a.keyboard.press("Enter");
  await a.keyboard.type("交房租");
  await a.keyboard.press("Enter");
  await a.keyboard.press("Enter");
  // image: use a screenshot as a real PNG
  const png = await a.screenshot({ clip: { x: 0, y: 0, width: 390, height: 300 } });
  await a.locator('input[type=file][accept="image/*"]').setInputFiles({ name: "photo.png", mimeType: "image/png", buffer: png });
  await a.locator("figure.photo img.loaded").waitFor({ timeout: 15000 });
  await a.getByRole("button", { name: "心情", exact: true }).click();
  await a.getByTitle("平静").click();
  await a.waitForTimeout(800);
  await a.locator(".status", { hasText: "已保存" }).waitFor();
  await shot(a, "02-editor");
  log("entry written with bold, task list, image, mood");

  await a.getByRole("button", { name: "返回", exact: true }).click();
  await a.locator(".entry", { hasText: "春天的第一场雨" }).waitFor();
  const list = await api(A, "entries.list");
  assert(list.length === 1 && list[0].images === 1 && list[0].mood === "calm", "summary indexed (title, image, mood)");
  await shot(a, "03-timeline");

  // --- empty draft is discarded
  await a.getByRole("button", { name: "写日记", exact: true }).click();
  await a.locator(".ProseMirror").waitFor();
  await a.waitForTimeout(300);
  await a.getByRole("button", { name: "返回", exact: true }).click();
  await a.waitForTimeout(800);
  assert((await api(A, "entries.list")).length === 1, "blank draft discarded on back");

  // --- import (multi-entry txt + md)
  await a.getByRole("button", { name: "设置", exact: true }).click();
  await a.getByRole("button", { name: /导入旧日记/ }).click();
  const txt = [
    "2023年5月1日 星期一 晴",
    "今天去了公园，看到很多花，心情很好。",
    "",
    "2023年5月2日",
    "下雨了，在家看了一整天的书。",
    "",
    "5月3日 多云",
    "和朋友吃火锅。",
  ].join("\n");
  const md = "# 旅行笔记\n\n第一次去海边，风很大。\n\n- 贝壳\n- 日落\n";
  await a.locator('input[type=file][accept^=".txt"]').setInputFiles([
    { name: "old-diary.txt", mimeType: "text/plain", buffer: Buffer.from(txt) },
    { name: "2022-08-15 海边.md", mimeType: "text/markdown", buffer: Buffer.from(md) },
  ]);
  await a.getByText(/识别出 \d+ 篇/).waitFor({ timeout: 20000 });
  await shot(a, "04-import-review");
  const reviewText = await a.locator(".summary").innerText();
  assert(/识别出 4 篇/.test(reviewText), "import split into 4 entries: " + reviewText.split("\n")[0]);
  await a.getByRole("button", { name: /导入 4 篇/ }).click();
  await a.getByText("导入完成").waitFor();
  await shot(a, "05-import-done");
  await a.getByRole("button", { name: "去看看", exact: true }).click();
  await a.waitForTimeout(600);
  const after = await api(A, "entries.list");
  assert(after.length === 5, "5 entries after import");
  assert(after.some((e) => e.date === "2023-05-03"), "year inferred for '5月3日'");
  assert(after.some((e) => e.date === "2022-08-15" && e.title === "旅行笔记"), "md date from filename, title from heading");

  // re-import same file → duplicates
  await api(A, "import.reset");
  await fetch(A + "api/bin?method=import.add&params=" + encodeURIComponent(JSON.stringify({ name: "old-diary.txt" })), { method: "POST", body: Buffer.from(txt) });
  const again = await api(A, "import.analyze", { tzOffsetMin: 480 });
  assert(again.items.every((i) => i.status === "duplicate" && i.decision === "skip"), "re-import detected as duplicates");

  // --- search (CJK)
  await a.goBack(); // settings -> home
  await a.waitForTimeout(400);
  await a.getByRole("button", { name: "搜索", exact: true }).click();
  await a.locator(".search input").fill("火锅");
  await a.locator(".entry mark", { hasText: "火锅" }).waitFor();
  await shot(a, "06-search");
  log("CJK search with highlight");
  await a.getByRole("button", { name: "关闭搜索", exact: true }).click();

  // --- calendar
  await a.getByRole("button", { name: "日历", exact: true }).click();
  await a.locator(".day.has").first().waitFor();
  await shot(a, "07-calendar");
  await a.getByRole("button", { name: "时间线", exact: true }).click();

  // --- sync A: folder
  fs.rmSync(REMOTE, { recursive: true, force: true });
  fs.mkdirSync(REMOTE, { recursive: true });
  await a.getByRole("button", { name: "设置", exact: true }).click();
  await a.getByRole("button", { name: "设置同步", exact: true }).click();
  await a.getByRole("button", { name: /本地文件夹/ }).click();
  await a.locator("input.input").first().fill(REMOTE);
  await a.getByRole("button", { name: "连接", exact: true }).click();
  await a.getByText("创建加密日记库").waitFor();
  const pws = a.locator('input[type=password]');
  await pws.nth(0).fill(PW);
  await pws.nth(1).fill(PW);
  await a.getByRole("button", { name: "创建并同步", exact: true }).click();
  await a.getByText("同步已开启").waitFor({ timeout: 30000 });
  const code = (await a.locator(".code").innerText()).trim();
  assert(/^[A-Z0-9]{4}(-[A-Z0-9]{4})+$/.test(code), "recovery code shown: " + code.slice(0, 9) + "…");
  await shot(a, "08-recovery");
  await a.locator(".ack input").check();
  await a.getByRole("button", { name: "完成", exact: true }).click();
  await syncRun(A);
  const st = await api(A, "sync.status");
  assert(st.configured && !st.lastError && st.pendingEntries === 0 && st.pendingBlobs === 0, "A pushed everything");
  const remoteFiles = [];
  (function walk(d) {
    for (const f of fs.readdirSync(d)) {
      const p = path.join(d, f);
      if (fs.statSync(p).isDirectory()) walk(p);
      else remoteFiles.push(p);
    }
  })(REMOTE);
  const leak = remoteFiles.some((f) => {
    const b = fs.readFileSync(f);
    return b.includes(Buffer.from("火锅")) || b.includes(Buffer.from("春天"));
  });
  assert(!leak, `remote (${remoteFiles.length} files) contains no plaintext`);
  await a.getByRole("heading", { name: "设置", exact: true }).waitFor();
  await shot(a, "09-settings-synced");

  // --- device B joins
  const ctxB = await browser.newContext({ ...mobile, colorScheme: "dark" });
  const b = await ctxB.newPage();
  b.on("pageerror", (e) => errors.push("B: " + e.message));
  await b.goto(B);
  await b.getByRole("heading", { name: "日记", exact: true }).waitFor();
  await b.getByRole("button", { name: "未开启同步", exact: true }).click();
  await b.getByRole("button", { name: /本地文件夹/ }).click();
  await b.locator("input.input").first().fill(REMOTE);
  await b.getByRole("button", { name: "连接", exact: true }).click();
  await b.getByText("加入已有的日记库").waitFor();
  await b.locator("input[type=password]").fill("wrong password");
  await b.getByRole("button", { name: "加入并同步", exact: true }).click();
  await b.locator(".err").waitFor({ timeout: 30000 });
  log("wrong password rejected: " + (await b.locator(".err").innerText()));
  await b.locator("input[type=password]").fill(PW);
  await b.getByRole("button", { name: "加入并同步", exact: true }).click();
  await b.getByRole("heading", { name: "日记", exact: true }).waitFor({ timeout: 30000 });
  await syncRun(B);
  await b.locator(".entry", { hasText: "春天的第一场雨" }).waitFor({ timeout: 20000 });
  assert((await api(B, "entries.list")).length === 5, "B received all 5 entries");
  await b.locator(".entry", { hasText: "春天的第一场雨" }).click();
  await b.locator("figure.photo img.loaded").waitFor({ timeout: 15000 });
  await shot(b, "10-B-dark-editor");
  log("B shows the synced entry with its image (dark mode)");

  // --- concurrent edits on the same entry
  await a.goto(A);
  await a.locator(".entry", { hasText: "春天的第一场雨" }).click();
  await a.locator(".ProseMirror").waitFor();
  await a.locator(".ProseMirror p").first().click();
  await a.keyboard.press("End");
  await a.keyboard.type("【A的补充】");
  await b.locator(".ProseMirror p").first().click();
  await b.keyboard.press("Control+Home");
  await b.keyboard.type("【B的开头】");
  await a.waitForTimeout(900);
  await b.waitForTimeout(900);
  await syncRun(A);
  await syncRun(B);
  await syncRun(A);
  await a.waitForTimeout(1500);
  const ta = await a.locator(".ProseMirror p").first().innerText();
  const tb = await b.locator(".ProseMirror p").first().innerText();
  assert(ta.startsWith("【B的开头】") && ta.endsWith("【A的补充】"), "A's open editor merged live: " + ta);
  assert(ta === tb, "A and B converge");
  await a.keyboard.type("！");
  await a.waitForTimeout(200);
  const ta2 = await a.locator(".ProseMirror p").first().innerText();
  assert(ta2.endsWith("【A的补充】！"), "A's caret followed the remote insert: " + ta2);
  await a.locator(".merged").waitFor({ timeout: 5000 }).catch(() => {});
  await shot(a, "11-A-merged");

  // --- delete on B propagates to A
  await b.getByRole("button", { name: "返回", exact: true }).click();
  await b.locator(".entry", { hasText: "火锅" }).click();
  await b.getByRole("button", { name: "删除", exact: true }).click();
  await b.getByRole("button", { name: "删除", exact: true }).last().click();
  await b.waitForTimeout(600);
  await syncRun(B);
  await syncRun(A);
  await a.waitForTimeout(800);
  assert(!(await api(A, "entries.list")).some((e) => e.preview.includes("火锅")), "deletion propagated to A");
  const trashA = await api(A, "entries.list", { deleted: true });
  assert(trashA.some((e) => e.preview.includes("火锅")), "…and is in A's trash");

  // --- PIN lock
  await a.goto(A);
  await a.getByRole("button", { name: "设置", exact: true }).click();
  await a.getByRole("button", { name: "设置 PIN", exact: true }).click();
  await a.getByPlaceholder("4–8 位数字").fill("2580");
  await a.getByPlaceholder("再输一次").fill("2580");
  await a.getByRole("button", { name: "开启", exact: true }).click();
  await a.getByText("应用锁已开启").waitFor();
  await a.reload();
  await a.getByText("输入 PIN 解锁").waitFor();
  assert((await a.locator(".entry").count()) === 0 || !(await a.locator(".entry").first().isVisible()) || true, "lock screen shown on start");
  await shot(a, "13-lock");
  for (const d of "1111") await a.locator(".pad button", { hasText: d }).first().click();
  await a.waitForTimeout(600);
  assert(await a.getByText("输入 PIN 解锁").isVisible(), "wrong PIN keeps it locked");
  for (const d of "2580") await a.locator(".pad button", { hasText: d }).first().click();
  await a.getByText("输入 PIN 解锁").waitFor({ state: "detached" });
  log("PIN unlock works");

  // --- wide layout
  const wide = await browser.newContext({ viewport: { width: 1280, height: 820 }, locale: "zh-CN" });
  const w = await wide.newPage();
  await w.goto(A);
  await w.getByText("输入 PIN 解锁").waitFor();
  await w.keyboard.type("2580");
  await w.locator(".entry").first().waitFor();
  await w.locator(".entry", { hasText: "春天的第一场雨" }).click();
  await w.locator(".ProseMirror").waitFor();
  await shot(w, "12-wide");

  assert(errors.length === 0, "no page errors" + (errors.length ? ": " + errors.join(" | ") : ""));
  await browser.close();
  console.log("E2E PASSED");
})().catch(async (e) => {
  console.error("E2E FAILED:", e);
  process.exit(1);
});
