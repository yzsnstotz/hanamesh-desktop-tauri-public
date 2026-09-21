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
core rc.29, usage rc.6, app-host rc.27, lib-provision rc.1, and Zod 4.5.4, and
adds bounded download failures, proxy passthrough, and pre-install disk checks.
The generated runtime archives are ignored from Git and are reproduced from the
checked-in lock file with SHA-256 verification.

The release app is approximately 314 MiB on macOS because it carries Node,
the pinned HanaMesh DSH runtime, and pnpm. No upstream update/release endpoint
was restored, and `LICENSE` plus `LICENSE.details` remain byte-for-byte
unchanged.

## HanaMesh library install overrides

The shell reads two optional values from the HanaMesh DSH settings file
(`$DSH_HOME/settings.yaml`; release default `~/.hanamesh/settings.yaml`) before
regenerating the app-host launch overlay:

```yaml
hanamesh:
  library:
    registry: http://127.0.0.1:4873
    allowPrerelease: true
```

- `hanamesh.library.registry` accepts only a valid `http` or `https` URL. Its
  default, and the fallback for invalid values, is
  `https://registry.npmjs.org`.
- `hanamesh.library.allowPrerelease` accepts only a YAML boolean. Its default,
  and the fallback for invalid values, is `false`.

These settings change only application-package lookup. Runtime archives may
continue to use a verified `file:` source and remain protected by their pinned
SHA-256 values.

For a valid registry override, the shell also maintains a marked
`HANAMESH LIBRARY REGISTRY` block in the active profile's `.npmrc`. This passes
the same registry to the DSH/pnpm install subprocess that app-host invokes.
Removing or invalidating the setting removes only that marked block; unrelated
`.npmrc` content is preserved.

App-host deliberately restricts subprocess `PATH` to the configured Node
directory plus system bins. Before launch, the shell therefore copies its own
generated pnpm launcher beside the bundled Node (`pnpm` on macOS/Linux;
`pnpm.cmd` and `pnpm.ps1` on Windows). It also reads the profile's current
pnpm store from `.modules.yaml` and pins that store inside the copied launcher,
because app-host intentionally strips ambient pnpm environment variables. The
launcher still resolves only the shell-managed bundled pnpm and does not probe
an arbitrary host runtime. The configured DSH entry is likewise a shell-owned
ESM bridge: it restores the bundled Node directory with Node's platform-native
`path.delimiter` before importing the pinned DSH entry. This keeps pnpm
resolution valid on Windows even though app-host's rc.18 child `PATH` builder
uses POSIX separators internally.

The byte-exact app-host rc.18 tgz still contains upstream
`docs/PROVENANCE.json` metadata naming rc.12 / `PARTIAL` / `UNLICENSED`. That
embedded document is stale and is not a runtime input; the same archive's
`package.json` identifies rc.18 and MIT. HanaMesh records the inconsistency here
instead of rewriting the upstream tgz and invalidating its registered SHA-256.

## App-host overlay merges the profile patch

DSH applies a `--patch` entry's `config` by replacing the target plugin's whole
config. The shell's regenerated `shell/hanamesh-app-host.patch.yml` therefore
used to erase anything a user declared for `hanamesh-app-host` in
`profiles/<name>/cordis.patch.yml` (rc.8 finding, e.g.
`router.codingOauth.mode: file`). Since rc.9 the shell reads that profile patch
first (read-only, never rewritten), folds every `hanamesh-app-host` `config`
mapping it contains in order, and deep-merges its own keys (`frameAncestors`,
`nodeBinary`, `library.*`) over them. Shell keys always win; user keys the shell
does not own are written back verbatim. A missing, unparseable, or non-array
profile patch falls back to the bare shell overlay (with a warning in the shell
log). Bundle-composed defaults are not consulted; only the profile patch is.

## Browser-session auth and `--skip-auth`

Upstream dsh-tauri 0.15.5 already launched `dsh web` with `--skip-auth` (its
own `alpha_auth` patch adds the flag and sets `DSH_SKIP_AUTH=1`); HanaMesh did
not change this. With the flag, `dsh-client-connection`'s `authorizeIndex`
serves `/` with HTTP 200 and no `Set-Cookie`, and `requestRejection` never
returns 401. Third-party plugins that perform the launch-token → cookie
exchange themselves (e.g. `dsh-plugin-tether`, which requires a 303 with exactly
one `Set-Cookie`) log an exchange error under this shell; the error is benign
because no request is rejected for a missing cookie. Dropping `--skip-auth`
would require the shell to complete the `SameSite=Strict` cookie exchange from a
cross-site iframe, which upstream documented as not workable.
