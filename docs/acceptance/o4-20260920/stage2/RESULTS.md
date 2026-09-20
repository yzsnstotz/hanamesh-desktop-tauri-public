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

core installed from localhost fixture registry:
hanamesh-core 0.2.0-rc.15
Harness process started successfully: port=34580
health check passed: healthy - 65/65 client modules ready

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
hanamesh-core 0.2.0-rc.15
https://market.hanamesh.com/catalog-source.json
已启用
HanaMesh Vibe Trading
```

## 阻塞复现

```text
GET http://127.0.0.1:4873/hanamesh-tether -> 404
GET http://127.0.0.1:4873/hanamesh-coding-oauth -> 404
GET https://registry.npmjs.org/hanamesh-tether -> 404
GET https://registry.npmjs.org/hanamesh-coding-oauth -> 404

open -a HanaMesh.app 'hanamesh://bound?source=o4-acceptance' -> exit 0
desktop.log -> HANAMESH_BOUND_ACCEPTED
POST /api/hanamesh/core/refresh -> 404, body: not found
POST /api/hanamesh/core/health/recheck with same-origin headers -> 200
```

安装包 `hanamesh-core@0.2.0-rc.15/lib/routes.js` 的路由集合只有：
`state`、`consent`、`device/register`、`health`、`health/recheck`、
`open-external`、`bind-link`、`diagnostics`；没有冻结要求的 `refresh`。

## 真实路径零写入

```text
before lines: 54991
after lines:  54991
before SHA-256: 8f73b1da7c612019b8bc9fa6d81718eff6e541cc3ff19032e523e69f50049be1
after SHA-256:  8f73b1da7c612019b8bc9fa6d81718eff6e541cc3ff19032e523e69f50049be1
cmp exit: 0
```
