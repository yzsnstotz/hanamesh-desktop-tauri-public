# O4 Stage 2 原始结果摘录

日期：2026-09-20（Asia/Tokyo）

## 自动验证

```text
python3 test/o4-stage2-contract.test.py
Ran 5 tests in 0.003s — OK

vitest plugin-resource-closure.test.ts hanamesh-bound.test.ts apply.test.ts
Test Files 3 passed (3)
Tests 8 passed (8)

cargo test --lib
567 passed; 0 failed

tsc --noEmit
exit 0

pnpm tauri build --bundles app
Finished 1 bundle: HanaMesh.app
```

## P06 完全断网首装闭合

```text
O4_OFFLINE=1
HOME=/private/tmp/hm-o4-offline-rc17-selfcontained/home
DSH_HOME=/private/tmp/hm-o4-offline-rc17-selfcontained/home/hanamesh-home
port=34581

Preinstall plugins installed successfully: ["hanamesh-core"]
Harness process started successfully: port=34581
health check passed: healthy - 65/65 client modules ready

profile dependencies:
hanamesh-core -> file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.17.tgz
@hanamesh/lib-provision -> file:./.hanamesh-bundles/hanamesh-lib-provision-0.1.0-rc.1.tgz
zod -> file:./.hanamesh-bundles/zod-4.5.4.tgz
profile bundles: hanamesh-core

installed package manifests:
hanamesh-core 0.2.0-rc.17
hanamesh-usage 0.2.0-rc.5
@hanamesh/dsh-app-host 0.1.0-rc.16
@hanamesh/lib-provision 0.1.0-rc.1
zod 4.5.4

registry.npmjs / ECONNREFUSED / NETWORK_ERROR / PREINSTALL_FAILED /
DANGLING_LINK_UNINSTALLING: 0 log matches
REAL_UI: 首页显示“应用库”与“打开 HanaMesh 设置”
```

34580 当时被另一个同任务的隔离实例占用，应用按既有端口愈合规则使用 34581；
验证后两个隔离 harness 均已关闭，34580、34581、3080、3081 均无监听。

`.app` 内五份离线 tgz 的 SHA-256：

```text
9a0089cba96c289dff810a84b55b00d938ba585194bf82edf56ce0fdb30d0deb  hanamesh-core-0.2.0-rc.17.tgz
d0e66da926174e5bf8843a850601fdd39225bb69dd9e0da60ef67935ce2575b4  hanamesh-usage-0.2.0-rc.5.tgz
2e890db4d1c4a96c362b140fe4cba02f7c5cb18ef4f00fe8b536735a266a3940  hanamesh-dsh-app-host-0.1.0-rc.16.tgz
386d57361ccc3c8578f54cad8137acc291dd72e01b3ff987e65dfaa716f2e0b0  hanamesh-lib-provision-0.1.0-rc.1.tgz
51f51d886af1428713bf52b4e795afa43e2b43956b8483c9a92590f4c5a7b296  zod-4.5.4.tgz
```

最终 rc.17 release `.app` 为 `316M`；可执行文件 25,512,032 bytes，SHA-256：
`fb4f788c061ab8cdb2d327a78f91e4371c20795a2edd1edb194564db566f835f`。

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
