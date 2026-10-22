// Records the README preview GIFs (docs/media) from a running app: two devservers + vite previews as in
// tests/e2e/README.md (A: 18787 → 14173, B: 18788 → 14174), both with empty data dirs.
//   PLAYWRIGHT_CORE=… node tests/preview/record.cjs [demo] [sync] [wide]
// Frames come from the CDP screencast; each GIF frame gets its own palette and marks unchanged pixels
// transparent, so mostly-static UI frames cost almost nothing.
const fs = require("fs");
const path = require("path");
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");
const { PNG } = require("pngjs");
const { GIFEncoder, quantize, applyPalette } = require("gifenc");

const OUT = process.env.PREVIEW_OUT ?? path.join(__dirname, "../../docs/media");
fs.mkdirSync(OUT, { recursive: true });
const A = "http://127.0.0.1:14173/";
const B = "http://127.0.0.1:14174/";
const REMOTE = path.join(require("os").tmpdir(), "nknote-preview-remote-" + Date.now());
const W = 360, H = 760, GAP = 24;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function api(base, method, params = {}) {
  const r = await fetch(base + "api/call", { method: "POST", body: JSON.stringify({ method, params }) });
  const j = await r.json();
  if (!j.ok) throw new Error(method + ": " + j.error);
  return j.data;
}
const bin = (base, method, params, body) =>
  fetch(`${base}api/bin?method=${method}&params=${encodeURIComponent(JSON.stringify(params))}`, { method: "POST", body });

// ---------- GIF writer ----------
class Gif {
  constructor(file, w, h) {
    Object.assign(this, { file, w, h, enc: GIFEncoder(), prev: null, pending: null, frames: 0 });
  }
  push(rgba, t) {
    if (this.pending && Buffer.compare(this.pending.rgba, rgba) === 0) return; // identical: extend previous
    if (this.pending) this.flush(t);
    this.pending = { rgba, t };
  }
  flush(tNext) {
    const { rgba, t } = this.pending;
    const delay = Math.max(40, Math.round((tNext - t) / 10) * 10);
    const pal = quantize(rgba, 255, { format: "rgb565" });
    const idx = applyPalette(rgba, pal, "rgb565");
    let transparent = false;
    if (this.prev) {
      const p = this.prev;
      for (let i = 0, j = 0; i < idx.length; i++, j += 4)
        if (rgba[j] === p[j] && rgba[j + 1] === p[j + 1] && rgba[j + 2] === p[j + 2]) idx[i] = 255;
      transparent = true;
    }
    while (pal.length < 256) pal.push([0, 0, 0]);
    this.enc.writeFrame(idx, this.w, this.h, {
      palette: pal, delay, repeat: 0,
      transparent, transparentIndex: 255, dispose: 1,
    });
    this.prev = rgba;
    this.frames++;
  }
  end(hold = 2500) {
    if (this.pending) this.flush(this.pending.t + hold);
    this.enc.finish();
    fs.writeFileSync(this.file, this.enc.bytes());
    console.log(path.basename(this.file), this.frames, "frames", (fs.statSync(this.file).size / 1024).toFixed(0) + "KB");
  }
}

// Stream frames with CDP screencast (pushed on every paint) and composite at ~12 fps.
async function recorder(gif, pages, bg = [236, 230, 220]) {
  const latest = pages.map(() => null);
  const sessions = await Promise.all(pages.map((p) => p.context().newCDPSession(p)));
  let dirty = false;
  sessions.forEach((cdp, k) => {
    cdp.on("Page.screencastFrame", ({ data, sessionId }) => {
      latest[k] = data;
      dirty = true;
      cdp.send("Page.screencastFrameAck", { sessionId }).catch(() => {});
    });
  });
  await Promise.all(sessions.map((cdp) => cdp.send("Page.startScreencast", { format: "png", everyNthFrame: 1 })));
  let on = true;
  const base = Buffer.alloc(gif.w * gif.h * 4);
  for (let i = 0; i < base.length; i += 4) (base[i] = bg[0]), (base[i + 1] = bg[1]), (base[i + 2] = bg[2]), (base[i + 3] = 255);
  const loop = (async () => {
    while (on || dirty) {
      const t0 = Date.now();
      if (dirty && latest.every(Boolean)) {
        dirty = false;
        const shots = latest.map((b64) => PNG.sync.read(Buffer.from(b64, "base64")));
        let rgba;
        if (pages.length === 1) rgba = shots[0].data;
        else {
          rgba = Buffer.from(base);
          shots.forEach((s, k) => {
            const ox = GAP + k * (W + GAP), oy = GAP, w = Math.min(W, s.width);
            for (let y = 0; y < Math.min(H, s.height); y++) s.data.copy(rgba, ((oy + y) * gif.w + ox) * 4, y * s.width * 4, (y * s.width + w) * 4);
          });
        }
        if (rgba.length === gif.w * gif.h * 4) gif.push(rgba, t0);
      } else if (!on) break;
      await sleep(Math.max(0, 80 - (Date.now() - t0)));
    }
  })();
  return async () => {
    await sleep(150);
    on = false;
    await loop;
    await Promise.all(sessions.map((cdp) => cdp.send("Page.stopScreencast").catch(() => {})));
  };
}

