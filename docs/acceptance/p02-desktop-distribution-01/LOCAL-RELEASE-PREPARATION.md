# Desktop20 Mac arm64 local distribution preparation

This is a local preparation path. It does not authorize signing, notarization,
GitHub Actions, a public Release, npm publication, or a website deployment.
The Desktop source baseline is `30197b49627d9086c3d1f2fcad257f2f0cb46574`;
the preparation changes belong to this Desktop repository. The product remains
unproven until an independent other-machine run from the final download entry.

## Runtime origin handoff

Supply the original `hanamesh-dsh-runtime-0.1.0-rc.3.tgz` from runtime package
origin tag `v0.1.0-rc.3`, commit
`217639770c80f072e311ee428d78bf463e901bd2`, using an independently
recorded origin transfer. The accompanying JSON receipt must contain:

```json
{
  "repository": "yzsnstotz/hanamesh-dsh-runtime",
  "tag": "v0.1.0-rc.3",
  "commit": "217639770c80f072e311ee428d78bf463e901bd2",
  "transfer": "origin-handoff",
  "artifact": "hanamesh-dsh-runtime-0.1.0-rc.3.tgz",
  "bytes": 0,
  "sha256": "454a7f99b2ec3f2bd423f9f74ee48247343c9620930a734af9befcc7e2b2ce97"
}
```

Replace `bytes: 0` with the independently measured positive original length.
`transfer` can instead be `origin-release-readonly` when that channel is
separately authorized. The upstream DSH source tag/commit in
`hanamesh-runtime.lock.json` is a separate identity; both are recorded in
`source-manifest.json`. The receipt is a custody assertion, so the reviewer
must independently check its origin. A local file with a matching JSON claim
alone does not prove provenance.

In a new checkout with no `src-tauri/resources/bundled-runtime`, set
`HANAMESH_DSH_ARCHIVE` and `HANAMESH_DSH_RECEIPT` to absolute paths outside
the Desktop checkout and any installed `.app`, then run the normal
`pnpm tauri build --target aarch64-apple-darwin` only after the source gate
passes. The prebuild stages the three pinned archives in one new directory;
Node and pnpm come from their official pinned URLs. Every archive is checked
after transfer for SHA-256. Preexisting gitignored content fails closed.
The same source manifest records the tracked Core46, Usage10, AppHost41,
LibProvision1 and zod4.5.4 package files after byte-level SHA checks.
Without the original asset and receipt, stop at `BLOCKED_SOURCE`; do not
substitute a cached or rebuilt archive.

## Candidate container and digest

After the clean build produces one local Mac arm64 DMG, run:

```sh
node scripts/o4/dmg-manifest.mjs create --dmg /absolute/path/HanaMesh.dmg --stage-manifest /absolute/path/source-manifest.json --source-ref FULL_40_CHARACTER_DESKTOP_COMMIT --out /new/empty/path-for-evidence
node scripts/o4/dmg-manifest.mjs verify --dmg /absolute/path/HanaMesh.dmg --stage-manifest /absolute/path/source-manifest.json --manifest /path-for-evidence/distribution-manifest.json --sums /path-for-evidence/SHA256SUMS
```

`create` checks the DMG with `hdiutil imageinfo`, writes its filename,
byte length, SHA-256 and standard `SHA256SUMS`. It does not sign or notarize.
If a later authorized Developer ID signing, Apple notarization or stapling step
changes the app or container bytes, repackage the DMG, create a **new** evidence
directory, and independently rerun `verify` against the final file. An older
digest cannot identify the final downloadable file.

Before any future public issue, the authorized release owner must separately
record Developer ID identity/Team ID, hardened runtime, secure timestamp,
notary receipt and stapler validation; then run strict `codesign` and
`spctl` on the final app, validate the final DMG, and attach the final
`SHA256SUMS`. Stop on any failure. This card performs none of those external
steps. The current rc20 local app is ad hoc and fails strict validation.

The final local verification commands, after those separately authorized
signing and Apple steps, are:

```sh
set -euo pipefail
codesign --verify --deep --strict --verbose=2 /absolute/path/HanaMesh.app
xcrun stapler validate /absolute/path/HanaMesh.app
spctl --assess --type execute --verbose=4 /absolute/path/HanaMesh.app
hdiutil imageinfo /absolute/path/HanaMesh.dmg
node scripts/o4/dmg-manifest.mjs verify --dmg /absolute/path/HanaMesh.dmg --stage-manifest /absolute/path/source-manifest.json --manifest /absolute/path/distribution-manifest.json --sums /absolute/path/SHA256SUMS
```

The build workflow already checks the first three app gates before uploading
its artifact, but this card does not run that workflow. The authorised owner
must separately verify Developer ID identity, Team ID, secure timestamp,
hardened runtime and the real Apple notary receipt. Passing a local mock does
not substitute for them.
