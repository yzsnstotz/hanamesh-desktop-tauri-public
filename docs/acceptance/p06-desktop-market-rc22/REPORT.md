# P06-DESKTOP-MARKET-01 · rc.22 readiness rework report

Status: **component candidate, awaiting independent QUALITY**. This report does not claim P06 product acceptance.

## Fixed source and boundary

- Owning origin: `hanamesh-desktop-tauri`; branch `codex/p06-desktop-market`.
- Preserved failed rc.21 source commit `3d4a8c3a42b983e6146d0f0d122bca9f4c6bafc6b` and report commit `b7eb44405ad4b0f4441d1d61d37f3cbff809e586`. The rc.21 normal and isolated apps were moved intact to `/Volumes/hm-p06-cargo/frozen-rc21/`; executable SHA256 values remain `3e44545c8928998373f4386476d166b1fec299c984623f4e0161dec468280afb` and `9776a917a75793f407f1132fa5ab920a601c62483ba55e4ad925d104f7253777`.
- rc.22 source commit `2cee879772c939f4daa4f9557116f836aaab02e3`, tree `024690a08e8eb6ad1900c2f3fb59b268ceac2dbc`. No new dependency, peer, vendor tgz, or product configuration item. No push, tag, merge, release, deployment, or `/Applications` replacement.
- Independent rc.21 failure: [`P06-DESKTOP-RC21-INDEPENDENT-QUALITY.md`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/P06-DESKTOP-RC21-INDEPENDENT-QUALITY.md). The previous retry command could POST when the owned DSH root was 200 but its client modules were not ready. rc.21 remains `FAIL`.

## RED → GREEN and code gates

The retry command now probes the **captured process port's client modules** with the same module readiness check used by the shell health path, then rereads the owned PID/port/generation before POST. A failed probe or generation change leaves the target with `unavailable` status. The existing matching 202 receipt and after-POST generation check remain. The loopback health client also disables redirects, as the target client already did.

| Gate | Result | Raw evidence |
|---|---|---|
| RED: root 200, module 404 | Old behavior POSTed once; new assertion failed | [`rc22-readiness-red-post.log`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-phase2/default-core/raw/gates/rc22-readiness-red-post.log) |
| GREEN: module 404 / module ready / generation changes during probe | 13/13 directed Rust tests pass; new cases assert POST 0 / POST 1 with 202 / old-port POST 0 | [`rc22-readiness-green.log`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-phase2/default-core/raw/gates/rc22-readiness-green.log) |
| Rust full regression | 607/607 pass | [`rust-full.log`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/gates/rust-full.log) |
| Node 24 Vitest | 630/630, 76/76 files pass | [`vitest-full-green.log`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/gates/vitest-full-green.log) |
| TypeScript, O4, frontend, two release app builds | `tsc --noEmit` pass; O4 9/9; frontend and both Tauri `.app` builds exit 0 | [`gates/`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/gates) |
| Source hygiene | `git diff --check` pass; temporary credential-free store `.npmrc` and `pnpm-workspace.yaml` override removed before commit | source commit above |

The first Vitest/typecheck attempt failed at pnpm's non-TTY store migration after its temporary store override had been removed; [`vitest-full.log`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/gates/vitest-full.log) and [`typecheck.log`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/gates/typecheck.log) retain that infrastructure attempt. Both were rerun green with the local temporary store configuration. No test assertion was changed to accommodate it.

## Package identity

Both apps are version `0.1.0-rc.22`; the isolated app uses `com.hanamesh.desktop.p06` in the **build configuration**, not a post-build plist edit. [`candidate-build-identity.json`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/candidate-build-identity.json) records Info.plist identities, executable SHA256 values and every embedded tgz SHA256. Its SHA256 is `d97e4fe9729b36f07471bb5a00089429999925a01d9cf5ff27eb6b1b2ebdd881`.

| App | Bundle ID | Executable SHA256 |
|---|---|---|
| `/Volumes/hm-p06-cargo/target/release/bundle/macos/HanaMesh.app` | `com.hanamesh.desktop` | `f275c9baf450c7cac4ae65561f1190c5692ca034d437818c95236572299acd28` |
| `/Volumes/hm-p06-cargo/target/release/bundle/macos/HanaMesh P06.app` | `com.hanamesh.desktop.p06` | `2d07ccc74a6f41a07b168c1bf66815881e79d95aa20244ffa31e4220bd110b2b` |

