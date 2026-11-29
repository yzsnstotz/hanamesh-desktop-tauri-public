# HanaMesh packaging

Desktop source is upstream DSH Tauri v0.33.0 (`0e94af32828ace6f7c0403b41986b91eb141229d`). Rust, renderer and built-in plugin implementations stay unchanged. DSH core selection and updates follow upstream; there is no added DSH version pin or runtime policy patch.

Use Node 24.13.1 and the repository pnpm 11.7.0. Prepare the standard built-in seed and then install the checked-in lock:

```sh
node packaging/hanamesh.mjs prepare
CI=true pnpm install --frozen-lockfile
HANAMESH_CHANNEL=staging node packaging/hanamesh.mjs build --bundles dmg
```

The packaging overlay uses Tauri's official `--config` merge to set application identity, application/NSIS/notification icons and permission descriptions. The frontend title/favicon are replaced only in generated `dist`. Individual Core, Market, Usage and Theme seed entries use their normal `dsh.bundle.patch` metadata through the original build-plugins script. The old aggregate seed is removed because it installs AppHost transitively. Staging replaces only the deployed Core API and website configuration. Every replacement checks its expected anchor and fails if upstream changes it.

The desktop profile activates `@hanamesh/brand-locales` as a separate built-in package through its own `dsh.bundle.patch`. The package adds the Korean, Vietnamese and Indonesian choices to the existing DSH selector. `verify-seeds` records this package separately in `localePack` and checks the four suite members in `seeds`. Before preparing an installer, lock the official Core, Market and language-pack releases and check the actual deployed resources.

AppHost is excluded from the dependency graph and seed profile without a compatibility switch. Packaging inspects the deployed package tree and rejects AppHost packages or dependency edges. It also rejects Core releases whose suite declaration still requires AppHost. The exact released inputs are Core 0.3.42, Market 0.2.0 and Brand locales 0.2.0. The desktop seed profile uses Core's four-member declaration without the old aggregate seed.

The build sets upstream's existing `DSH_DISTRO_MANAGED=1` compiler variable. This disables the desktop installer's update channel; it does not disable DSH core updates. The upstream UI may describe this as updating through the installation channel. About information retains upstream attribution and may query its release date; that is not an installer handoff. No update URL or executable bytes are patched. Runtime verification is required before distributing any package.

For development or smoke runs use an explicit empty isolated HOME and DSH_HOME, and keep logs/screenshots outside the repository. No account credentials, signing certificates, publishing or remote deployment are part of this wrapper. The wrapper does not register the retired `hanamesh://bound` or `hanamesh://restart` handlers.

Configuration references: [Tauri config](https://v2.tauri.app/reference/config/), [Tauri CLI](https://v2.tauri.app/reference/cli/). The distro switch is defined by this exact upstream revision in `apps/desktop/src-tauri/src/service/update/version.rs`.

To check renderer branding independently of seed deployment, build the upstream renderer with `CI=true pnpm --filter dsh-desktop build`, then run `node packaging/hanamesh.mjs brand`. This checks the expected generated title and copies the approved favicon; it does not validate seed deployment or native installers.

Seed versions use the existing workspace [pnpm catalog](https://pnpm.io/catalogs) convention: exact values in pnpm-workspace.yaml and catalog: references in the bundle manifest. Usage stays 0.3.0-rc.20 and Theme stays 0.1.0. The desktop lock records the three published inputs and their registry integrity values for native installer validation.

After the release inputs are frozen, verify deployed seeds before packaging and repeat against the actual unpacked installer resources:

```sh
node packaging/hanamesh.mjs verify-seeds
node packaging/hanamesh.mjs verify-seeds "$INSTALLER_RESOURCES"
```

`INSTALLER_RESOURCES` is the directory containing the installed `manifest.jsonc` and `node_modules`, not the build source directory. Both checks are read-only. They reject AppHost packages and dependency edges, the old aggregate seed, AppHost patch entries, Core profiles that still require it, incorrect seed versions and symbolic links. The JSON receipt records package metadata and seed patch hashes. It does not replace the installer SHA256 or the runtime market launch/install checks.

The branding build fixes `CARGO_TARGET_DIR` to this checkout's `apps/desktop/src-tauri/target`, which is also the upstream artifact layout. This prevents inherited machine configuration from sending the build to a shared target. Use an isolated Cargo home and Rustup home; retain the upstream signing hook and do not supply personal signing credentials for validation builds.
