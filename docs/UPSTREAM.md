# Upstream ledger

HanaMesh Desktop is a non-commercial fork of `dsh-tauri-desk/deepseek-harness-desktop` tag `v0.15.5`, commit `19179834e3effd8c3738af335e5c554e9437d44d`.

The upstream `LICENSE` and `LICENSE.details` files remain byte-for-byte unchanged. The additional terms in `LICENSE.details` apply: HanaMesh must **商业化前换基座或取得书面许可**.

## Rebase allowlist

- Product identity and copy: `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `README.md`, locale resources, icons.
- Runtime isolation: `src-tauri/src/config/`, `src-tauri/src/service/`, `src-tauri/src/bridge/`, `src-tauri/src/desktop/`, and matching frontend stores.
- Owned runtime and presets: `src-tauri/resources/hanamesh-runtime.lock.json`, `src-tauri/resources/preset-plugins.json`.
- Shell integration and security: Tauri capabilities, deep-link handling, updater configuration, window policy, tests, and O4 evidence/docs.
- Internal shell plugins under `packages/` are retained; only branding and the embedded dshmarket panel seam may change.

Any future upstream rebase must review `LICENSE.details`, rerun the contract tests, and update this allowlist to match the actual diff.

## Stage 2 retained fork surface

The `0.1.0-rc.3` candidate adds only HanaMesh-owned shell seams on top of the
same upstream base: bundled pinned runtime staging, a shell-generated app-host
overlay, preset plugin metadata, the strict `hanamesh://bound` ingress, and a
single iframe refresh bridge. It refreshes the offline first-party closure to
core rc.18, usage rc.6, app-host rc.17, lib-provision rc.1, and Zod 4.5.4, and
adds bounded download failures, proxy passthrough, and pre-install disk checks.
The generated runtime archives are ignored from Git and are reproduced from the
checked-in lock file with SHA-256 verification.

The release app is approximately 314 MiB on macOS because it carries Node,
the pinned HanaMesh DSH runtime, and pnpm. No upstream update/release endpoint
was restored, and `LICENSE` plus `LICENSE.details` remain byte-for-byte
unchanged.