// ---------- sample content ----------
const diary = [
  "2026年10月21日 星期三 晴",
  "傍晚沿着河边走了很久。银杏开始黄了，风一吹，叶子像小扇子一样落下来。",
  "回家路上买了一袋糖炒栗子，还是热的。",
  "",
  "2026年10月19日 多云",
  "读完了《额尔古纳河右岸》。",
  "“我是雨和雪的老熟人了。” 合上书的时候，窗外刚好下起小雨。",
  "",
  "2026年10月16日 小雨",
  "加班到九点。地铁上看到一个小朋友抱着一盆多肉，一路都在小声跟它说话。",
  "",
  "2026年10月12日 晴",
  "第一次自己烤面包，形状有点歪，但是很香。下次试试加核桃。",
  "",
  "2026年10月5日",
  "国庆最后一天，和爸妈去爬山。山顶的风很大，妈妈说明年还要来。",
].join("\n");

async function illustration(browser, svg) {
  const p = await browser.newPage({ viewport: { width: 1200, height: 800 } });
  await p.setContent(`<body style="margin:0">${svg}</body>`);
  const b = await p.screenshot({ type: "png" });
  await p.close();
  return b;
}
const SEA = `<svg width="1200" height="800" viewBox="0 0 1200 800"><defs>
<linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f6b26b"/><stop offset=".55" stop-color="#f9d9a8"/><stop offset="1" stop-color="#fbe9cf"/></linearGradient>
<linearGradient id="w" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5d8fa8"/><stop offset="1" stop-color="#2f5d78"/></linearGradient></defs>
<rect width="1200" height="800" fill="url(#s)"/><circle cx="820" cy="430" r="90" fill="#fff3d6"/>
<path d="M0 470 Q300 440 600 470 T1200 460 V800 H0Z" fill="url(#w)"/>
<path d="M120 520h260M700 540h300M300 600h420M820 640h240" stroke="#f9d9a8" stroke-opacity=".55" stroke-width="6" stroke-linecap="round"/>
<path d="M0 700 Q400 650 1200 720 V800 H0Z" fill="#e8cfa2"/></svg>`;
const BREAD = `<svg width="1200" height="800" viewBox="0 0 1200 800"><rect width="1200" height="800" fill="#efe4d2"/>
<ellipse cx="600" cy="560" rx="420" ry="80" fill="#d9c6a6"/>
<path d="M260 520 Q260 300 600 290 Q940 300 940 520 Q940 580 600 585 Q260 580 260 520Z" fill="#c9852f"/>
<path d="M330 470 Q600 330 870 470" stroke="#e8b46a" stroke-width="22" fill="none" stroke-linecap="round"/>
<path d="M420 400l60 60M560 370l50 70M700 380l40 70" stroke="#a8641c" stroke-width="16" stroke-linecap="round"/></svg>`;

