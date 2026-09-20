# O4 Stage 0 official v0.15.5 re-test

Date: 2026-09-20 (Asia/Tokyo)

## Result

**整改后复测（壳可在 fork 内修，继续阶段 1，并把修复置于阶段 3）。**

- R04: **FAIL / PARTIAL**. The marketplace seam, app library, app-host,
  gateway, and Vibe upstream all started in a real isolated Tauri run, but the
  embedded WKWebView was blank. `target=_blank` was therefore not runnable.
- R05: **PASS within observed scope**. The provisioned dedicated Node
  `v24.13.1` was used; no second shell/window was observed.
- R07: **MEASURED**. Five start-to-listener samples: median 6,977 ms, range
  6,223-8,889 ms. Repeated onboarding is an upstream baseline issue.
- R08: **MEASURED / DERIVED_FROM_REAL_TAURI**. See `metrics-summary.md`, the
  immutable `metrics.raw.csv`, and the reproducibly corrected `metrics.csv`.
- Isolation: **PASS**. Before/after metadata snapshots were byte-identical;
  see `snapshot-summary.md`.
- R03/R06: **NOT_RUN in this stage** under the user's narrowed Stage 0 scope;
  source and previously verified behavior remain reference evidence only.

This is not user acceptance. The maximum status remains `🧪 DELIVERED` only
after all frozen route stages and gates are complete.
