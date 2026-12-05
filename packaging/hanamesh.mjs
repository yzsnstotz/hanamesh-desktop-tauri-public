import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'
import { stripJsonc } from '../scripts/bundle-metadata.mjs'
import { writeWindowsInstallerConfig } from './windows-installer.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const desktop = path.join(root, 'apps/desktop')
const resources = path.join(desktop, 'src-tauri/resources')
const seeds = [
  ['@hanamesh/core', '0.5.0', 'HanaMesh Core', 'hanamesh-core'],
  ['@hanamesh/market', '0.4.0', 'HanaMesh Market', 'hanamesh-core'],
  ['@hanamesh/usage', '0.5.0', 'HanaMesh Usage', 'hanamesh-usage'],
  ['@hanamesh/theme', '0.2.1', 'HanaMesh Theme', 'hanamesh-core'],
]
const localePack = ['@hanamesh/brand-locales', '0.2.0', 'HanaMesh Desktop Languages', 'hanamesh-brand']
const profilePackages = [...seeds, localePack]
const channel = process.env.HANAMESH_CHANNEL ?? 'staging'
assert(['staging', 'production'].includes(channel), 'HANAMESH_CHANNEL must be staging or production')
const originsByChannel = {
  staging: { serverOrigin: 'https://staging-api.hanamesh.com', websiteOrigin: 'https://staging.hanamesh.com' },
  production: { serverOrigin: 'https://api.hanamesh.com', websiteOrigin: 'https://market.hanamesh.com' },
}
const marketConfig = "    - id: hanamesh-market\n      name: '@hanamesh/market'\n      config: {}"

function verify() {
  const baseline = '0e94af32828ace6f7c0403b41986b91eb141229d'
  const changes = execFileSync('git', ['diff', '--no-renames', '--name-only', baseline], { cwd: root, encoding: 'utf8' })
  const extra = execFileSync('git', ['ls-files', '--others', '--exclude-standard'], { cwd: root, encoding: 'utf8' })
  const files = [...new Set(`${changes}\n${extra}`.split('\n').filter(Boolean))]
  const allowed = new Set([
    'apps/desktop/src-tauri/resources/manifest.jsonc',
    'packages/builtin-plugin-bundle/package.json',
    'pnpm-lock.yaml',
    'pnpm-workspace.yaml',
    'scripts/build-plugins.ts',
    'scripts/build-plugins.test.mjs',
  ])
  const brandIcons = JSON.parse(readFileSync(path.join(root, 'packaging/brand-icons.json'), 'utf8'))
  for (const [file, sha256] of Object.entries(brandIcons)) {
    assert.match(file, /^apps\/desktop\/src-tauri\/icons\/(?:[\w@.-]+\/)*[\w@.-]+\.(?:png|ico|icns)$/)
    assert(!file.split('/').includes('..'), `invalid brand icon path: ${file}`)
    assert.equal(createHash('sha256').update(readFileSync(path.join(root, file))).digest('hex'), sha256, `brand icon changed: ${file}`)
    allowed.add(file)
  }
  const trayBuilder = 'apps/desktop/src-tauri/src/desktop/builder.rs'
  const originalTray = execFileSync('git', ['show', `${baseline}:${trayBuilder}`], { cwd: root, encoding: 'utf8' })
  assert.equal(originalTray.split('.icon_as_template(true)').length, 2, 'upstream tray template setting changed')
  assert.equal(readFileSync(path.join(root, trayBuilder), 'utf8').replaceAll('\r\n', '\n'),
    originalTray.replace('.icon_as_template(true)', '.icon_as_template(false)'), 'only the tray icon rendering mode may change')
  allowed.add(trayBuilder)
  const unexpected = files.filter(file => !file.startsWith('packaging/') && !allowed.has(file))
  assert.deepEqual(unexpected, [], 'changes exceed branding, seed and packaging scope')
  const original = JSON.parse(stripJsonc(execFileSync('git', ['show', `${baseline}:apps/desktop/src-tauri/resources/manifest.jsonc`], { cwd: root, encoding: 'utf8' })))
  const current = JSON.parse(stripJsonc(readFileSync(path.join(resources, 'manifest.jsonc'), 'utf8')))
  assert.deepEqual(current.engines, original.engines)
  assert.deepEqual(current.dependencies, original.dependencies)
  const forbidden = ['@hanamesh/dsh-app-host', '@hanamesh/hanamesh']
  for (const name of forbidden) {
    assert(!readFileSync(path.join(root, 'pnpm-lock.yaml'), 'utf8').includes(name), `${name} remains in the lockfile`)
    assert(!current.plugins['built-in'].some(entry => entry.package === name || entry.id === name), `${name} remains in the seed manifest`)
  }
  assert(!current.plugins['built-in'].some(entry => entry.package === '@hanamesh/brand' || entry.id === '@hanamesh/brand'),
    'the desktop profile must activate the language pack separately from the Brand visual plugin')
  process.stdout.write(`${JSON.stringify({ baseline, ownedFiles: files, implementationChanges: 2, corePolicy: 'upstream' })}\n`)
}