// ---------- scenes ----------
async function sceneDemo(browser) {
  // seed A through the importer (off camera)
  await api(A, "import.reset");
  await bin(A, "import.add", { name: "旧日记.txt" }, Buffer.from(diary));
  const plan = await api(A, "import.analyze", { tzOffsetMin: 480 });
  await api(A, "import.commit", { planId: plan.planId, decisions: Object.fromEntries(plan.items.map((i) => [i.key, i.decision])) });

  const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1, hasTouch: true, isMobile: true, locale: "zh-CN" });
  const a = await ctx.newPage();
  await a.goto(A);
  await a.locator(".entry").first().waitFor();
  await sleep(600);
  const gif = new Gif(path.join(OUT, "demo.gif"), W, H);
  const stop = await recorder(gif, [a]);
  await sleep(1400);

  // write a new entry
  await a.getByRole("button", { name: "写日记", exact: true }).click();
  await a.locator(".ProseMirror").waitFor();
  await sleep(500);
  await a.locator("textarea.title").pressSequentially("海边的周末", { delay: 110 });
  await a.locator(".ProseMirror").click();
  await a.keyboard.type("风很大，浪一层一层地推过来。", { delay: 70 });
  await a.keyboard.press("Enter");
  await a.getByRole("button", { name: "粗体", exact: true }).click();
  await a.keyboard.type("记住这个下午", { delay: 80 });
  await a.getByRole("button", { name: "粗体", exact: true }).click();
  await a.keyboard.type("：", { delay: 80 });
  await a.keyboard.press("Enter");
  await a.getByRole("button", { name: "待办", exact: true }).click();
  await a.keyboard.type("捡贝壳", { delay: 80 });
  await a.keyboard.press("Enter");
  await a.keyboard.type("看日落", { delay: 80 });
  await sleep(300);
  await a.locator('.ProseMirror li[data-type="taskItem"] input[type=checkbox], .ProseMirror li input[type=checkbox]').first().click().catch(() => {});
  await sleep(400);
  await a.locator(".ProseMirror").press("End");
  await a.keyboard.press("Enter");
  await a.keyboard.press("Enter");
  await a.locator('input[type=file][accept="image/*"]').setInputFiles({ name: "sea.png", mimeType: "image/png", buffer: await illustration(browser, SEA) });
  await a.locator(".ProseMirror img").first().waitFor({ timeout: 15000 });
  await sleep(1800);

  // back to the timeline
  await a.getByRole("button", { name: "返回", exact: true }).click();
  await a.locator(".entry", { hasText: "海边的周末" }).waitFor();
  await sleep(1600);

  // search
  await a.getByRole("button", { name: "搜索", exact: true }).click();
  await sleep(300);
  await a.locator(".search input").pressSequentially("雨", { delay: 200 });
  await a.locator(".entry mark").first().waitFor();
  await sleep(1700);
  await a.getByRole("button", { name: "关闭搜索", exact: true }).click();
  await sleep(400);

  // calendar
  await a.getByRole("button", { name: "日历", exact: true }).click();
  await a.locator(".day.has").first().waitFor();
  await sleep(1600);
  await a.getByRole("button", { name: "时间线", exact: true }).click();
  await sleep(500);

  // dark mode
  await a.emulateMedia({ colorScheme: "dark" });
  await sleep(1800);
  await stop();
  gif.end(1500);
  await ctx.close();
}

async function sceneSync(browser) {
  // both devices join one vault in a local folder (off camera)
  fs.mkdirSync(REMOTE, { recursive: true });
  const cfg = { kind: "folder", path: REMOTE };
  await api(A, "sync.connect", { config: cfg, password: "correct horse 42", recovery: null });
  await api(B, "sync.connect", { config: cfg, password: "correct horse 42", recovery: null });
  for (const base of [A, B, A]) await fetch(base + "api/sync-run", { method: "POST" });

  const mk = async (url, scheme) => {
    const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1, hasTouch: true, isMobile: true, locale: "zh-CN", colorScheme: scheme });
    const p = await ctx.newPage();
    await p.goto(url);
    await p.locator(".entry", { hasText: "海边的周末" }).waitFor({ timeout: 20000 });
    await p.locator(".entry", { hasText: "海边的周末" }).click();
    await p.locator(".ProseMirror").waitFor();
    return p;
  };
  const a = await mk(A, "light");
  const b = await mk(B, "dark");
  await sleep(800);
  const gif = new Gif(path.join(OUT, "sync.gif"), W * 2 + GAP * 3, H + GAP * 2);
  const stop = await recorder(gif, [a, b]);
  await sleep(1200);

  // offline-style concurrent edits on the same paragraph
  await a.locator(".ProseMirror p").first().click();
  await a.keyboard.press("End");
  await b.locator(".ProseMirror p").first().click({ position: { x: 1, y: 8 } });
  await Promise.all([
    a.keyboard.type("海鸥一直跟着我们。", { delay: 90 }),
    (async () => {
      await sleep(250);
      await b.keyboard.type("周六下午，", { delay: 110 });
    })(),
  ]);
  await sleep(1200);
  for (const base of [A, B, A]) await fetch(base + "api/sync-run", { method: "POST" });
  await a.locator(".merged").waitFor({ timeout: 8000 }).catch(() => {});
  await sleep(3000);
  await stop();
  gif.end(2000);
  const ta = await a.locator(".ProseMirror p").first().innerText();
  const tb = await b.locator(".ProseMirror p").first().innerText();
  console.log("A:", ta, "\nB:", tb, "\nconverged:", ta === tb);
}

async function sceneWide(browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: "zh-CN" });
  const w = await ctx.newPage();
  await w.goto(A);
  await w.locator(".entry", { hasText: "海边的周末" }).click();
  await w.locator(".ProseMirror img").first().waitFor();
  await sleep(900);
  await w.screenshot({ path: path.join(OUT, "wide.png") });
  await ctx.close();
}

(async () => {
  const browser = await chromium.launch({ args: ["--no-sandbox"] });
  const which = process.argv.slice(2);
  try {
    if (!which.length || which.includes("demo")) await sceneDemo(browser);
    if (!which.length || which.includes("sync")) await sceneSync(browser);
    if (!which.length || which.includes("wide")) await sceneWide(browser);
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error("FAILED:", e);
  process.exit(1);
});
