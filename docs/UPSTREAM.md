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