function run(args, extra = {}) {
  const result = spawnSync('pnpm', args, {
    cwd: root,
    stdio: 'inherit',
    shell: process.platform === 'win32',
    env: { ...process.env, CI: 'true', ...extra },
  })
  if (result.error)
    throw result.error
  assert.equal(result.status, 0, `pnpm ${args.join(' ')} failed`)
}

function prepare() {
  const file = path.join(resources, 'manifest.jsonc')
  let raw = readFileSync(file, 'utf8')
  const manifest = JSON.parse(stripJsonc(raw))
  for (const [name, version, label, repo] of profilePackages) {
    const seed = { id: name, package: name, spec: `${name}@${version}`, name: label, repo: `https://github.com/yzsnstotz/${repo}` }
    const installed = manifest.plugins['built-in'].find(entry => entry.id === seed.id)
    if (installed) {
      assert.deepEqual(installed, seed, 'HanaMesh seed configuration changed')
    }
    else {
      const boundary = '\n    ],\n    "preset": ['
      assert.equal(raw.split(boundary).length - 1, 1, 'upstream built-in manifest boundary changed')
      const entry = JSON.stringify(seed, null, 2).split('\n').map(line => `      ${line}`).join('\n')
      raw = raw.replace(boundary, `,\n${entry}${boundary}`)
    }
  }
  const market = manifest.plugins.preset.find(entry => entry.id === 'dshmarket')
  assert(market, 'upstream dshmarket preset is missing')
  assert.equal(market.checked, false, 'upstream market selection changed')
  const start = raw.indexOf('"id": "dshmarket"')
  const end = raw.indexOf('\n      }', start)
  assert(start >= 0 && end > start, 'upstream market configuration changed')
  const block = raw.slice(start, end)
  raw = raw.slice(0, start) + block.replace('"recommended": true', '"recommended": false') + raw.slice(end)
  writeFileSync(file, raw)
}

function brand() {
  const index = path.join(desktop, 'dist/index.html')
  const html = readFileSync(index, 'utf8')
  const title = '<title>Deepseek Harness Desktop</title>'
  assert.equal(html.split(title).length - 1, 1, 'upstream built HTML title changed')
  writeFileSync(index, html.replace(title, '<title>HanaMesh</title>'))
  copyFileSync(path.join(root, 'packaging/favicon.svg'), path.join(desktop, 'dist/favicon.svg'))
}

