# rc.5（2026-09-21，本机）

两个用户实机问题，均修在正确的层：

1. **应用库打开应用空白**（rc.4 + Vibe）。根因在 app-host 网关与壳的组合（三条，全部由真实 WKWebView 请求头证实，见 `hanamesh-plugin-app-host/docs/acceptance/recovery-20260921/RC20-EMBEDDED-WEBVIEW.md`）：第三方 cookie 被丢、引导 303 的 `no-referrer` 吃掉 Referer、`frame-ancestors` 未包含壳自身 origin。壳侧改动：overlay 写入 `frameAncestors: [tauri://localhost]`（Windows `http://tauri.localhost`；debug 加 `http://localhost:1420`）；随包闭包换 core rc.22 / app-host rc.20。
2. **随包套件无升级路径**：换了随包 tgz 的新版本壳启动时，旧 profile 仍钉着上一版 core，首启向导只显示「Installed」，用户拿不到新链。rc.5：随包预设若已装但 spec 不再指向本版随包 tgz → 报 `outdated`（向导显示「Update」并默认勾选），走原有随包安装流程原地升级；deviceId 等 storage-domain 不动（实测 `dRVNdrz0…` 前后一致）。

证据（本机，隔离 HOME，含空格与 CJK 路径）：
- `rc5-offline-first-run.log`：`O4_OFFLINE=1` 全新首装，五包 `INSTALL_SPACE_CHECK_PASSED`（core rc.22 / usage rc.6 / app-host rc.20 / lib-provision rc.1 / zod 4.5.4），`Preinstall plugins installed successfully: ["hanamesh-core"]`，65/65；真实 `~/.dsh` 三路径 27,085 条前后 cmp 0；未用 3080。
- 旧 profile（core rc.21）→ 向导「Update」→ 一键升级到 rc.22，deviceId 不变。
- `tauri-vibe-open.png`：Tauri 窗口内 Vibe 渲染（AX 树含 `Good morning.`、`Balance a 3-stock portfolio`）。
- Rust 585/585（新增 outdated 判定测试）、O4 契约 7/7、shell PASS；`.app` 主可执行 SHA-256 `7080e2b15c65e5ce41814aa7306285d5fd8a4987d5b1fcc85d98379e10f29987`。

已知（非阻塞）：壳被强杀后应用运行时的 `.runtime.lock` 不回收（guardian `reclaimDead:false`），再次打开报 `DATA_ROOT_BUSY`，需要删锁；记 app-host 后续。
