# rc.7（2026-09-21，本机）

rc.7 = rc.6 + 随包 core rc.24 / app-host rc.23。壳代码不变。
app-host rc.22：「供应商」页压成两张表（来源目录 + 应用×槽位路由表，按应用行数增长），去掉网关开关与「应用自管」切换。
app-host rc.23：Router 不再替应用选模型（rc.21 取供应商模型列表第一项 → Vibe 被塞 `gpt-5.3-codex-spark` 的根因）；`{{model|默认}}` 落到应用清单默认值；无 `providers` 的派生槽位不自动路由、路由表不显示。
证据：旧 profile（core rc.23）经首启向导「Update」原地升级到 rc.24 + app-host rc.23（`o4-rc7-launch.log`）；真实 DSH UI 供应商页截图 `rc7-providers-page.png`（两张表，派生槽位 LANGCHAIN_* / OPENAI_BASE_URL 不出现）；`/hanamesh/router/plan?appId=vibe-trading` 派生槽位 `derived:true`；O4 契约 7/7；`.app` 主可执行 SHA-256 `d79d9f8746b8906c23b1de3e25f7ff1da2805bd8fd1a996a7ebf273fd2d605ab`。网关自动路由 + 默认模型 gpt-5.5 的真实门仍需装有 oauth 插件且已登录的 profile → 用户实机验证。