function verifyOrigins(name, packageRoot, patch, target = channel) {
  const config = patch.replace(/^[ \t]*#.*$/gm, '')
  const keys = [...config.matchAll(/\b([A-Za-z]\w*Origin)['"]?[ \t]*:/g)].map(match => match[1])
  const rows = [...config.matchAll(/^[ \t]+(serverOrigin|websiteOrigin):[ \t]+(https:\/\/[^\s#]+)[ \t]*(?:#.*)?$/gm)]
  assert.deepEqual(keys, rows.map(match => match[1]), `${name} has an unrecognized origin declaration`)
  assert.equal(new Set(keys).size, keys.length, `${name} has duplicate origin declarations`)
  const configured = Object.fromEntries(rows.map(([, key, value]) => [key, value]))

  if (name === '@hanamesh/market' && target === 'production') {
    assert.deepEqual(configured, {}, 'production Market must use its package defaults')
    assert.equal(patch.split(marketConfig).length - 1, 1, 'Market default configuration changed')
    const service = readFileSync(path.join(packageRoot, 'lib/service.js'), 'utf8')
    for (const [key, origin] of Object.entries(originsByChannel.production))
      assert(service.includes(`${key}:config.${key}??'${origin}'`), `Market default ${key} changed`)
    return originsByChannel.production
  }

  const expected = name === '@hanamesh/core' || name === '@hanamesh/market' ? originsByChannel[target] : null
  assert.deepEqual(configured, expected ?? {}, `${name} origins do not match the ${target} channel`)
  return expected
}

function verifySeeds(resourceRoot = resources) {
  const modules = path.join(resourceRoot, 'node_modules')
  const manifest = JSON.parse(stripJsonc(readFileSync(path.join(resourceRoot, 'manifest.jsonc'), 'utf8')))
  const packages = []
  function inspect(directory) {
    const metadata = path.join(directory, 'package.json')
    if (existsSync(metadata)) {
      const raw = readFileSync(metadata, 'utf8')
      const pkg = JSON.parse(raw)
      packages.push({ path: path.relative(modules, metadata).split(path.sep).join('/'), name: pkg.name, version: pkg.version, sha256: createHash('sha256').update(raw).digest('hex') })
      assert.notEqual(pkg.name, '@hanamesh/dsh-app-host', 'AppHost must not be packaged')
      assert.notEqual(pkg.name, '@hanamesh/hanamesh', 'old aggregate seed must not be packaged')
      assert.notEqual(pkg.name, '@hanamesh/brand', 'the visual Brand plugin must not be packaged with the locale entry')
      for (const field of ['dependencies', 'optionalDependencies', 'peerDependencies'])
        assert(!Object.hasOwn(pkg[field] ?? {}, '@hanamesh/dsh-app-host'), `${pkg.name} requires AppHost`)
    }
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      assert(!entry.isSymbolicLink(), `packaged resources must be materialized: ${path.join(directory, entry.name)}`)
      if (entry.isDirectory())
        inspect(path.join(directory, entry.name))
    }
  }
  inspect(modules)
  const deployedPackages = []
  for (const [name, version] of profilePackages) {
    const packageRoot = path.resolve(modules, name)
    const pkg = JSON.parse(readFileSync(path.join(packageRoot, 'package.json'), 'utf8'))
    assert.equal(pkg.name, name, `${name} metadata identifies a different package`)
    assert.equal(pkg.version, version, `${name} version differs from the approved seed`)
    const entries = manifest.plugins['built-in'].filter(entry => entry.package === name)
    assert.equal(entries.length, 1, `${name} must have one built-in entry`)
    assert.equal(entries[0].spec, `${name}@${version}`)
    const profile = path.resolve(packageRoot, pkg.dsh.bundle.patch)
    assert(profile.startsWith(`${packageRoot}${path.sep}`), `${name} patch escapes its package`)
    const patch = readFileSync(profile, 'utf8')
    assert(!patch.includes('@hanamesh/dsh-app-host'), `${name} patch still inserts AppHost`)
    const origins = verifyOrigins(name, packageRoot, patch)
    deployedPackages.push({ name, version, origins, patchSha256: createHash('sha256').update(patch).digest('hex') })
  }
  const localeRoot = path.join(modules, localePack[0])
  const localeMetadata = JSON.parse(readFileSync(path.join(localeRoot, 'package.json'), 'utf8'))
  assert.equal(localeMetadata.dsh.client.platform, 'web')
  assert.deepEqual(localeMetadata.dsh.client.inject, ['@deepseek-ai/dsh-client-locale'])
  assert.equal(localeMetadata.exports['./client'], './lib/client.js')
  const localeClient = readFileSync(path.join(localeRoot, 'lib/client.js'))
  const deployedLocalePack = { ...deployedPackages.pop(), clientSha256: createHash('sha256').update(localeClient).digest('hex') }
  for (const name of ['@hanamesh/dsh-app-host', '@hanamesh/hanamesh'])
    assert(!manifest.plugins['built-in'].some(entry => entry.package === name || entry.id === name), `${name} remains in the deployed manifest`)

  const core = JSON.parse(readFileSync(path.join(modules, '@hanamesh/core/package.json'), 'utf8'))
  assert(!core.hanameshSuite?.components.some(row => row.moduleName === '@hanamesh/dsh-app-host'), 'Core needs a release that no longer requires AppHost')
  const members = core.hanameshSuite.components.map(row => row.moduleName)
  assert.deepEqual(new Set([core.name, ...members]), new Set(seeds.map(([name]) => name)), 'seed combination differs from the Core suite declaration')
  for (const file of ['suite.profile.json', 'suite.manifest.json']) {
    const profile = path.join(modules, '@hanamesh/core/profile', file)
    if (existsSync(profile)) {
      const data = JSON.parse(readFileSync(profile, 'utf8'))
      assert(!data.components.some(row => row.moduleName === '@hanamesh/dsh-app-host'), `Core ${file} still requires AppHost`)
      assert.deepEqual(new Set(data.components.map(row => row.moduleName)), new Set(members), `Core ${file} members differ from its package declaration`)
    }
  }
  packages.sort((a, b) => a.path.localeCompare(b.path, 'en'))
  process.stdout.write(`${JSON.stringify({ resourceRoot: path.resolve(resourceRoot), channel, packages: packages.length, packageMetadataSha256: createHash('sha256').update(JSON.stringify(packages)).digest('hex'), seeds: deployedPackages, localePack: deployedLocalePack, appHostPresent: false })}\n`)
}

function applyStagingOrigins(modules = path.join(resources, 'node_modules')) {
  const coreProfile = path.join(modules, '@hanamesh/core/profile/cordis.patch.yml')
  const marketProfile = path.join(modules, '@hanamesh/market/cordis.patch.yml')
  let corePatch = readFileSync(coreProfile, 'utf8')
  const marketPatch = readFileSync(marketProfile, 'utf8')
  const marketOrigins = []
  for (const [key, origin] of Object.entries(originsByChannel.staging)) {
    const before = `${key}: ${originsByChannel.production[key]}`
    assert.equal(corePatch.split(before).length - 1, 1, `Core packaging anchor changed: ${before}`)
    corePatch = corePatch.replace(before, `${key}: ${origin}`)
    marketOrigins.push(`        ${key}: ${origin}`)
  }
  assert.equal(marketPatch.split(marketConfig).length - 1, 1, 'Market packaging configuration anchor changed')
  const stagingMarket = marketConfig.replace('config: {}', ['config:', ...marketOrigins].join('\n'))
  writeFileSync(coreProfile, corePatch)
  writeFileSync(marketProfile, marketPatch.replace(marketConfig, stagingMarket))
}

// Dry per-channel origin check (owner 11-30 test trim, addition C): fetch the exact Core and Market seed
// tarballs, apply each channel's packaging transform to a scratch copy and verify the origins the bundle
// would ship, plus that no origin of the other channel survives. No frontend build, no Tauri bundle, no DMG.
function dryOrigins(cacheRoot) {
  const scratch = mkdtempSync(path.join(tmpdir(), 'hanamesh-dry-origins-'))
  try {
    const pristine = path.join(scratch, 'pristine')
    for (const [name, version] of seeds.filter(([name]) => name === '@hanamesh/core' || name === '@hanamesh/market')) {
      const target = path.join(pristine, name)
      mkdirSync(target, { recursive: true })
      let tarball
      if (cacheRoot) {
        tarball = path.join(cacheRoot, `${name.slice(1).replace('/', '-')}-${version}.tgz`)
      }
      else {
        const packed = spawnSync('npm', ['pack', `${name}@${version}`, '--silent', '--pack-destination', scratch], { cwd: scratch, encoding: 'utf8', shell: process.platform === 'win32' })
        assert.equal(packed.status, 0, `npm pack ${name}@${version} failed: ${packed.stderr}`)
        tarball = path.join(scratch, packed.stdout.trim().split('\n').pop())
      }
      execFileSync('tar', ['-xzf', tarball, '-C', target, '--strip-components=1'])
      assert.equal(JSON.parse(readFileSync(path.join(target, 'package.json'), 'utf8')).version, version, `${name} tarball differs from the approved seed`)
    }
    const patches = { '@hanamesh/core': 'profile/cordis.patch.yml', '@hanamesh/market': 'cordis.patch.yml' }
    const report = []
    for (const target of ['staging', 'production']) {
      const modules = path.join(scratch, target)
      cpSync(pristine, modules, { recursive: true })
      if (target === 'staging')
        applyStagingOrigins(modules)
      const other = originsByChannel[target === 'staging' ? 'production' : 'staging']
      for (const [name, file] of Object.entries(patches)) {
        const packageRoot = path.join(modules, name)
        const patch = readFileSync(path.join(packageRoot, file), 'utf8')
        const origins = verifyOrigins(name, packageRoot, patch, target)
        for (const origin of Object.values(other))
          assert(!patch.split('\n').filter(line => !/^[ \t]*#/.test(line)).join('\n').includes(origin), `${target} ${name} still carries ${origin}`)
        report.push({ channel: target, name, origins })
      }
    }
    process.stdout.write(`${JSON.stringify({ dryOrigins: 'PASS', report })}\n`)
  }
  finally {
    rmSync(scratch, { recursive: true, force: true })
  }
}

function assets() {
  if (channel === 'staging')
    applyStagingOrigins()
  verifySeeds()
  brand()
}

const [command, ...args] = process.argv.slice(2)
switch (command) {
  case 'prepare':
    prepare()
    break
  case 'verify':
    verify()
    break
  case 'brand':
    brand()
    break
  case 'verify-seeds':
    verifySeeds(args[0] ? path.resolve(args[0]) : resources)
    break
  case 'assets':
    assets()
    break
  case 'dry-origins':
    dryOrigins(args[0] ? path.resolve(args[0]) : undefined)
    break
  case 'frontend':
    prepare()
    run(['build:plugins'])
    run(['--filter', 'dsh-desktop', 'build'])
    assets()
    break
  case 'build': {
    prepare()
    verify()
    dryOrigins()
    run(['build:plugins'])
    run(['--filter', 'dsh-desktop', 'build'])
    assets()
    const config = path.join(root, 'packaging/tauri.hanamesh.conf.json')
    const channelConfig = channel === 'staging'
      ? ['--config', JSON.stringify({ identifier: 'com.hanamesh.desktop.staging', productName: 'HanaMesh Staging' })]
      : []
    const macConfig = []
    if (process.platform === 'darwin') {
      const macBundle = JSON.parse(readFileSync(path.join(desktop, 'src-tauri/tauri.macos-bundle.conf.json'), 'utf8'))
      macConfig.push('--config', JSON.stringify({
        bundle: {
          resources: { 'target/electron': null },
          macOS: { files: macBundle.bundle.macOS.files },
        },
      }))
    }
    const windowsConfig = process.platform === 'win32'
      ? ['--config', writeWindowsInstallerConfig(path.join(desktop, 'src-tauri'))]
      : []
    run(['tauri', 'build', '--config', config, ...channelConfig, ...macConfig, ...windowsConfig, ...args], { DSH_DISTRO_MANAGED: '1', CARGO_TARGET_DIR: path.join(desktop, 'src-tauri/target') })
    break
  }
  default:
    throw new Error('Usage: node packaging/hanamesh.mjs prepare|verify|brand|verify-seeds [resources path]|assets|dry-origins [tarball dir]|frontend|build [tauri build options]')
}
