import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { createReadStream, existsSync, lstatSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const repo = fileURLToPath(new URL('../..', import.meta.url))
const lock = JSON.parse(readFileSync(path.join(repo, 'src-tauri/resources/hanamesh-runtime.lock.json'), 'utf8'))
const preset = JSON.parse(readFileSync(path.join(repo, 'src-tauri/resources/preset-plugins.json'), 'utf8'))

function fail(reason) { throw new Error('DISTRIBUTION_MANIFEST: ' + reason) }
function parse(argv) {
  const command = argv[0]
  const options = {}
  for (let i = 1; i < argv.length; i += 2) {
    if (!argv[i]?.startsWith('--') || !argv[i + 1] || options[argv[i]]) fail('invalid or repeated option')
    options[argv[i]] = argv[i + 1]
  }
  return { command, options }
}
function regular(file, label) {
  if (!path.isAbsolute(file) || !existsSync(file) || lstatSync(file).isSymbolicLink() || !statSync(file).isFile())
    fail(label + ' must be an existing absolute regular file')
}
async function identity(file) {
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(file)) hash.update(chunk)
  return { bytes: statSync(file).size, sha256: hash.digest('hex') }
}
async function create(options, inspect = file => execFileSync('hdiutil', ['imageinfo', file], { stdio: 'ignore' })) {
  const dmg = options['--dmg']
  const stageFile = options['--stage-manifest']
  const out = options['--out']
  const sourceRef = options['--source-ref']
  if (!dmg || !stageFile || !out || !/^[0-9a-f]{40}$/.test(sourceRef || '')) fail('dmg, stage manifest, output and full source ref are required')
  regular(dmg, 'DMG')
  regular(stageFile, 'staging manifest')
  if (path.extname(dmg) !== '.dmg') fail('only a DMG is permitted')
  if (existsSync(out)) fail('output directory must be new')
  try { inspect(dmg) }
  catch { fail('hdiutil cannot inspect DMG') }
  const stage = JSON.parse(readFileSync(stageFile, 'utf8'))
  const pinnedFiles = [lock.dsh.artifact, lock.node.artifacts['darwin-arm64'].file, lock.pnpm.file]
  const pinnedHashes = [lock.dsh.sha256, lock.node.artifacts['darwin-arm64'].sha256, lock.pnpm.sha256]
  const bundle = preset.find(entry => entry.id === 'hanamesh-core')?.bundled
  if (!bundle) fail('Core46 bundle pin is missing')
  const firstParty = [bundle, bundle.overrides?.['hanamesh-usage'], bundle.overrides?.['@hanamesh/dsh-app-host'], bundle.supportDependencies?.['@hanamesh/lib-provision'], bundle.supportDependencies?.zod]
  if (stage.desktopSourceRef !== sourceRef || stage.schemaVersion !== 1
    || stage.packageOrigin?.repository !== 'yzsnstotz/hanamesh-dsh-runtime'
    || stage.packageOrigin?.tag !== 'v0.1.0-rc.3'
    || stage.packageOrigin?.commit !== '217639770c80f072e311ee428d78bf463e901bd2'
    || stage.upstreamDshSource?.tag !== lock.dsh.tag || stage.upstreamDshSource?.commit !== lock.dsh.commit
    || !Array.isArray(stage.assets) || stage.assets.length !== 3
    || stage.assets.some((asset, index) => asset.file !== pinnedFiles[index]
      || asset.sha256 !== pinnedHashes[index] || !Number.isSafeInteger(asset.bytes) || asset.bytes <= 0)
    || !Array.isArray(stage.firstPartyAssets) || stage.firstPartyAssets.length !== firstParty.length
    || stage.firstPartyAssets.some((asset, index) => asset.file !== firstParty[index]?.artifact
      || asset.sha256 !== firstParty[index]?.sha256 || !Number.isSafeInteger(asset.bytes) || asset.bytes <= 0))
    fail('staging manifest does not match Desktop source or runtime closure')
  const artifact = { file: path.basename(dmg), ...await identity(dmg) }
  const result = { schemaVersion: 1, desktopSourceRef: sourceRef, stageManifest: await identity(stageFile), artifact }
  mkdirSync(out)
  writeFileSync(path.join(out, 'distribution-manifest.json'), JSON.stringify(result, null, 2) + '\n')
  writeFileSync(path.join(out, 'SHA256SUMS'), artifact.sha256 + '  ' + artifact.file + '\n')
  return result
}
async function verify(options) {
  const dmg = options['--dmg']
  const manifestFile = options['--manifest']
  const sumsFile = options['--sums']
  const stageFile = options['--stage-manifest']
  for (const [file, label] of [[dmg, 'DMG'], [manifestFile, 'manifest'], [sumsFile, 'SHA256SUMS'], [stageFile, 'staging manifest']])
    regular(file, label)
  const manifest = JSON.parse(readFileSync(manifestFile, 'utf8'))
  const actual = await identity(dmg)
  const stageActual = await identity(stageFile)
  if (manifest.schemaVersion !== 1 || manifest.artifact.file !== path.basename(dmg)
    || manifest.artifact.bytes !== actual.bytes || manifest.artifact.sha256 !== actual.sha256
    || manifest.stageManifest.bytes !== stageActual.bytes || manifest.stageManifest.sha256 !== stageActual.sha256
    || readFileSync(sumsFile, 'utf8') !== actual.sha256 + '  ' + path.basename(dmg) + '\n')
    fail('container or staging manifest changed; regenerate digest and SHA256SUMS after signing, notarization or stapling')
  return manifest
}
async function main() {
  const { command, options } = parse(process.argv.slice(2))
  if (command === 'create') console.log(JSON.stringify(await create(options)))
  else if (command === 'verify') console.log(JSON.stringify(await verify(options)))
  else fail('expected create or verify')
}
if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  try { await main() }
  catch (error) { console.error(error instanceof Error ? error.message : String(error)); process.exitCode = 1 }
}
export { create, verify }
