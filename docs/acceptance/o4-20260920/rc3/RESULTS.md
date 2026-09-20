# O4 rc.3 回收结果

日期：2026-09-20（Asia/Tokyo）

## 构建与自动验证

```text
Node v24.13.1
pnpm 11.7.0
python3 test/o4-stage2-contract.test.py: 6/6 PASS
bash test/o4-scripts.test.sh: PASS
cargo test --lib: 572/572 PASS
tsc --noEmit: PASS
rustfmt --check（仅三个改动 Rust 文件）: PASS
git diff --check: PASS
pnpm tauri build --bundles app: PASS
```

release `.app`：`316M`；主可执行文件 25,562,512 bytes，SHA-256：
`426982e1b8876ccbbf42dc038d872237893a0e52bb3d8633695590ddea6582f4`。

## 五份离线 tgz

```text
ba9055410792edaf05d8fb298f043b53354e0bb60b37934373c404ffc8a64fce  hanamesh-core-0.2.0-rc.18.tgz
c725f36da2f09bd363eea61405e3c05fae29ffb57af7ca4c174ce9ae1e0febef  hanamesh-usage-0.2.0-rc.6.tgz
008b5f729f4a0c677e0a2e0b760febdc9d14c2398cd8df04daa575813677cca9  hanamesh-dsh-app-host-0.1.0-rc.17.tgz
386d57361ccc3c8578f54cad8137acc291dd72e01b3ff987e65dfaa716f2e0b0  hanamesh-lib-provision-0.1.0-rc.1.tgz
51f51d886af1428713bf52b4e795afa43e2b43956b8483c9a92590f4c5a7b296  zod-4.5.4.tgz
```

## P-02 / P-06

```text
launch entry: scripts/o4/launch.sh only
O4_OFFLINE=1
isolated path: /private/tmp/hm O4 rc3 用户路径 final
DSH: 65/65 client modules ready
REAL_UI home: 应用库 / 打开 HanaMesh 设置
REAL_UI settings: device / consent / account / contribution / components / about
components: hanamesh-usage 0.2.0-rc.6 / @hanamesh/dsh-app-host 0.1.0-rc.17
about: hanamesh-core 0.2.0-rc.18
```

可独立复核的最终 accessibility 摘录见 `HOME_AX.txt` 与 `SETTINGS_AX.txt`。

实际 profile 安装 manifest：core rc.18、usage rc.6、app-host rc.17、
lib-provision rc.1、Zod 4.5.4。Node/runtime/pnpm 与五份 tgz 均在安装前输出
`INSTALL_SPACE_CHECK_PASSED`。

真实三路径快照：before/after 各 55,458 行，SHA-256 均为
`cd47a42de967b998c9631da8891834469a107cf80d6fb3ad06a6ee0742718053`，
`cmp` exit 0。未使用 3080/3081。

## PLAT / ENV-SIM

- PLAT：macOS arm64 PASS；macOS x64、Windows x64、Linux x64、
  Linux arm64 / Windows arm64 均 NOT_RUN（`ENV-MACHINES`）。
- ENV-SIM-01：含空格与 CJK 的隔离 HOME 启动，PASS。
- ENV-SIM-02：连续无进度 idle timeout 20 s（≤ 30 s）、持续慢速传输可超过该时长、可操作错误文案，行为测试 PASS。
- ENV-SIM-03：正常 `HTTPS_PROXY` 保留、offline proxy 覆盖，PASS。
- ENV-SIM-04：安装前展开大小两倍磁盘检查，单测与 REAL_TAURI 日志 PASS。