Both embed exactly the fixed Core49 (`ebc2f1ea…c781`), AppHost45 (`afc35169…e5a`), Usage10 (`c69c97a9…864e`), lib-provision rc.1 and Zod package digests in the JSON evidence. The new profile's root `package.json` has one Core loader and zero independent Usage/AppHost loaders; transitive vendor tgz files are counted separately in [`loader-closure.json`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/loader-closure.json).

## Isolated REAL_HOST / REAL_UI

The new HOME/DSH_HOME is [`native-rc22/home`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/home), with explicit port 34650 and scrubbed inherited environment. The first-run preset showed Core checked by default ([AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/preset-default.ax.txt), [screenshot]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/preset-default.png)); its Core UI reported Core49, Usage10, AppHost45 and contribution counters at zero. This is local component health, not provider/account validation.

- Candidate PID 36650 owned DSH PID 36916 on 127.0.0.1:34650 ([process receipt]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/native-owner-before.json)). `open -a <isolated candidate>` with `hanamesh://market?package=dsh-pet` produced shell handoff success and the exact `dsh-pet` Market card with its unpressed Install button ([AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/market-found.ax.txt), [visible screenshot]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/market-found-visible.png)). Same-instance direct target POST also returned genuine `202` ([headers]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/http-target.headers), [body]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/http-target.body)). No Install click and no `dsh-pet` profile dependency.
- The 200-character scoped package produced a 230-byte raw URL; `open -a` exit 0, shell handed off, and the real Market displayed `目录暂不可读` / `CATALOG_HTTP_ERROR` because the production catalog has not received WEB27 ([open receipt]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/scoped200-open.json), [AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/scoped200.ax.txt), [screenshot]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/scoped200-catalog-unavailable.png)). This is **not** a found/missing result.
- Killing only owned DSH 36916, then sending `dsh-pet`, displayed the shell's retained target and retry control ([AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/failure-target-retained.ax.txt), [screenshot]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/failure-target-retained.png)). The service restart created PID 37638; the user's retry delivered on that new generation ([AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/failure-recovered.ax.txt)). The module-unready root-200 / zero-POST condition is independently proven by the TCP unit test above; no artificial module outage was injected into the native DSH process.
- Native `201`/`214` legal names displayed `TARGET_SEARCH_UNSUPPORTED`; `215`, extra query and overlong raw URL displayed invalid-link rejection ([negative AX/JSON originals]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw)). `bound` kept PID 37638; `restart` replaced it with PID 38327 on 34650 ([bound]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/bound-native.json), [restart]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/restart-native.json)).
- A cold `open -a` with explicit scrubbed HOME/DSH_HOME launched candidate PID 38877, child DSH PID 38897, and displayed the successful shell handoff ([environment check]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/cold-env-check.json), [identity]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/cold-os-identity.json), [AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/cold-os-delivered.ax.txt)). Two hot OS links 70 ms apart left the second package `p06-second-rc22` in the real Market search ([dispatch]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/hot-last-wins.json), [Market AX]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/hot-last-wins-market.ax.txt)).

The app log was redacted after stop: three local `token=` values rewritten; the original/redacted SHA256 and checks for full market URL, extra-query canary and cookie values are in [`redaction-receipt.json`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/redaction-receipt.json). No token or cookie value is in this report or committed source.

## Remaining gates and cleanup

[`cleanup-final.json`]($HOME/work/projects/hanamesh/_deliveries/p06-public-consumer-20261003/native-rc22/raw/cleanup-final.json) confirms all candidate PIDs stopped, port 34650 clear, P05 app PID 34481 and DSH PID 34526/port 34815 unchanged, and `hanamesh://` default handler still `com.hanamesh.desktop` at `/Applications/HanaMesh.app`. Only explicit `open -a` dispatch was tested; bare scheme dispatch and website clicks remain `NOT_RUN`. The normal Bundle ID rc.22 app was built and hashed but never launched against P05's active singleton.

WEB27 production long-query readback and 200-character found/missing are `NOT_RUN`; production catalog currently returned `CATALOG_HTTP_ERROR`. P06 full composition, browser entry and user `ACCEPTED` remain `UNPROVEN` / `NOT_RUN`. Independent Desktop rc.22 QUALITY and PM admission are the next gates.
