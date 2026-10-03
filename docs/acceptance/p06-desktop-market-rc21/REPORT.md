# P06-DESKTOP-MARKET-01 · rc.21 candidate report

Status: **CANDIDATE_READY_FOR_INDEPENDENT_QUALITY** under the rev3 component card. This is not P06 product acceptance. The remaining WEB27 production catalog and ordinary default-handler path are explicit `NOT_RUN` composition gates.

## Identity and scope

| Item | Fixed value |
|---|---|
| Owning origin | `hanamesh-desktop-tauri` only |
| Branch | `codex/p06-desktop-market` |
| Baseline | `30197b49627d9086c3d1f2fcad257f2f0cb46574` |
| Source commit | `3d4a8c3a42b983e6146d0f0d122bca9f4c6bafc6` |
| Source tree | `4238f31069578594849df0dee3560e7f286e6524` |
| Desktop version | `0.1.0-rc.21` |
| AppHost45 input | SHA256 `afc35169eaa90d81112643e1417f7a2463a7366975527a1f78e32725dcc91e5a` |
| Core49 input | SHA256 `ebc2f1eaa8a211a2427599cf4e348392d16f50c5de3f833388ff7db2c29fc781` |

The shell parses only `hanamesh://market?package=<encoded npm name>`, retains the latest valid target, and delivers only to the current shell-owned DSH process generation and port. Delivery is loopback `POST /hanamesh/library/target` with Host, Origin and `x-hanamesh-client`, no proxy or redirect. The pending target clears only after a matching 202 receipt. The shell exposes localized retained-target and retry states, including when its Webview shows a service error. The existing `bound` and `restart` routes remain. No new dependency or product config item was added.

The default preset replaces the previous shipped Core46/AppHost41 artifacts with fixed Core49/AppHost45 and keeps Usage10. The root DSH bundle remains only `hanamesh-core`; Usage and AppHost are in its frozen closure. There is no second root loader. The runtime source files, localizations, test and resource manifest are in the source commit above.

## Raw evidence locations

- Phase 1 isolated channel: `$HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-phase1/家 market/raw/`
- Phase 2 default preset native gate: `$HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-phase2/default-core/raw/`
- Replayed RED/GREEN, build and regression logs: phase 2 `raw/gates/`
- Built candidates: `/Volumes/hm-p06-cargo/target/release/bundle/macos/HanaMesh.app` and `/Volumes/hm-p06-cargo/target/release/bundle/macos/HanaMesh P06.app`

The `raw/candidate-build-identity.json` records both Info.plist identities, executable SHA256 values, preset SHA256 and all five embedded tgz SHA256 values. The normal app has bundle ID `com.hanamesh.desktop`, executable SHA256 `3e44545c8928998373f4386476d166b1fec299c984623f4e0161dec468280afb`. The test app was built from the same source with a **build-config identifier override** `com.hanamesh.desktop.p06`, executable SHA256 `9776a917a75793f407f1132fa5ab920a601c62483ba55e4ad925d104f7253777`. Both have the identical preset digest `6229be46f6b92f5de014b3f91a725b74733ffdc390952e107397decebb96f1c7` and identical Core49/AppHost45/Usage10/support-package digests. The override was not made by editing Info.plist after build. The normal app was built and hashed, not launched while P05 held its single-instance identity.

## RED → GREEN and package gates

| Gate | Result | Original receipt |
|---|---|---|
| New parser, process-generation, rejection and port guards on old logic | RED before implementation | `raw/gates/red-test.log`, `process-red.log`, `port-red.log`, `reject-red.log` |
| Focused corrections | GREEN | `raw/gates/green-test*.log` |
| Node24 TypeScript strict check | PASS, exit 0 | `raw/gates/typecheck-phase2-final.log` |
| Vitest complete run | PASS, 76 files, 630/630 | `raw/gates/vitest-phase2-final-canonical-tmp.log` |
| Rust complete lib run | PASS, 604/604 | `raw/gates/rust-phase2-final-green.log` |
| Frontend production build | PASS, exit 0 | `raw/gates/frontend-build-phase2-final.log` |
| O4 packaged-runtime contract | PASS, 9/9 | `raw/gates/o4-stage2-phase2-final.log` |
| Default and `.p06` macOS `.app` build | PASS, exit 0 each | `raw/gates/tauri-build-phase2-default.log`, `tauri-build-phase2-override.log` |
| `cargo fmt --all --check`, `git diff --check` | PASS, exit 0 | `raw/gates/cargo-fmt-check.log`; command exit recorded at closeout |

Two initial complete regressions are retained as failures, then resolved without weakening assertions. `vitest-phase2-final.log` failed 2 worktree tests because macOS returned `/private/var/...` while the test-created `TMPDIR` path was `/var/...`; rerunning with a canonical `/Volumes/hm-p06-cargo/tmp-vitest/` gave 630/630. `rust-phase2-final.log` failed one frozen-closure test still expecting shipped Core46/AppHost41; the test now expects Core49/AppHost45 and asserts 46–48 upgrade while 49/50 do not downgrade. `rust-phase2-final-green.log` gives 604/604. There is no remaining failing test.

