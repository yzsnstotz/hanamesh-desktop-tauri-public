import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { createReadStream, copyFileSync, existsSync, lstatSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repo = fileURLToPath(new URL('../..', import.meta.url))
const lock = JSON.parse(readFileSync(path.join(repo, 'src-tauri/resources/hanamesh-runtime.lock.json'), 'utf8'))
const preset = JSON.parse(readFileSync(path.join(repo, 'src-tauri/resources/preset-plugins.json'), 'utf8'))
const origin = { repository: 'yzsnstotz/hanamesh-dsh-runtime', tag: 'v0.1.0-rc.3', commit: '217639770c80f072e311ee428d78bf463e901bd2' }
function fail(reason) { throw new Error('BLOCKED_SOURCE: ' + reason) }
if (lock.dsh.artifact !== 'hanamesh-dsh-runtime-0.1.0-rc.3.tgz'
  || lock.dsh.sha256 !== '454a7f99b2ec3f2bd423f9f74ee48247343c9620930a734af9befcc7e2b2ce97'
  || lock.node.baseUrl !== 'https://nodejs.org/dist/v24.13.1/'
  || lock.pnpm.downloadUrl !== 'https://registry.npmjs.org/pnpm/-/pnpm-11.7.0.tgz')
  fail('runtime lock moved outside the P02 fixed asset set')
function inside(parent, child) {
  const relative = path.relative(parent, child)
  return relative === '' || (relative !== '..' && !relative.startsWith('..' + path.sep) && !path.isAbsolute(relative))
}
function options(argv) {
  const result = {}
  for (let i = 0; i < argv.length; i += 2) {
    if (!['--dsh-archive', '--dsh-receipt', '--dest'].includes(argv[i]) || !argv[i + 1] || result[argv[i]])
      fail('expected unique --dsh-archive, --dsh-receipt and optional --dest paths')
    result[argv[i]] = argv[i + 1]
  }
  result['--dsh-archive'] ||= process.env.HANAMESH_DSH_ARCHIVE
  result['--dsh-receipt'] ||= process.env.HANAMESH_DSH_RECEIPT
  if (!result['--dsh-archive'] || !result['--dsh-receipt']) fail('original DSH asset and origin receipt are required')
  return result
}
function externalFile(candidate, label) {
  if (!path.isAbsolute(candidate) || !existsSync(candidate)) fail(label + ' needs an existing absolute path')
  if (lstatSync(candidate).isSymbolicLink() || !statSync(candidate).isFile()) fail(label + ' must be a regular file')
  const actual = realpathSync(candidate)
  if (inside(repo, actual) || actual.split(path.sep).some(part => part.endsWith('.app')))
    fail(label + ' cannot come from this checkout or an installed app')
  return actual
}
async function identity(file) {
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(file)) hash.update(chunk)
  return { bytes: statSync(file).size, sha256: hash.digest('hex') }
}
async function verify(file, bytes, sha256, label) {
  const actual = await identity(file)
  if (bytes !== undefined && actual.bytes !== bytes) fail(label + ' length mismatch')
  if (actual.sha256 !== sha256) fail(label + ' SHA-256 mismatch')
  return actual
}
async function dshSource(args) {
  const archive = externalFile(args['--dsh-archive'], 'DSH asset')
  const receiptFile = externalFile(args['--dsh-receipt'], 'DSH receipt')
  let receipt
  try { receipt = JSON.parse(readFileSync(receiptFile, 'utf8')) }
  catch { fail('DSH receipt is not valid JSON') }
  if (receipt.repository !== origin.repository || receipt.tag !== origin.tag
    || receipt.commit !== origin.commit || !['origin-release-readonly', 'origin-handoff'].includes(receipt.transfer)
    || receipt.artifact !== lock.dsh.artifact || receipt.sha256 !== lock.dsh.sha256
    || !Number.isSafeInteger(receipt.bytes) || receipt.bytes <= 0
    || path.basename(archive) !== lock.dsh.artifact)
    fail('DSH receipt ref, transfer, name, length or SHA does not match the pin')
  return { archive, receipt, actual: await verify(archive, receipt.bytes, lock.dsh.sha256, 'DSH asset') }
}
async function firstPartyAssets() {
  const bundle = preset.find(entry => entry.id === 'hanamesh-core')?.bundled
  if (!bundle || bundle.artifact !== 'hanamesh-core-0.2.0-rc.46.tgz') fail('Core46 bundle pin is missing')
  const entries = [
    bundle,
    bundle.overrides?.['hanamesh-usage'],
    bundle.overrides?.['@hanamesh/dsh-app-host'],
    bundle.supportDependencies?.['@hanamesh/lib-provision'],
    bundle.supportDependencies?.zod,
  ]
  if (entries.some(entry => !entry?.artifact || !/^[0-9a-f]{64}$/.test(entry.sha256))) fail('first-party closure is incomplete')
  const recorded = []
  for (const entry of entries) {
    const file = path.join(repo, 'src-tauri/resources/first-party-plugins', entry.artifact)
    if (!existsSync(file) || lstatSync(file).isSymbolicLink()) fail('first-party archive is absent or linked: ' + entry.artifact)
    try { execFileSync('git', ['ls-files', '--error-unmatch', '--', path.relative(repo, file)], { cwd: repo, stdio: 'ignore' }) }
    catch { fail('first-party archive is not tracked: ' + entry.artifact) }
    recorded.push({ file: entry.artifact, ...await verify(file, undefined, entry.sha256, entry.artifact) })
  }
  return recorded
}
async function run(args) {
  const dest = path.resolve(args['--dest'] || path.join(repo, 'src-tauri/resources/bundled-runtime'))
  if (existsSync(dest)) fail('preexisting staging destination is forbidden')
  const dsh = await dshSource(args)
  const firstParty = await firstPartyAssets()
  const platform = (process.platform === 'darwin' ? 'darwin' : process.platform)
    + '-' + (process.arch === 'arm64' ? 'arm64' : process.arch === 'x64' ? 'x64' : process.arch)
  const node = lock.node.artifacts[platform]
  if (!node) fail('unsupported staging platform ' + platform)
  const sourceRef = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: repo, encoding: 'utf8' }).trim()
  if (!/^[0-9a-f]{40}$/.test(sourceRef)) fail('Desktop source ref is invalid')
  const temp = mkdtempSync(path.join(path.dirname(dest), '.bundled-runtime-stage-'))
  try {
    const assets = [
      { file: lock.dsh.artifact, sha256: lock.dsh.sha256, source: dsh.archive },
      { file: node.file, sha256: node.sha256, url: lock.node.baseUrl + node.file },
      { file: lock.pnpm.file, sha256: lock.pnpm.sha256, url: lock.pnpm.downloadUrl },
    ]
    const recorded = []
    for (const asset of assets) {
      const target = path.join(temp, asset.file)
      if (asset.source) copyFileSync(asset.source, target)
      else execFileSync('curl', ['--fail', '--location', '--retry', '3', '--output', target, asset.url], { stdio: 'inherit' })
      recorded.push({ file: asset.file, ...await verify(target, asset.source ? dsh.actual.bytes : undefined, asset.sha256, asset.file) })
    }
    writeFileSync(path.join(temp, 'source-manifest.json'), JSON.stringify({
      schemaVersion: 1, desktopSourceRef: sourceRef,
      packageOrigin: { ...origin, transfer: dsh.receipt.transfer },
      upstreamDshSource: { tag: lock.dsh.tag, commit: lock.dsh.commit },
      assets: recorded, firstPartyAssets: firstParty,
    }, null, 2) + '\n')
    if (existsSync(dest)) fail('staging destination appeared during preparation')
    renameSync(temp, dest)
    console.log('BUNDLED_RUNTIME_READY: ' + dest)
  }
  catch (error) { rmSync(temp, { recursive: true, force: true }); throw error }
}
try { await run(options(process.argv.slice(2))) }
catch (error) { console.error(error instanceof Error ? error.message : String(error)); process.exitCode = 1 }
