# App icon

Hand-drawn SVG. The pieces (notebook, crescent, ribbon, …) are defined in `parts.cjs`; `build.cjs` composes the variants and renders PNGs with headless Chromium:

- `out/icon.svg` — full icon on a rounded square, used for desktop, web and `npx tauri icon`
- `out/android/mipmap-*/` — Android adaptive icon foreground and monochrome (Android 13 themed icon) layers, plus legacy square and round icons. The background layer is the vector gradient `res/drawable/ic_launcher_background.xml`
- `sheet.png` — preview under circle / squircle masks and as a themed icon

```bash
PLAYWRIGHT_CORE=/path/to/playwright-core node design/icon/build.cjs
npx tauri icon design/icon/out/icon-1024.png        # desktop icons into src-tauri/icons
cp -r design/icon/out/android/. src-tauri/gen/android/app/src/main/res/
```