## REAL_HOST / REAL_UI: isolated native app

Phase 1 used a new release-app profile without Core/Usage/AppHost41, installed the fixed AppHost45 and required lib-provision, and verified the nested market UI with `tauri://localhost` frame allowance. `phase1-final-gate.json` proves target reception and no target-specific installation; `phase1-dsh-pet-visible.png`, `phase1-hot-last-market.png`, cold/failure AX receipts, negative-dispatch JSON and `catalog-upstream-node-compare.json` are the original receipts. The current upstream long-query catalog returned 503, mapped by AppHost to 502; the UI showed `CATALOG_HTTP_ERROR`. This was not recorded as found or missing. All phase 1 owned app/DSH/guard processes were stopped.

Phase 2 used a **new** HOME/DSH_HOME and port 34640, with first-run preset UI showing Core checked by default (`preset-default.ax.txt/.png`). Only a local shell port and harmless settings were preseeded; plugin files were installed by the candidate app. The resulting root `profiles/web` has exactly one `hanamesh-core` bundle and no root Usage/AppHost entries (`loader-closure.json`). Its pinned tgz files match Core49, AppHost45, Usage10, lib-provision rc1 and Zod digests in `candidate-build-identity.json`. The Core settings UI showed `hanamesh-core 0.2.0-rc.49`, Usage `0.2.0-rc.10`, AppHost `0.1.0-rc.45`, and install/open/use/uninstall contribution counters at 0 (`core49-health.ax.txt/.png`). This is a local health and closure check, not proof of account/provider/production state.

The test app PID 73847 owned DSH PID 74458 on 127.0.0.1:34640. The same instance returned 202 for a direct `--skip-auth` target POST (`http-target.headers/.body`). An OS `open -a <absolute candidate .app> hanamesh://market?package=dsh-pet` then reached that app, showed the shell handoff status, and the real Market tab showed the exact `dsh-pet` card and its **unpressed** Install button (`market-found.ax.txt`, `market-found-visible.png`). No `dsh-pet` dependency was added to the profile. The OS 200-character scoped name had raw URL length 230 bytes and open exit 0 (`scoped200-open.json`); the real Market UI showed **“目录暂不可读” / `CATALOG_HTTP_ERROR`** (`scoped200-catalog-unavailable.ax.txt/.png`). Its found/missing outcome is deferred to WEB27 production catalog recovery.

The owned DSH PID 74458 was terminated. The shell displayed Chinese “本机应用库交接失败，目标仍保留。请重试” (`failure-zh.ax.txt`), retained the target, restarted to owned PID 76786 and delivered on user retry (`failure-recovered.ax.txt`). The equivalent English failed/retry view was previously captured in phase 1. Two hot links 70 ms apart finished at `p06-nonexistent-market-test`, and the Market UI showed that final search and a real missing result (`hot-last-wins.json/.ax.txt/.png`). A new cold OS `open -a` launch started candidate PID 86701 and owned DSH PID 86736 on 34640; before readiness the shell visibly retained `dsh-pet`, and the user retry after readiness delivered (`cold-before-retry.ax.txt` and redacted app log). No automatic retry is claimed or required.

Native `hanamesh://bound?state=opaque` was accepted without replacing the DSH process (`bound-native.json`). Native `hanamesh://restart?from=market` was accepted and restarted owned DSH 76786 → 84769 on 34640 (`restart-native.json`). `201` and `214` character legal names displayed `TARGET_SEARCH_UNSUPPORTED` with no accepted target; `215`, extra-query canary, malformed percent encoding and a 626-byte raw URL were rejected (`invalid-201.json`, `negative-links.json`, `invalid-link-visible.ax.txt`). The app log contains generic accept/unsupported/reject codes, no complete market URL or query canary. The three local `?token=` occurrences in the app log were redacted after the process stopped; `redaction-receipt.json` records the original/redacted SHA256 values and count. No cookie or credential value is in the report or committed tree.

## Default handler and closeout boundaries

Read-only LaunchServices checks before/after phase 2 showed the ordinary `hanamesh://` default handler remains `com.hanamesh.desktop` at `/Applications/HanaMesh.app` (`default-handler-during.json`, `cleanup-final.json`). P05 retained PID 34526 and port 34815; the phase 2 app/DSH PIDs and 34640 were stopped. One incidental second `.p06` process PID 73905 was created while binding the UI app by bundle ID, was immediately terminated, and never owned the gate port. All subsequent UI binding used the explicit candidate `.app` path. The temporary store-only `.npmrc` and `pnpm-workspace.yaml` store override were removed before commit; neither contained credentials nor entered the source commit.

The explicit `open -a <isolated .app>` gate proves dispatch to that build-config-isolated candidate. It does **not** prove bare `open hanamesh://...`, browser/website clicks or the default handler while P05 is active. Those remain `NOT_RUN`. The real 200-character found/missing market result is also `NOT_RUN` until WEB27 production catalog readback; current truth is visible `CATALOG_HTTP_ERROR`. P06 product integration and user `ACCEPTED` remain `UNPROVEN` / `NOT_RUN`. The next step is independent DESKTOP spec and quality review, then WEB27 and the subsequent composition gates.
