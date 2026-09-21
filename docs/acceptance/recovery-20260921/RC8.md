# rc.8（2026-09-21，本机）

rc.8 = rc.7 + 随包 core rc.25 / app-host rc.24。壳代码不变。
app-host rc.24（用户 2026-09-21 定：走 Router 的槽位，模型也在 Router 里选）：路由表加「模型」列——所路由供应商的模型下拉（网关 `/v1/models` / DSH Models 目录），「应用默认（gpt-5.5）」= 应用清单默认值；`POST /hanamesh/router/model`；自动路由行选了模型即成为同供应商的显式 grant。
证据：旧 profile（core rc.24）经首启向导「Update」原地升级到 rc.25 + app-host rc.24（`o4-rc8-launch.log`）；真实 DSH UI（壳随包 runtime，file 模式网关）路由表模型列截图 `rc8-routing-model-column.png`，选 gpt-5.5 → 手动指定，API 设 gpt-5.6-sol / 应用默认 各自生效；O4 契约 7/7；`.app` 主可执行 SHA-256 `12e2759c335c09bfed03aa7b929310d33ddb561605a265dfbd033bc4188b560d`。
壳侧发现（非阻塞，未修）：壳的 `--patch` 整体覆盖 app-host config，profile `cordis.patch.yml` 里对 app-host 的 `router` 等自定义段会被吃掉；用户实机 http 模式不受影响。
