import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import test from 'node:test'
import { create, verify } from '../scripts/o4/dmg-manifest.mjs'

const repo = fileURLToPath(new URL('..', import.meta.url))
const stageScript = path.join(repo, 'scripts/o4/stage-runtime.mjs')
const expected = '454a7f99b2ec3f2bd423f9f74ee48247343c9620930a734af9befcc7e2b2ce97'
const ref = '30197b49627d9086c3d1f2fcad257f2f0cb46574'
const lock = JSON.parse(readFileSync(path.join(repo, 'src-tauri/resources/hanamesh-runtime.lock.json'), 'utf8'))
const preset = JSON.parse(readFileSync(path.join(repo, 'src-tauri/resources/preset-plugins.json'), 'utf8'))
function sandbox() {
  const root = mkdtempSync(path.join(tmpdir(), 'hm-p02-distribution-'))
  const archive = path.join(root, 'hanamesh-dsh-runtime-0.1.0-rc.3.tgz')
  const receipt = path.join(root, 'receipt.json')
  writeFileSync(archive, 'fixture bytes, never an origin asset')
  const record = {
    repository: 'yzsnstotz/hanamesh-dsh-runtime',
    tag: 'v0.1.0-rc.3',
    commit: '217639770c80f072e311ee428d78bf463e901bd2',
    transfer: 'origin-handoff',
    artifact: path.basename(archive),
    bytes: 36,
    sha256: expected,
  }
  writeFileSync(receipt, JSON.stringify(record))
  return { root, archive, receipt, record }
}
function stage(args) {
  try {
    execFileSync(process.execPath, [stageScript, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })
    assert.fail('fixture must never stage successfully')
  }
  catch (error) {
    assert.match(error.stderr, /BLOCKED_SOURCE:/)
    return error.stderr
  }
}
test('missing original asset and receipt fail before cache or download', () => {
  assert.match(stage([]), /original DSH asset/)
})
test('preexisting ignored destination is rejected', () => {
  const item = sandbox()
  try {
    const dest = path.join(item.root, 'dest')
    mkdirSync(dest)
    writeFileSync(path.join(dest, 'old-cache'), 'not clean')
    assert.match(stage(['--dsh-archive', item.archive, '--dsh-receipt', item.receipt, '--dest', dest]), /preexisting staging/)
  }
  finally { rmSync(item.root, { recursive: true, force: true }) }
})
test('wrong package origin ref fails', () => {
  const item = sandbox()
  try {
    item.record.commit = '0'.repeat(40)
    writeFileSync(item.receipt, JSON.stringify(item.record))
    assert.match(stage(['--dsh-archive', item.archive, '--dsh-receipt', item.receipt, '--dest', path.join(item.root, 'dest')]), /receipt ref/)
  }
  finally { rmSync(item.root, { recursive: true, force: true }) }
})
test('matching asserted ref cannot launder wrong bytes or length', () => {
  const item = sandbox()
  try {
    item.record.bytes = Buffer.byteLength(readFileSync(item.archive))
    writeFileSync(item.receipt, JSON.stringify(item.record))
    assert.match(stage(['--dsh-archive', item.archive, '--dsh-receipt', item.receipt, '--dest', path.join(item.root, 'dest')]), /SHA-256 mismatch/)
    item.record.bytes += 1
    writeFileSync(item.receipt, JSON.stringify(item.record))
    assert.match(stage(['--dsh-archive', item.archive, '--dsh-receipt', item.receipt, '--dest', path.join(item.root, 'dest')]), /length mismatch/)
  }
  finally { rmSync(item.root, { recursive: true, force: true }) }
})
test('installed app source is rejected even when named as pinned asset', () => {
  const item = sandbox()
  try {
    const appResources = path.join(item.root, 'Old.app', 'Contents', 'Resources')
    mkdirSync(appResources, { recursive: true })
    const old = path.join(appResources, path.basename(item.archive))
    writeFileSync(old, 'old app')
    assert.match(stage(['--dsh-archive', old, '--dsh-receipt', item.receipt, '--dest', path.join(item.root, 'dest')]), /installed app/)
  }
  finally { rmSync(item.root, { recursive: true, force: true }) }
})
test('local DMG receipt is byte-based and invalidates after container changes', async () => {
  const item = sandbox()
  try {
    const dmg = path.join(item.root, 'HanaMesh.dmg')
    const stageManifest = path.join(item.root, 'source-manifest.json')
    const out = path.join(item.root, 'evidence')
    writeFileSync(dmg, 'fixture only')
    const bundle = preset.find(entry => entry.id === 'hanamesh-core').bundled
    const firstParty = [bundle, bundle.overrides['hanamesh-usage'], bundle.overrides['@hanamesh/dsh-app-host'], bundle.supportDependencies['@hanamesh/lib-provision'], bundle.supportDependencies.zod]
    writeFileSync(stageManifest, JSON.stringify({
      schemaVersion: 1,
      desktopSourceRef: ref,
      packageOrigin: { repository: 'yzsnstotz/hanamesh-dsh-runtime', tag: 'v0.1.0-rc.3', commit: '217639770c80f072e311ee428d78bf463e901bd2' },
      upstreamDshSource: { tag: lock.dsh.tag, commit: lock.dsh.commit },
      assets: [
        { file: lock.dsh.artifact, sha256: lock.dsh.sha256, bytes: 1 },
        { file: lock.node.artifacts['darwin-arm64'].file, sha256: lock.node.artifacts['darwin-arm64'].sha256, bytes: 1 },
        { file: lock.pnpm.file, sha256: lock.pnpm.sha256, bytes: 1 },
      ],
      firstPartyAssets: firstParty.map(entry => ({ file: entry.artifact, sha256: entry.sha256, bytes: 1 })),
    }))
    const result = await create({ '--dmg': dmg, '--stage-manifest': stageManifest, '--out': out, '--source-ref': ref }, () => {})
    assert.equal(result.artifact.bytes, 12)
    await verify({ '--dmg': dmg, '--stage-manifest': stageManifest, '--manifest': path.join(out, 'distribution-manifest.json'), '--sums': path.join(out, 'SHA256SUMS') })
    writeFileSync(dmg, 'fixture changed after signing')
    await assert.rejects(() => verify({ '--dmg': dmg, '--stage-manifest': stageManifest, '--manifest': path.join(out, 'distribution-manifest.json'), '--sums': path.join(out, 'SHA256SUMS') }), /container or staging manifest changed/)
  }
  finally { rmSync(item.root, { recursive: true, force: true }) }
})
test('candidate creation rejects an uninspectable DMG', async () => {
  const item = sandbox()
  try {
    const dmg = path.join(item.root, 'HanaMesh.dmg')
    writeFileSync(dmg, 'not a disk image')
    await assert.rejects(() => create({
      '--dmg': dmg,
      '--stage-manifest': item.receipt,
      '--out': path.join(item.root, 'out'),
      '--source-ref': ref,
    }, () => { throw new Error('bad image') }), /hdiutil cannot inspect DMG/)
  }
  finally { rmSync(item.root, { recursive: true, force: true }) }
})
