# NKNote

本地优先、端到端加密、无需服务器即可多端同步的富文本日记。
先做 Android，Web 和 Windows 共用同一套界面。

> A local-first, end-to-end encrypted diary with rich text and serverless sync.

[English](README.md) · **简体中文**

<p align="center">
  <img src="docs/media/demo.gif" width="300" alt="写日记、搜索、日历与深色模式">
  &nbsp;&nbsp;
  <img src="docs/media/sync.gif" width="420" alt="两台设备同时编辑同一段落，自动合并">
</p>

---

## 下载

在 **[Releases](https://github.com/Evanscery/NKNote/releases/latest)** 下载 `NKNote-3.0.0.apk`（Android 7.0 / API 24 及以上，arm64）。

## 功能

- **富文本日记**：支持标题，粗体、斜体、下划线、删除线，小标题、引用，无序、有序和待办列表，以及图文混排。插入的图片会压缩成 WebP，并生成 ThumbHash 占位图，时间线加载时不会跳动。
- **无服务器同步**：数据存在*你自己*的空间里，可以是 WebDAV（坚果云 / Nextcloud / 群晖）、Google Drive，或任意同步盘文件夹（Syncthing / OneDrive / Dropbox）。NKNote 没有自己的服务器。
- **端到端加密**：上传前全部加密（Argon2id → XChaCha20-Poly1305），网盘方看不到正文、标题和图片。图片文件名是 HMAC 值，不是内容哈希。忘记密码可以用恢复码重设。
- **无冲突合并**：每篇日记都是一个 Loro CRDT 文档。两台设备可以离线编辑同一段落，同步后两边的修改逐字保留，编辑器里会提示“已合并”。正打开的编辑器也会实时收到对方的改动。
- **一键迁移**：可导入 `.txt`（一个文件一篇或多篇）、`.md`、`.zip`（含图片和目录）、Day One JSON 和照片。自动识别编码（含 GBK）和日期（能为“5月3日”这类写法补全年份），按日期拆分，标出重复和相似内容。导入前可以逐条确认，导入后可以整批撤销。
- **导出**：全部日记可导出为一个 Markdown + 图片的 zip。
- **搜索**：SQLite FTS5，中文按二元分词，结果高亮。
- **日历**：月视图上标出有日记的日子，左右滑动翻月。
- **应用锁**：可选 4–8 位 PIN。启动时，以及离开超过一分钟后回来时需要输入。
- **回收站**：删除也会同步，可以恢复或彻底删除。
- **安静的界面**：暖色纸张配色，浅色 / 深色 / 跟随系统；正文可选衬线或无衬线字体，字号可调；页面切换有过渡动画。窗口宽度小于 900px 时用手机布局，更宽时是侧栏加编辑器。

<p align="center"><img src="docs/media/wide.png" width="760" alt="宽屏布局"></p>

## 页面

| 页面 | 用途 |
|---|---|
| 首页 | 时间线 / 日历切换，搜索并高亮结果，同步状态 |
| 编辑 | 标题、日期、心情；格式工具栏（宽屏在顶部，手机在键盘上方）；插入图片；“已合并”提示 |
| 导入 | 选文件 / 文件夹 / 拖放 → 预览（筛选、批量操作、每条可选新建 / 追加 / 跳过）→ 完成，可撤销，有导入历史 |
| 同步设置 | 选同步方式 → 填账号 → 创建或加入加密日记库 → 保存恢复码 |
| 设置 | 同步状态与设备，外观，应用锁，导入 / 导出 / 回收站入口 |
| 回收站 | 恢复或彻底删除 |
| 锁屏 | PIN 键盘 |

## 架构

```
┌──────────── UI（Svelte 5 + TipTap/ProseMirror，所有平台共用） ────────────┐
│ loro-prosemirror 把编辑器状态绑定到 LoroDoc；只往 core 推送增量 update     │
└───────────────┬──────────────────────────────────────────────────────────┘
                │ Tauri IPC（Android/Windows） / HTTP（开发 & Web 预览）
┌───────────────▼──────────── diary-core（Rust） ──────────────────────────┐
│ doc.rs     日记文档结构（与 loro-prosemirror 兼容）、索引提取                 │
│ store.rs   SQLite：条目索引、FTS5 全文搜索（中文二元分词）、图片 blob、同步游标  │
│ crypto.rs  Argon2id 派生密钥 → XChaCha20-Poly1305；恢复码；文件名 HMAC 化      │
│ sync.rs    每台设备一条只追加日志 + 定期快照；“哑存储”上无锁并发               │
│ remote/    文件夹 / WebDAV / Google Drive 适配器                             │
│ importer/  编码探测、日期识别、切分、去重、Day One、EXIF                       │
│ export.rs  Markdown zip                                                     │
└──────────────────────────────────────────────────────────────────────────┘
```

远端目录结构（文件全部是密文）：

```
vault.json                       KDF 参数 + 被密码/恢复码包裹的主密钥
devices/<dev>/head.bin           该设备的最新序号与快照位置
devices/<dev>/log/<seq>.bin      增量包（多篇日记的 Loro update）
devices/<dev>/snap/<seq>.bin     压缩后的全量快照（新设备从这里起步）
blobs/<hmac>                     图片
```

设计要点：

- **普通网盘就够用**：每台设备只写自己的目录、读别人的目录，所以 WebDAV 和网盘不需要锁或原子比较交换。如果整个数据目录被复制到另一台机器（克隆），程序会检测到并自动换一个设备 ID。
- **一个核心，多个外壳**：所有逻辑都在 Rust crate `crates/core` 里。设备上由 Tauri 通过 IPC 调用；`crates/devserver` 把同一套接口以 HTTP 暴露出来，供浏览器开发和测试使用。
- **全程 CRDT**：编辑器从不发送整篇文档，只推送 Loro 增量；远端的改动通过同一个绑定流回正在打开的编辑器。
- **体积小**：release APK 约 7MB（原生库压缩存放）。

## 技术栈

| | |
|---|---|
| 核心 | Rust · Loro 1.16（CRDT） · rusqlite 0.37（内置 SQLite、FTS5） |
| 加密 | argon2 0.5 · chacha20poly1305 0.10 · hmac / sha2 · blake3 |
| 网络 | ureq 2（WebDAV、Google Drive REST） |
| 导入 | encoding_rs · chardetng · zip 2 · imagesize |
| 界面 | Svelte 5（runes） · TipTap 3 / ProseMirror · loro-prosemirror · ThumbHash |
| 外壳 | Tauri 2（Android、Windows） |
| 构建 | Vite 8 · TypeScript 5.9 · Android compileSdk 36 / minSdk 24 · JDK 17 |
| 测试 | `cargo test`（单元 + 同步收敛） · Playwright 双设备浏览器端到端测试 |

## 构建

需要 Rust 1.80+、Node 20+。

```bash
npm install
cargo run -p diary-devserver -- .devdata 8787   # Rust core 以 HTTP 形式运行
npm run dev                                      # http://127.0.0.1:5173
cargo test -p diary-core                         # 单元 + 集成测试
npm run check                                    # svelte-check 类型检查
# 浏览器端到端测试（双实例同步、并发合并、导入、PIN 锁）见 tests/e2e/README.md
# README 里的预览 GIF 由 tests/preview/record.cjs 从运行中的应用录制
```

Android（需要 `ANDROID_HOME`、`NDK_HOME`、`JAVA_HOME`=17，以及 `rustup target add aarch64-linux-android`）：

```bash
npx tauri android build --apk --target aarch64
# 产物：src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

release 签名读取 `src-tauri/gen/android/keystore.properties`（已 gitignore），字段为 `storeFile`、`storePassword`、`keyAlias`、`keyPassword`。

应用图标是手绘的 SVG，源文件和渲染脚本在 [`design/icon`](design/icon)。

## 同步配置

| 方式 | 说明 |
|---|---|
| WebDAV | 推荐。坚果云要在网页版「账户信息 → 安全选项」里生成应用密码，地址形如 `https://dav.jianguoyun.com/dav/Diary/` |
| Google Drive | 为了不经过任何第三方服务器，需要你自己在 Google Cloud Console 创建「桌面应用」类型的 OAuth 客户端并启用 Drive API，然后在 App 里填入 Client ID / Secret，在浏览器里授权（回环地址回调） |
| 文件夹 | 由 Syncthing / OneDrive / Dropbox 客户端负责传输。桌面端最方便；Android 上目前只能用 App 有权限访问的路径 |

第一台设备会创建加密日记库并给出**恢复码**；其他设备输入同步密码即可加入。

## 已知限制

- Google Drive 适配器已实现，但还没用真实账号验证过；WebDAV 和文件夹同步已有自动化测试。
- HEIC 照片能否显示，取决于系统 WebView。
- 导入大压缩包时会整体读入内存。
- 应用锁只在界面层生效，本机数据库没有静态加密（依赖 Android 应用沙箱）。网盘上的数据始终是加密的。
- 计划中：Windows 安装包，OneDrive / Dropbox / S3 直连，局域网 P2P，历史版本，Android 文件夹选择器（SAF）；之后是 Web PWA 和广域网 P2P。

## 分支

- `main`：NKNote 3，用 Rust + Tauri 重写（当前分支）。
- `legacy`：NKNote 1–2，Kotlin / Jetpack Compose 版本（最后一个版本是 [v2.0.0](https://github.com/Evanscery/NKNote/releases/tag/v2.0.0)），仅保留历史，不再开发。
- `master`：最早的入门版代码，保留作历史。

## 许可

个人 / 学习项目。
