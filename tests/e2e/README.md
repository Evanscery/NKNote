# 浏览器端到端测试

两个独立实例（A、B）通过“文件夹”同步方式共享一个加密库，覆盖以下流程：写作、格式、图片、心情、空草稿丢弃、导入（拆分、日期推断、去重）、中文搜索、日历、建库、恢复码、远端无明文、错误密码、加入、并发编辑实时合并、删除同步、PIN 锁、宽屏布局。

```bash
npm run build && cargo build -p diary-devserver
target/debug/diary-devserver /tmp/e2eA 18787 &
target/debug/diary-devserver /tmp/e2eB 18788 &
DIARY_API=http://127.0.0.1:18787 npx vite preview --port 14173 --strictPort &
DIARY_API=http://127.0.0.1:18788 npx vite preview --port 14174 --strictPort &
E2E_OUT=/tmp/e2e-out node tests/e2e/e2e.cjs     # 需要 playwright-core 和 chromium headless shell
```

每次运行前，两个实例的数据目录都必须为空。
