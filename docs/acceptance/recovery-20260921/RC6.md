# rc.6（2026-09-21，本机）

rc.6 = rc.5 + 随包 core rc.23 / app-host rc.21（Router 自动路由；core「组件」行加支持依赖说明）。壳代码不变。
证据：旧 profile（core rc.22）经首启向导「Update」原地升级到 rc.23（`o4-rc6-launch.log`：`Preinstall plugins installed successfully: ["hanamesh-core"]`），deviceId 不变；O4 契约 7/7；`.app` 主可执行 SHA-256 `86d73b703b70400ebca7f94eb704046a67e90147bfec1b9c85c734d6d2c35a8a`。Router 网关自动路由的真实门需要装有 dsh-coding-subscription-oauth 且已登录的 profile，本机隔离 profile 未装该插件 → NOT_RUN，由用户实机验证。
