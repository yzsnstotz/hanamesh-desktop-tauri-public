# O4 Stage 2 原始结果摘录

日期：2026-09-20（Asia/Tokyo）

## 自动验证

```text
python3 test/o4-stage2-contract.test.py
Ran 4 tests in 0.001s — OK

vitest hanamesh-bound.test.ts apply.test.ts
Test Files 2 passed (2)
Tests 5 passed (5)

cargo test accepts_only_the_frozen_bound_shape
1 passed; 0 failed

cargo test hanamesh_overlay
2 passed; 0 failed

tsc --noEmit
exit 0

pnpm tauri build --bundles app
Finished 1 bundle: HanaMesh.app
```

## REAL_TAURI / REAL_UI

```text
offline bundled install:
Using bundled runtime asset: node-v24.13.1-darwin-arm64.tar.gz
Download integrity verified for task 1
Using bundled runtime asset: hanamesh-dsh-runtime-0.1.0-rc.3.tgz
Download integrity verified for task 2
Using bundled runtime asset: pnpm-11.7.0.tgz
Download integrity verified for task 3
Harness process started successfully: port=34580
health check passed: healthy - 63/63 client modules ready

core + tether + coding OAuth installed:
hanamesh-core 0.2.0-rc.16 (localhost fixture registry)
dsh-plugin-tether 0.1.14 (public npm)
dsh-coding-subscription-oauth 0.8.5 (public npm)
Harness process started successfully: port=34580
health check passed: healthy - 66/66 client modules ready

dshmarket installed from localhost fixture registry:
dshmarket 1.47.0
health check passed: healthy - 66/66 client modules ready
```

UI 可访问性树核验到以下文本：

```text
应用库
打开 HanaMesh 设置
设备身份
数据授权
绑定状态：未绑定
本设备贡献累计
使用记录：已安装 0.2.0-rc.5
应用容器：已安装 0.1.0-rc.16
hanamesh-core 0.2.0-rc.16
https://market.hanamesh.com/catalog-source.json
已启用
HanaMesh Vibe Trading
我的电脑
Accounts & Models
```

## 已关闭的阻塞

```text
原 rc.2 候选错误地探测了不存在的 hanamesh-tether / hanamesh-coding-oauth。
冻结路线与 npm 真件分别为 dsh-plugin-tether@0.1.14、
dsh-coding-subscription-oauth@0.8.5；两者安装成功并在 REAL_TAURI 出现。

POST /api/hanamesh/core/refresh -> 200
open -a HanaMesh.app 'hanamesh://bound?source=o4-rc16-acceptance' -> exit 0
desktop.log -> HANAMESH_BOUND_ACCEPTED
```

`hanamesh-core@0.2.0-rc.16` 的回归测试先复现 404，再验证显式刷新绕过
60 秒缓存、发出第二次贡献请求并把最新 `bound` 投影进公开状态。tgz SHA-256：
`f967197fecc5c4383b7744a5a39e9b5980617458f305ae224805322576213053`。

## 真实路径零写入

```text
before lines: 54991
after lines:  54991
before SHA-256: 8f73b1da7c612019b8bc9fa6d81718eff6e541cc3ff19032e523e69f50049be1
after SHA-256:  8f73b1da7c612019b8bc9fa6d81718eff6e541cc3ff19032e523e69f50049be1
cmp exit: 0
```
