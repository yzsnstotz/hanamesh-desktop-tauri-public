# HanaMesh packaging

Desktop source is upstream DSH Tauri v0.33.0 (`0e94af32828ace6f7c0403b41986b91eb141229d`). Rust, renderer and built-in plugin implementations stay unchanged. DSH core selection and updates follow upstream; there is no added DSH version pin or runtime policy patch.

Use Node 24.13.1 and the repository pnpm 11.7.0. Prepare the standard built-in seed and then install the checked-in lock:

```sh
node packaging/hanamesh.mjs prepare
CI=true pnpm install --frozen-lockfile
HANAMESH_CHANNEL=staging node packaging/hanamesh.mjs build --bundles dmg
```

The packaging overlay uses Tauri's official `--config` merge to set application identity, application/NSIS/notification icons and permission descriptions. The frontend title/favicon are replaced only in generated `dist`. The bundle dependency manifest deploys `@hanamesh/hanamesh@0.1.9` and Core 0.3.40 through the original build-plugins script. Staging changes only deployed plugin configuration: both suite/Core API and website origins, and both suite/AppHost catalog source and website handoff origin. DSH implementation code stays unchanged. Every replacement checks its expected anchor and fails if upstream changes it.

The build sets upstream's existing `DSH_DISTRO_MANAGED=1` compiler variable. This disables the desktop installer's update channel; it does not disable DSH core updates. The upstream UI may describe this as updating through the installation channel. About information retains upstream attribution and may query its release date; that is not an installer handoff. No update URL or executable bytes are patched. Runtime verification is required before distributing any package.

For development or smoke runs use an explicit empty isolated HOME and DSH_HOME, and keep logs/screenshots outside the repository. No account credentials, signing certificates, publishing or remote deployment are part of this wrapper. The wrapper does not register the retired `hanamesh://bound` or `hanamesh://restart` handlers.

Configuration references: [Tauri config](https://v2.tauri.app/reference/config/), [Tauri CLI](https://v2.tauri.app/reference/cli/). The distro switch is defined by this exact upstream revision in `apps/desktop/src-tauri/src/service/update/version.rs`.

To check renderer branding independently of seed deployment, build the upstream renderer with `CI=true pnpm --filter dsh-desktop build`, then run `node packaging/hanamesh.mjs brand`. This checks the expected generated title and copies the approved favicon; it does not validate seed deployment or native installers.

Seed versions use the existing workspace [pnpm catalog](https://pnpm.io/catalogs) convention: exact values in pnpm-workspace.yaml and catalog: references in the bundle manifest. The deployed suite and root seeds must resolve HanaMesh Core 0.3.40, AppHost 0.6.30 and Usage 0.3.0-rc.20.

The suite 0.1.9 to AppHost/Usage dependency edges use scoped [pnpm override](https://pnpm.io/settings/dependency-resolution#overrides) referencing the same exact catalog entry, so frozen transitive versions cannot retain the repaired releases' predecessors.
