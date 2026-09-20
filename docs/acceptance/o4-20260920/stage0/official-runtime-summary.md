# Official v0.15.5 runtime summary

All runs used `scripts/o4/launch.sh` with a disposable `HOME`, `DSH_HOME`,
WebKit data directory, and Tauri app-support directory. No real profile was
used. Raw launch logs were removed after review because the upstream program
printed its ephemeral local launch token in URLs.

- Official DMG SHA-256: `3250f2...524b` (full digest is in `official-dmg.sha256`).
- Core installed from local registry: `0.1.5-rc.15`.
- Vibe Trading installed from local registry: `0.1.3-rc.13`.
- Dedicated Node runtime: `v24.13.1` (digest is in `node-runtime.sha256`).
- App-host and its Python runtime were provisioned inside the disposable profile.
- The app-host upstream returned HTTP 200.
- A direct gateway request returned HTTP 403 as expected without its session cookie.
- In the official Tauri window, opening Vibe produced a blank WKWebView. Evidence
  points to the nested `tauri://` -> DSH iframe -> app-host gateway iframe path;
  the gateway cookie is `SameSite=Strict`. This is a shell/window integration
  defect to fix in the fork, not a claim of a working embedded app.
- The local RPC created one workspace and five blank sessions with
  `running:false`; no provider credential or provider request was used.
- Five restarts reached the 3080 listener in 6,977 / 8,889 / 6,223 / 6,298 /
  7,560 ms (median 6,977 ms). Each restart re-showed the API-key onboarding.
