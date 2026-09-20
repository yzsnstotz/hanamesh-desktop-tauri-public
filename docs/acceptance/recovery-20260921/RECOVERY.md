# O4 rc.3 本机回收（2026-09-21，本机 session，独立于交付方证据）

判定对象：`v0.1.0-rc.3` = commit `8996e70b`（tag 已从 `a16213f2` 移到此 commit，包含 rc.20 链 + 应用库 registry/allowPrerelease 覆盖）。交付方原始证据在 `../o4-20260920/rc3/`，本目录只放本机重跑的输出。

| 项 | 本机结果 | 证据 |
|---|---|---|
| 五份离线 tgz 字节 = 各仓 artifacts = 本机 registry `latest` | 一致（core rc.20 `b54e883f…`、app-host rc.18 `59bfe7f8…`、usage rc.6 `c725f36d…`、lib-provision rc.1 `386d5736…`、zod 4.5.4 `51f51d88…`；sha512 integrity 与 verdaccio 一致） | 本机 `shasum` / `openssl dgst -sha512` 对照 |
| `.app` 主可执行 SHA-256 | `52c0cfa954eefcf67038a0aa03f425fd20671f5a40bd40e16af0be4ff6cd92f6`（与 RESULTS.md 一致） | `/private/tmp/hm-o4-rc3-cargo-target/release/bundle/macos/HanaMesh.app` |
| `cargo test --lib` | 584/584 | `tests-summary.txt`（独立 target dir） |
| `test/o4-stage2-contract.test.py` / `test/o4-scripts.test.sh` | 7/7 / PASS | 同上 |
| P-06 完全断网首装到首页 | PASS（`REAL_TAURI` + AX）：`O4_OFFLINE=1`，只经 `scripts/o4/launch.sh built`，全新隔离 HOME 路径含空格与 CJK（`…/o4 回收 路径/`）；随包 Node / runtime / pnpm 与五份 tgz 全部 `INSTALL_SPACE_CHECK_PASSED` + `Download integrity verified`；向导默认勾选 core → 点 Install → `Preinstall plugins installed successfully: ["hanamesh-core"]` → 65/65 client modules ready → Internal Testing Notice → Configure later → 首页出现「应用库 / 打开 HanaMesh 设置」 | `launch-offline.log` |
| P-02 设置三段 | PASS（AX）：设备身份（离线时注册失败 `CORE_UPSTREAM_UNAVAILABLE`，符合断网预期）/ 数据授权 / 账号「去网站绑定」/ 贡献 / 组件「使用记录：已安装 0.2.0-rc.6」「应用容器：已安装 0.1.0-rc.18」/ 关于「hanamesh-core 0.2.0-rc.20 · DSH >=0.1.5-alpha.1 <0.2.0」 | `SETTINGS_AX.txt` |
| 真实 `~/.dsh`、`~/.dsh.dev`、旧 App Support 三路径 | 前后各 27,085 条 (path,size,mtime) 记录，`cmp` 0 差异 | 本机快照 sha `111eb4aa…5388a88` |
| 端口 | DSH 固定在 `34580`（`config/constants.rs` `DSH_PORT`；`launch.sh` 的 `HANAMESH_PORT` 只是记录值，不改端口），未触碰 3080 | `lsof` |
| 应用库 registry 覆盖 | 本机未重跑（交付方 `LIBRARY_INSTALL_AX.txt` 为 REAL_TAURI 证据；584 个 Rust 测试含 `hanamesh_overlay` 4 个覆盖测试） | NOT_RERUN |

观察（非阻塞）：对壳进程直接 `SIGTERM` 时随包 DSH 子进程（`--port 34580`）会残留，需单独 kill；用户从菜单正常退出不在本次范围。

结论：🧪 DELIVERED 成立；push 授权已给（模块仓 push 已授权），本次推 `main` + `v0.1.0-rc.3`。ACCEPTED 仍由用户在 `.app` 上亲跑。
