# 日记 · Diary

本地优先、端到端加密、无服务器同步的富文本日记。MVP 目标平台是 Android，Web 和 Windows 共用同一套界面。

- **富文本图文混排**：标题、粗/斜/下划线/删除线、引用、列表、待办、图片（自动压缩成 WebP，并带 ThumbHash 占位）。
- **零服务器同步**：数据放在你自己的 WebDAV（坚果云 / Nextcloud / 群晖）、Google Drive，或任意同步盘文件夹（Syncthing / OneDrive）。上传前全部加密，网盘方看不到正文、标题和图片。
- **自动合并冲突**：每篇日记是一个 Loro CRDT 文档。多台设备离线时同时编辑，联网后逐字合并，不丢内容，界面会提示“已合并”。
- **一键迁移**：可导入 txt（单篇/多篇）、md、zip（含图片和目录）、Day One JSON 和照片。自动识别日期、按日期拆分、处理 GBK 编码、检测重复与相似内容，导入前可以逐条确认，导入后可以撤销。
- **导出**：全部日记可导出为 Markdown + 图片的 zip。
- **应用锁**：可设 4–8 位 PIN，启动时或离开 1 分钟以上回来时需要输入。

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

远端目录结构如下，文件全部是密文：

```
vault.json                       KDF 参数 + 被密码/恢复码包裹的主密钥
devices/<dev>/head.bin           该设备的最新序号与快照位置
devices/<dev>/log/<seq>.bin      增量包（多篇日记的 Loro update）
devices/<dev>/snap/<seq>.bin     压缩后的全量快照（新设备从这里起步）
blobs/<hmac>                     图片（文件名是 HMAC，不泄露内容哈希）
```

每台设备只写自己的目录，读其他设备的目录，所以 WebDAV 和网盘不需要支持锁或原子比较交换。如果整个数据目录被复制到另一台机器（克隆），程序会检测到并自动换一个设备 ID。

## 开发

需要 Rust 1.80+、Node 20+。

```bash
npm install
cargo run -p diary-devserver -- .devdata 8787   # Rust core 以 HTTP 形式运行
npm run dev                                      # http://127.0.0.1:5173
cargo test -p diary-core                         # 单元 + 集成测试（同步收敛、压缩、克隆检测、导入）
npm run check                                    # svelte-check 类型检查
# 浏览器端到端测试（双实例同步、并发合并、导入、PIN 锁……）见 tests/e2e/README.md
```

## Android 打包

```bash
# 需要 ANDROID_HOME / NDK_HOME / JAVA_HOME(17)，以及 rustup target aarch64-linux-android
npx tauri android build --apk --target aarch64
# 产物：src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

签名配置在 `src-tauri/gen/android/keystore.properties`（已 gitignore），字段为 `storeFile`、`storePassword`、`keyAlias`、`keyPassword`。

## 同步配置说明

| 方式 | 说明 |
|---|---|
| WebDAV | 推荐。坚果云要在网页版「账户信息 → 安全选项」里生成应用密码，地址形如 `https://dav.jianguoyun.com/dav/Diary/` |
| Google Drive | 为了不经过任何第三方服务器，需要你自己在 Google Cloud Console 创建「桌面应用」类型的 OAuth 客户端并启用 Drive API，然后在 App 里填 Client ID/Secret，用浏览器授权（回环地址回调） |
| 文件夹 | 交给 Syncthing / OneDrive / Dropbox 客户端同步。桌面端最方便；Android 上只能用 App 有权限的路径（SAF 文件夹选择器计划在 M2 加入） |

第一台设备会创建加密库，并给出**恢复码**；其他设备输入同步密码加入。忘记密码时，可以用恢复码重设密码。

## 已知限制（MVP）

- Google Drive 适配器已经实现，但还没用真实账号做端到端验证。WebDAV 和文件夹同步已有自动化测试。
- APK 只在构建层面验证过，尚未在真机或模拟器上跑过完整流程（构建机没有 KVM）。
- HEIC 照片能否显示取决于系统 WebView。
- 导入时，大压缩包会整体读入内存。
- 应用锁只是界面级的 PIN，本机数据库没有静态加密（依赖 Android 应用沙箱）。网盘上的数据始终是加密的。
- M2 规划：Windows 安装包、OneDrive/Dropbox/S3 直连、局域网 P2P、历史版本浏览、SAF 文件夹。M3 规划：Web PWA、iroh 广域网 P2P。
