# rc.9（2026-09-21，本机）

rc.9 = rc.8 + 壳三改 + 随包 core rc.27 / app-host rc.25。
壳：① `hanamesh-app-host.patch.yml` 深合并 profile `cordis.patch.yml` 的 app-host 段（壳键优先、未知键保留；真实门：自定义键 `routerNote: keep-me` 出现在壳生成的 patch 里）；② DSH 进程环境 `HANAMESH_SHELL=hanamesh-desktop/0.1.0-rc.9`（`ps eww` 实测）；③ tether 401 调查结论见 STATUS `TETHER-SKIP-AUTH`（`--skip-auth` 是上游行为，该行是误报，未改）。
随包：core rc.27（注册带设备标签 hostname/os/shell、绑定后显示 GitHub 账号名、重钉 app-host rc.25）、app-host rc.25（运行时锁死主接管）。
证据：旧 profile（core rc.25）经向导「Update」升到 rc.27 + app-host rc.25（`o4-rc9-launch.log`）；O4 契约 7/7；Rust 590/590；`.app` 主可执行 SHA-256 `5406fff360345fca3763651f892d69655bde4bca4470d6e7f720674406d91721`。
教训：隔离 profile 装有真实 dsh-coding-subscription-oauth 时，不能再往 DSH_HOME 放 file 模式的 `.coding-oauth-gateway.json` 假文件——oauth 插件会以「gateway key file is invalid」拒绝加载整个 DSH。
