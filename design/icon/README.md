# 应用图标

手绘 SVG，部件定义在 `parts.cjs`（书本、月亮、书签等），`build.cjs` 组合出各个变体并用无头 Chromium 渲染成 PNG：

- `out/icon.svg`：完整图标（圆角方形底），用于桌面、网页，以及 `npx tauri icon`
- `out/android/mipmap-*/`：安卓自适应图标的前景、单色（Android 13 主题图标）两层，以及旧版方形和圆形图标；背景层是矢量渐变 `res/drawable/ic_launcher_background.xml`
- `sheet.png`：在圆形、圆角方形遮罩和主题图标下的预览

```bash
PLAYWRIGHT_CORE=/path/to/playwright-core node design/icon/build.cjs
npx tauri icon design/icon/out/icon-1024.png        # 生成桌面图标到 src-tauri/icons
cp -r design/icon/out/android/. src-tauri/gen/android/app/src/main/res/
```
