# rc.4（2026-09-21 06:20 JST，本机）

**缺陷（rc.3 阻断级，用户在 `/Applications` 实机撞到）：** 应用库安装 Vibe 报「安装失败：ENOENT」。根因：rc.3 的 `hanamesh-dsh-bridge.mjs` 用 `import()` 载入固定 DSH 的 `bin.js`，而 `bin.js` 只在 `import.meta.main` 为真时才跑 CLI → `dsh plugin add` 静默退出 0、什么都没装 → app-host 读不到包的 `package.json` → ENOENT。本机复现：bridge `--version` 无输出退出 0，直接 `bin.js --version` 输出 `0.1.5-alpha.1`。

**修：** bridge 改为 `spawnSync(process.execPath, [bin.js, ...argv], {stdio:'inherit', env:{...env, PATH}})` 并透传退出码（`hanamesh_overlay.rs` `render_dsh_bridge`）。

**证据：** 同形 bridge 在隔离 rc.3 profile 上 `--version` → `0.1.5-alpha.1`；`plugin --profile tauri add --save-exact @hanamesh/app-vibe-trading@0.1.0-rc.15` → pnpm `Done`，`node_modules/@hanamesh/app-vibe-trading` 出现、`package.json` 精确钉 rc.15（本机 registry `127.0.0.1:4873` + `.npmrc` 受管段）。Rust 584/584（含新 bridge 断言）、O4 契约 7/7、shell PASS。release `.app` 主可执行 SHA-256 `9eacdd01b875b3c0c7e39d92520ed89ca0909a22e2dc0b3f3ac380ed82c8fc35`（`/private/tmp/hm-o4-rc4-cargo-target/…/HanaMesh.app`），已装到 `/Applications/HanaMesh.app`，启动后 `shell/hanamesh-dsh-bridge.mjs` 为新内容。未重跑完整 P-06 断网首装（rc.3 证据仍有效：本次只改 bridge 文本）；用户实机「应用库装 Vibe → restart-required」为 rc.4 的 REAL_UI 门。
