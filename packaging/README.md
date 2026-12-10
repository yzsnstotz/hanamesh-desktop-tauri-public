# HanaMesh packaging

Desktop source is upstream DSH Tauri v0.33.0 (`0e94af32828ace6f7c0403b41986b91eb141229d`). The 0.33.6 candidate adds U3 for the empty conversation hero, pending owner approval. Its other upstream source edits are the owner-approved items of the HanaMesh client upstream-change list (hanamesh-docs-orch `ops/客户端上游改动清单.md`): U1 DSH home, U2 close keeps the Dock icon, C6 tray icon colour, C12 first-launch suite install, C13 channel origin patch layer and pnpm selection, C14 build-plugins Core module table, C15 DSH Market preset not recommended (`preset.rs`). `verify` prints every changed upstream implementation file as `implementationFiles`. DSH core selection and updates follow upstream; there is no added DSH version pin or runtime update policy change.

Use Node 24.13.1 and the repository pnpm 11.7.0. Prepare the standard built-in seed and then install the checked-in lock:

```sh
node packaging/hanamesh.mjs prepare
CI=true pnpm install --frozen-lockfile
HANAMESH_CHANNEL=staging node packaging/hanamesh.mjs build --bundles dmg
```

The packaging overlay uses Tauri's official `--config` merge to set application identity, application/NSIS/notification icons and permission descriptions. The frontend title/favicon are replaced only in generated `dist`. Individual Core, Market, Usage and Theme seed entries use their normal `dsh.bundle.patch` metadata through the original build-plugins script. The old aggregate seed is removed because it installs AppHost transitively. Staging sets the deployed Core and Market website and API origins to the staging hosts. Production uses the released plugin configuration and defaults. Each staging rewrite checks its expected package anchor.

The desktop profile activates `@hanamesh/brand-locales` as a separate built-in package through its own `dsh.bundle.patch`. The package adds Korean, Vietnamese and Indonesian to the existing DSH selector and supplies their HanaMesh hero slogans. `verify-seeds` records this package separately in `localePack` and checks the four suite members in `seeds`. The candidate resolves the 0.2.1 language pack from a frozen local tarball. After U3 approval and publication of the language pack, restore the bundle dependency to `catalog:`, pin registry version 0.2.1 in the catalog, record its npm integrity, and rerun the installer gates.

