// Compose SVG variants and render PNGs with headless chromium.
const fs = require("fs");
const path = require("path");
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");
const { defs, book, mono } = require("./parts.cjs");

const out = path.join(__dirname, "out");
fs.mkdirSync(out, { recursive: true });
const svg = (body, extraDefs = "") =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>${defs}${extraDefs}</defs>${body}</svg>`;

const variants = {
  // desktop / web / legacy launcher: full squircle
  icon: svg(`<rect width="1024" height="1024" rx="228" fill="url(#bg)"/>
    <rect width="1024" height="1024" rx="228" fill="url(#glow)"/>
    <g transform="translate(512 470) scale(1.3)">${book()}</g>`),
  // legacy round launcher (API < 26)
  round: svg(`<circle cx="512" cy="512" r="512" fill="url(#bg)"/>
    <circle cx="512" cy="512" r="512" fill="url(#glow)"/>
    <g transform="translate(512 476) scale(1.08)">${book()}</g>`),
  // adaptive layers: 108dp canvas, keep art inside the 66dp safe circle
  fg: svg(`<g transform="translate(514 486) scale(0.86)">${book()}</g>`),
  bg: svg(`<rect width="1024" height="1024" fill="url(#bg)"/><rect width="1024" height="1024" fill="url(#glow)"/>`),
  mono: svg(`<g transform="translate(514 486) scale(0.80)"><rect x="-300" y="-300" width="600" height="700" fill="#fff" mask="url(#mono)"/></g>`, mono),
};
for (const [k, v] of Object.entries(variants)) fs.writeFileSync(path.join(out, `${k}.svg`), v);

const legacy = { mdpi: 48, hdpi: 72, xhdpi: 96, xxhdpi: 144, xxxhdpi: 192 };
const jobs = [];
for (const [d, s] of Object.entries(legacy)) {
  jobs.push(["icon", `android/mipmap-${d}/ic_launcher.png`, s]);
  jobs.push(["round", `android/mipmap-${d}/ic_launcher_round.png`, s]);
  for (const k of ["fg", "mono"]) {
    const name = { fg: "ic_launcher_foreground", bg: "ic_launcher_background", mono: "ic_launcher_monochrome" }[k];
    jobs.push([k, `android/mipmap-${d}/${name}.png`, Math.round((s * 108) / 48)]);
  }
}
jobs.push(["bg", "bg-432.png", 432], ["icon", "icon-1024.png", 1024], ["icon", "favicon-64.png", 64], ["icon", "preview-192.png", 192], ["icon", "preview-48.png", 48]);

(async () => {
  const browser = await chromium.launch({ args: ["--no-sandbox"] });
  const page = await browser.newPage();
  for (const [k, file, size] of jobs) {
    const dest = path.join(out, file);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    await page.setViewportSize({ width: size, height: size });
    await page.setContent(`<html><body style="margin:0;background:transparent">${variants[k].replace("<svg ", `<svg width="${size}" height="${size}" `)}</body></html>`);
    await page.screenshot({ path: dest, omitBackground: true });
  }
  // contact sheet: legacy, round, adaptive under circle/squircle masks, themed, small sizes, dark/light
  const img = (f) => "data:image/png;base64," + fs.readFileSync(path.join(out, f)).toString("base64");
  const fg = img("android/mipmap-xxxhdpi/ic_launcher_foreground.png"), bgp = img("bg-432.png");
  const adaptive = (r) => `<div style="width:216px;height:216px;border-radius:${r};overflow:hidden;position:relative;background:url(${bgp}) center/324px"><img src="${fg}" style="position:absolute;left:-54px;top:-54px;width:324px"></div>`;
  const themed = `<div style="width:216px;height:216px;border-radius:50%;overflow:hidden;position:relative;background:#e8dfd2"><img src="${img("android/mipmap-xxxhdpi/ic_launcher_monochrome.png")}" style="position:absolute;left:-54px;top:-54px;width:324px;filter:brightness(0) saturate(100%) invert(22%) sepia(40%) saturate(900%) hue-rotate(350deg)"></div>`;
  const row = (bg) => `<div style="display:flex;gap:28px;align-items:center;padding:28px;background:${bg}">
    <img src="${img("icon-1024.png")}" width="216">${adaptive("50%")}${adaptive("32%")}${themed}
    <img src="${img("preview-192.png")}" width="96"><img src="${img("preview-48.png")}" width="48"><img src="${img("preview-48.png")}" width="32"></div>`;
  await page.setViewportSize({ width: 1240, height: 560 });
  await page.setContent(`<html><body style="margin:0">${row("#f4f1ec")}${row("#1b1a19")}</body></html>`);
  await page.waitForTimeout(100);
  await page.screenshot({ path: path.join(out, "sheet.png") });
  await browser.close();
})();
