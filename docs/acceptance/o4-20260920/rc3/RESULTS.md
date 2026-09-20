# O4 rc.3 回收结果

日期：2026-09-21（Asia/Tokyo）

## 构建与自动验证

```text
Node v24.13.1
pnpm 11.7.0
python3 test/o4-stage2-contract.test.py: 7/7 PASS
bash test/o4-scripts.test.sh: PASS
cargo test --lib: 584/584 PASS
tsc --noEmit: PASS
rustfmt --check（主要实现 `hanamesh_overlay.rs`）: PASS
git diff --check: PASS
pnpm tauri build --bundles app: PASS
```

release `.app`：`316M`；主可执行文件 25,579,328 bytes，SHA-256：
`52c0cfa954eefcf67038a0aa03f425fd20671f5a40bd40e16af0be4ff6cd92f6`。

## 五份离线 tgz

```text
b54e883fc4b223f75ac247b1bed9c2f20084ea25ba79e322ce41e316d7641a95  hanamesh-core-0.2.0-rc.20.tgz
c725f36da2f09bd363eea61405e3c05fae29ffb57af7ca4c174ce9ae1e0febef  hanamesh-usage-0.2.0-rc.6.tgz
59bfe7f805509ea0f3881c13687f6ee3e0519ba949b0ec5fe5a4bebb78f8f402  hanamesh-dsh-app-host-0.1.0-rc.18.tgz
386d57361ccc3c8578f54cad8137acc291dd72e01b3ff987e65dfaa716f2e0b0  hanamesh-lib-provision-0.1.0-rc.1.tgz
51f51d886af1428713bf52b4e795afa43e2b43956b8483c9a92590f4c5a7b296  zod-4.5.4.tgz
```

## P-02 / P-06

```text
launch entry: scripts/o4/launch.sh only
O4_OFFLINE=1
isolated path: /private/tmp/hm O4 rc3 用户路径 current
DSH: 65/65 client modules ready
REAL_UI home: 应用库 / 打开 HanaMesh 设置
REAL_UI settings: device / consent / account / contribution / components / about
components: hanamesh-usage 0.2.0-rc.6 / @hanamesh/dsh-app-host 0.1.0-rc.18
about: hanamesh-core 0.2.0-rc.20
```

可独立复核的最终 accessibility 摘录见 `HOME_AX.txt` 与 `SETTINGS_AX.txt`。

实际 profile 安装 manifest：core rc.20、usage rc.6、app-host rc.18、
lib-provision rc.1、Zod 4.5.4。Node/runtime/pnpm 与五份 tgz 均在安装前输出
`INSTALL_SPACE_CHECK_PASSED`。

真实三路径快照：before/after 各 55,521 行，SHA-256 均为
`0978a7a3e98c530cd6b4c2edfafe3783a60f77c1e0b4b022478a22bcd3b5815d`，
差异 0。未使用 3080。

## 应用库安装覆盖

隔离 settings 设 `hanamesh.library.registry: http://127.0.0.1:4873` 与
`hanamesh.library.allowPrerelease: true` 后，通过应用库安装
`@hanamesh/app-vibe-trading@0.1.0-rc.15`，包内 `file:` 运行时归档完成 provision；
`library.install-done` 返回 `restart-required`，REAL_UI 显示“已安装，重启 DSH 后可打开”。

## PLAT / ENV-SIM

- PLAT：macOS arm64 PASS；macOS x64、Windows x64、Linux x64、
  Linux arm64 / Windows arm64 均 NOT_RUN（`ENV-MACHINES`）。
- ENV-SIM-01：含空格与 CJK 的隔离 HOME 启动，PASS。
- ENV-SIM-02：连续无进度 idle timeout 20 s（≤ 30 s）、持续慢速传输可超过该时长、可操作错误文案，行为测试 PASS。
- ENV-SIM-03：正常 `HTTPS_PROXY` 保留、offline proxy 覆盖，PASS。
- ENV-SIM-04：安装前展开大小两倍磁盘检查，单测与 REAL_TAURI 日志 PASS。
- ENV-SIM-05：`process.platform` 的 Windows / macOS / Linux 分支齐全，SOURCE PASS。

独立审查补强：`.npmrc` 的受管段遇到缺失 / 重复边界时失败闭合，读取失败不覆盖，
写入采用同目录原子替换；DSH bridge 在 Node 内用平台分隔符恢复 bundled Node PATH。