Packaging includes one local, private branding plugin `@hanamesh/desktop-sidebar-brand@0.1.1` (C9). It occupies the DSH `sidebar.brand.mark`, `sidebar.brand.name` and `conversation.hero.brand.mark` slots at priority -1, ahead of the official occupants at 0. The package uses the exact [WNM1 rainbow mark](https://github.com/yzsnstotz/hanamesh-web-market/blob/0dd8fd30c91d32f92e192c227171822b27287895/web/public/brands/hanamesh.svg) and a HanaMesh wordmark. The wordmark scopes the sidebar alignment to the expanded brand control and the 34 px hero image stays static. The existing DSH built-in plugin setup provisions it on first launch and on upgrade. `verify-seeds` checks the delivered plugin bytes and built-in manifest entry. The independent language seed and visual Brand exclusion still apply.

AppHost is excluded from the dependency graph and seed profile without a compatibility switch. Packaging inspects the deployed package tree and rejects AppHost packages or dependency edges. It also rejects Core releases whose suite declaration still requires AppHost. Desktop 0.33.6 preinstalls the published `@hanamesh/hanamesh@0.2.2` suite: Core 0.6.0, Market 0.4.0, Usage 0.5.0, and Theme 0.2.1. The language pack is `@hanamesh/brand-locales@0.2.1`. The installer version comes from the HanaMesh Tauri overlay.

The build sets upstream's existing `DSH_DISTRO_MANAGED=1` compiler variable. This disables the desktop installer's update channel; it does not disable DSH core updates. The upstream UI may describe this as updating through the installation channel. About information retains upstream attribution and may query its release date; that is not an installer handoff. No update URL or executable bytes are patched. Runtime verification is required before distributing any package.

For development or smoke runs use an explicit empty isolated HOME and DSH_HOME, and keep logs/screenshots outside the repository. No account credentials, signing certificates, publishing or remote deployment are part of this wrapper. The wrapper does not register the retired `hanamesh://bound` or `hanamesh://restart` handlers.

Configuration references: [Tauri config](https://v2.tauri.app/reference/config/), [Tauri CLI](https://v2.tauri.app/reference/cli/). The distro switch is defined by this exact upstream revision in `apps/desktop/src-tauri/src/service/update/version.rs`.

Per-channel origin check without building anything: `node packaging/hanamesh.mjs dry-origins` downloads the exact Core and Market seed tarballs (`npm pack`), applies each channel's packaging rewrite to a scratch copy and asserts that staging ships only staging origins and production only the package defaults, with no origin of the other channel left. `build` runs it first; gates run it alone (seconds, no DMG). Pass a directory of pre-fetched `hanamesh-core-<v>.tgz` / `hanamesh-market-<v>.tgz` to run offline.

Each channel keeps its own DSH home, `~/.<identifier>` (`~/.com.hanamesh.desktop`, `~/.com.hanamesh.desktop.staging`), instead of upstream's shared `~/.dsh`. A non-empty `DSH_HOME` in the environment still takes precedence, as upstream defines. Built-in plugins are therefore installed into a HanaMesh-only `desktop` profile and never into the profile of another DSH client. On macOS, closing the main window hides the app but keeps its Dock icon, as the official DSH desktop does (`window-all-closed` keeps the app running on darwin); clicking the Dock icon reopens the window and Quit is available from the Dock, the app menu and the tray. `verify` checks these upstream edits line by line; they are items U1 (DSH home) and U2 (close keeps the Dock icon) of the HanaMesh client upstream-change list in hanamesh-docs-orch `ops/客户端上游改动清单.md`.

The candidate's U3 preload reads the selected installed DSH conversation bundle on every Harness start, including after a core update. It checks eight exact headline anchors and removes the preview badge JSX node. French and German use the website's English fallback. The preloaded copy is served only by this HanaMesh Harness process, with the original ASAR or local installation left intact. Missing or changed anchors fail startup with a U3 error. The build runs `node packaging/hanamesh.mjs verify-u3` against the locked conversation package. For a different upstream build, pass the extracted `lib/client.js` to the same command. The unpacked installer resource check compares the deployed preload byte for byte.

The macOS `icon.icns` is generated with `tauri icon packaging/icon-macos.png`, then only `icon.icns` is kept. `icon-macos.png` follows Apple's macOS icon grid: 1024 px canvas, 824 px body with a continuous corner radius of 185.4 px, fully opaque inside the body. macOS 26 places an icon that has semi-transparent pixels inside its body (for example antialiased seams between vector wedges) in a gray container; the body must stay fully opaque. Windows and Linux icons are unchanged.

To check renderer branding independently of seed deployment, build the upstream renderer with `CI=true pnpm --filter dsh-desktop build`, then run `node packaging/hanamesh.mjs brand`. This checks the expected generated title and copies the approved favicon; it does not validate seed deployment or native installers.

Seed versions use the existing workspace [pnpm catalog](https://pnpm.io/catalogs) convention: exact values in pnpm-workspace.yaml and catalog: references in the bundle manifest. The desktop lock records the five published inputs and their registry integrity values for native installer validation.

Verify seeds after applying the channel configuration, then repeat the check against the actual unpacked installer resources:

```sh
HANAMESH_CHANNEL=staging node packaging/hanamesh.mjs verify-seeds
HANAMESH_CHANNEL=staging node packaging/hanamesh.mjs verify-seeds "$INSTALLER_RESOURCES"
```

`INSTALLER_RESOURCES` contains the installed `manifest.jsonc` and `node_modules`. Use `HANAMESH_CHANNEL=production` for a production installer. Both checks are read-only. They reject AppHost packages and dependency edges, the old aggregate seed, AppHost patch entries, Core profiles that still require it, incorrect seed versions and symbolic links. The receipt records the channel, package metadata, seed patch hashes and the effective website and API origins for each packaged plugin. Usage, Theme and Brand locales have no independent origins. Runtime acceptance reads back the effective Core and Market origins from the isolated profile, compares them with the installer channel and checks the market catalog, installation and restart.

The branding build fixes `CARGO_TARGET_DIR` to this checkout's `apps/desktop/src-tauri/target`, which is also the upstream artifact layout. This prevents inherited machine configuration from sending the build to a shared target. Use an isolated Cargo home and Rustup home; retain the upstream signing hook and do not supply personal signing credentials for validation builds.

Windows NSIS packaging derives a temporary installer template from the pinned upstream template. Its install and uninstall checks use native PowerShell `Get-Process` to match executable paths and verify the original start time before stopping the matching process using its .NET `Process` instance. The generated template selects native PowerShell through `Sysnative` when WOW64 exposes it. This preserves the process check for installations run with a Windows SSH token that cannot query `Win32_Process` through WMI. The upstream template stays intact.

### Release acceptance

From the release checkout, run these checks with Node 24.13.1. Commands using the
HanaMesh CLI default to the version in `tauri.hanamesh.conf.json`. Pass the release
version explicitly when rechecking an older installer.

| Checklist | Release command or evidence |
|---|---|
| 1 · C1/C2/C3/C8/C24 and 2 · C4 | Mount the delivered DMG read-only. Run `HANAMESH_CHANNEL=production node packaging/hanamesh.mjs verify-installer "/mount/HanaMesh.app"` (use `staging` and `HanaMesh Staging.app` for staging). Save the macOS 26 Finder and Dock screenshots for owner review of system rendering. A change to the reviewed icon files requires a new approved reference and a fresh alpha check. |
| 3 · C5 and 8 · C20 | Install the actual NSIS setup into a disposable Windows profile. Run `powershell.exe -NoProfile -File packaging/verify-windows-installer.ps1 -Setup <setup.exe> -InstalledDirectory <install-root>`. The command compares the primary large and small icons of setup, app and uninstaller, hashes the deployed notification icon, checks the app file version and records Authenticode. The unsigned internal build expects `NotSigned`. Public distribution requires `-ExpectedSignature Valid`. |
| 4 · C12/C13/C14 | Run `node packaging/hanamesh.mjs verify`. Re-review the C12–C14 file differences against the next upstream pin before replacing the approved DLG2 reference. The launch file also retains the exact U3 additions check. |
| 5 · C17 | Run `HANAMESH_CHANNEL=<channel> node packaging/hanamesh.mjs verify-seeds <resources>` with the installed app's `Contents/Resources/resources` and the matching channel. For an older installer, `node packaging/hanamesh.mjs verify-usage-default <resources>` checks only the packaged Core consent contract. |
| 5 · C17 and 6 · C18 | Run `node packaging/first-run-isolation.mjs "<installed .app>" <new-work-dir> <download-cache> --loopback-origins --verify-release-policy` for both channels. The receipt records the fresh profile's consent and first notice, and the compiled desktop's update policy via IPC. |
| 7 · C19 | On the approved signing machine, use `scripts/sign-on-mini.sh <native-tauri-dmg> <input-sha256> <new-work-dir> <channel> <version> <electron-macos-sign>`. Supply `HANAMESH_SIGN_IDENTITY` and `HANAMESH_NOTARY_PROFILE` through the signing environment. For a dedicated keychain, set `HANAMESH_SIGN_KEYCHAIN` and make it available to the nested signer via the signing machine's keychain search list. The script leaves the source DMG intact and writes the final DMG, checksum and signature/notarization receipts in its work directory. |
| 9 · C22 | Run `HANAMESH_CHANNEL=staging node packaging/hanamesh.mjs stage-installer "<native installer>" "<delivery dir>"` (use `production` for production). Generate `SHA256SUMS` from the final delivery bytes, then run `node packaging/hanamesh.mjs verify-delivery "<delivery dir>"`. For example, staging macOS uses `HanaMesh_<version>-staging_aarch64.dmg`. |

The naming and checksum regression cases run with
`node --test --test-timeout=10000 packaging/verify-installer.test.mjs`.
