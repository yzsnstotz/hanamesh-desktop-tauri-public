import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { Script } from 'node:vm'
import U3 from './u3-hero.cjs'
import { stripJsonc } from '../scripts/bundle-metadata.mjs'
import { deploySidebarBrand, sidebarBrandEntry, verifySidebarBrandFiles, verifySidebarBrandManifest } from './sidebar-brand.mjs'
import { installerIdentity, stageInstaller, verifyDelivery, verifyMacInstaller } from './verify-installer.mjs'
import { writeWindowsInstallerConfig } from './windows-installer.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const desktop = path.join(root, 'apps/desktop')
const resources = path.join(desktop, 'src-tauri/resources')
const seeds = [
  ['@hanamesh/core', '0.6.0', 'HanaMesh Core', 'hanamesh-core'],
  ['@hanamesh/market', '0.4.0', 'HanaMesh Market', 'hanamesh-core'],
  ['@hanamesh/usage', '0.5.0', 'HanaMesh Usage', 'hanamesh-usage'],
  ['@hanamesh/theme', '0.2.1', 'HanaMesh Theme', 'hanamesh-core'],
]
const suite = ['@hanamesh/hanamesh', '0.2.2']
const localePack = ['@hanamesh/brand-locales', '0.2.1', 'HanaMesh Desktop Languages', 'hanamesh-brand']
const profilePackages = [...seeds, localePack]
const channelPatch = 'hanamesh-channel.patch.yml'
const heroPreload = 'hanamesh-u3-hero.cjs'
const channel = process.env.HANAMESH_CHANNEL ?? 'staging'
assert(['staging', 'production'].includes(channel), 'HANAMESH_CHANNEL must be staging or production')
const originsByChannel = {
  staging: { serverOrigin: 'https://staging-api.hanamesh.com', websiteOrigin: 'https://staging.hanamesh.com' },
  production: { serverOrigin: 'https://api.hanamesh.com', websiteOrigin: 'https://market.hanamesh.com' },
}
const approvedDistroEnv = Object.freeze({ DSH_DISTRO_MANAGED: '1' })
const marketConfig = "    - id: hanamesh-market\n      name: '@hanamesh/market'\n      config: {}"

function approvedFile(ref, file, encoding = 'utf8') {
  return execFileSync('git', ['show', `${ref}:${file}`], { cwd: root, encoding, maxBuffer: 8 * 1024 * 1024 })
}

function verifyMacIconFiles() {
  for (const file of ['packaging/icon-macos.png', 'packaging/icon.icns']) {
    assert(readFileSync(path.join(root, file)).equals(approvedFile(dlg2Baseline, file, 'buffer')),
      `check 2 C4: ${file} differs from the reviewed no-border DLG2 artwork`)
  }
}

const dlg2Baseline = '70eddb679e46e5cb4f29f69be6ff6a265e3c902b'

function verify() {
  const baseline = '0e94af32828ace6f7c0403b41986b91eb141229d'
  verifyMacIconFiles()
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
    'scripts/sign-on-mini.sh',
    'scripts/macos-bundle-parity.py',
    'apps/desktop/src-tauri/src/config/manifest.rs',
    'apps/desktop/src-tauri/src/service/plugin/mod.rs',
    'apps/desktop/src-tauri/src/service/plugin/install/mod.rs',
    'apps/desktop/src-tauri/src/service/profile/carrier.mjs',
    'apps/desktop/src-tauri/src/service/profile/carrier.test.cjs',
    'apps/desktop/src-tauri/src/service/plugin/preset.rs',
    'apps/desktop/src-tauri/src/service/workflow/launch.rs',
    'docs/releases/desktop-hanamesh-suite.md',
  ])
  const overlay = JSON.parse(readFileSync(path.join(root, 'packaging/tauri.hanamesh.conf.json'), 'utf8'))
  const ico = '../../../packaging/icon.ico'
  const nsis = overlay.bundle.windows.nsis
  assert.deepEqual(overlay.bundle.icon.filter(icon => icon.endsWith('.ico')), [ico], 'check 3 C5: application ICO configuration changed')
  assert.equal(nsis.installerIcon, ico, 'check 3 C5: NSIS installer ICO changed')
  assert.equal(nsis.uninstallerIcon, ico, 'check 3 C5: NSIS uninstaller ICO changed')
  assert.equal(overlay.bundle.resources['../../../packaging/32x32.png'], 'icons/hanamesh.png',
    'check 3 C5: Windows notification icon resource mapping changed')
  assert.equal(overlay.plugins.notifications.windows.iconPath, 'icons/hanamesh.png',
    'check 3 C5: Windows notification icon configuration changed')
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
  const dockHide = '                    crate::desktop::activation::on_window_hidden(window, &close_action);\n'
  assert.equal(originalTray.split(dockHide).length, 2, 'U2: upstream macOS close handling changed')
  assert.equal(readFileSync(path.join(root, trayBuilder), 'utf8').replaceAll('\r\n', '\n'),
    originalTray.replace('.icon_as_template(true)', '.icon_as_template(false)').replace(dockHide, ''),
    'tray icon rendering mode and U2 (keep the Dock icon on close) are the only changes')
  allowed.add(trayBuilder)
  const showWindow = 'apps/desktop/src-tauri/src/utils/mod.rs'
  const rearm = `        // set_regular_policy 无条件清掉了推迟标志，全屏恢复后需按需挂回，
        // 否则用户退出全屏时 Accessory 永不生效。
        #[cfg(target_os = "macos")]
        crate::desktop::activation::rearm_pending_accessory_if_fullscreen(&window);
`
  const originalShow = execFileSync('git', ['show', `${baseline}:${showWindow}`], { cwd: root, encoding: 'utf8' })
  assert.equal(originalShow.split(rearm).length, 2, 'U2: upstream macOS window restore changed')
  assert.equal(readFileSync(path.join(root, showWindow), 'utf8').replaceAll('\r\n', '\n'), originalShow.replace(rearm, ''),
    'U2: only the macOS Dock hiding re-arm may be removed')
  allowed.add(showWindow)
  const constants = 'apps/desktop/src-tauri/src/config/constants.rs'
  const homeName = 'pub const DSH_HOME_DIR_NAME: &str = ".dsh";'
  const originalConstants = execFileSync('git', ['show', `${baseline}:${constants}`], { cwd: root, encoding: 'utf8' })
  assert.equal(originalConstants.split(homeName).length, 2, 'U1: upstream DSH home constant changed')
  assert.equal(readFileSync(path.join(root, constants), 'utf8').replaceAll('\r\n', '\n'),
    originalConstants.replace(homeName, 'pub const DSH_HOME_DIR_NAME: &str = concat!(".", env!("DSH_APP_IDENTIFIER"));'),
    'U1: only the default DSH home directory name may change')
  allowed.add(constants)
  const launch = 'apps/desktop/src-tauri/src/service/workflow/launch.rs'
  const tauriSource = 'apps/desktop/src-tauri/src'
  const approvedSource = new Map([
    [`${tauriSource}/config/manifest.rs`, 'C12'],
    [`${tauriSource}/service/plugin/mod.rs`, 'C12'],
    [`${tauriSource}/service/plugin/preset.rs`, 'C12/C13'],
    [`${tauriSource}/service/plugin/install/mod.rs`, 'C13'],
    [`${tauriSource}/service/profile/carrier.mjs`, 'C13'],
    [`${tauriSource}/service/profile/carrier.test.cjs`, 'C13'],
    ['scripts/build-plugins.ts', 'C14'],
    ['scripts/build-plugins.test.mjs', 'C14'],
  ])
  for (const [file, clauses] of approvedSource) {
    const expected = approvedFile(dlg2Baseline, file)
    const current = readFileSync(path.join(root, file), 'utf8').replaceAll('\r\n', '\n')
    if (current !== expected) {
      const lines = expected.split('\n')
      const working = current.split('\n')
      const firstDifference = lines.findIndex((line, index) => working[index] !== line)
      const line = firstDifference === -1 ? lines.length + 1 : firstDifference + 1
      assert.fail(`check 4 ${clauses}: ${file}:${line} differs from the approved DLG2 source`)
    }
  }
  const originalLaunch = approvedFile(dlg2Baseline, launch)
  const edits = [
    ['    let native_bridge = if config::asar_ancestor(&dsh_binary_path).is_some() {', `    let hero_preload = if option_env!("HANAMESH_HERO_U3").is_some() {
        let path = resources
            .as_ref()
            .ok_or("U3_HERO_RESOURCES_MISSING: desktop resource directory unavailable")?
            .join("resources")
            .join("hanamesh-u3-hero.cjs");
        if !path.is_file() {
            return Err("U3_HERO_PRELOAD_MISSING: packaged hero hook unavailable".to_string());
        }
        Some(path)
    } else {
        None
    };
`],
    ['                        if let Some(bridge) = &native_bridge {', `                        if let Some(preload) = &hero_preload {
                            args.splice(
                                0..0,
                                [
                                    OsString::from("--require"),
                                    preload.as_os_str().to_os_string(),
                                ],
                            );
                        }
`],
  ]
  let expectedLaunch = originalLaunch
  for (const [anchor, inserted] of edits) {
    assert.equal(expectedLaunch.split(anchor).length, 2, 'U3: upstream launch anchor changed')
    expectedLaunch = expectedLaunch.replace(anchor, inserted + anchor)
  }
  assert.equal(readFileSync(path.join(root, launch), 'utf8').replaceAll('\r\n', '\n'),
    expectedLaunch, 'check 4 C12/C13 and U3: only the staged hero preload path and argument may be added to DLG2 launch')

  const unexpected = files.filter(file => !file.startsWith('packaging/') && !allowed.has(file))
  assert.deepEqual(unexpected, [], 'changes exceed branding, seed and packaging scope')
  const original = JSON.parse(stripJsonc(execFileSync('git', ['show', `${baseline}:apps/desktop/src-tauri/resources/manifest.jsonc`], { cwd: root, encoding: 'utf8' })))
  const current = JSON.parse(stripJsonc(readFileSync(path.join(resources, 'manifest.jsonc'), 'utf8')))
  assert.deepEqual(current.engines, original.engines)
  assert.deepEqual(current.dependencies, original.dependencies)
  const forbidden = ['@hanamesh/dsh-app-host']
  for (const name of forbidden) {
    assert(!readFileSync(path.join(root, 'pnpm-lock.yaml'), 'utf8').includes(name), `${name} remains in the lockfile`)
    assert(!current.plugins['built-in'].some(entry => entry.package === name || entry.id === name), `${name} remains in the seed manifest`)
  }
  verifyManifestSuite(current)
  verifySidebarBrandManifest(current)
  assert(!current.plugins['built-in'].some(entry => entry.package === '@hanamesh/brand' || entry.id === '@hanamesh/brand'),
    'the desktop profile must activate the language pack separately from the Brand visual plugin')
  const implementationFiles = files.filter(file => !file.startsWith('packaging/') && /\.(?:rs|ts|tsx|mjs|cjs|js)$/.test(file))
  process.stdout.write(`${JSON.stringify({ baseline, ownedFiles: files, implementationChanges: implementationFiles.length, implementationFiles, corePolicy: 'upstream', '2 C4 artwork': 'PASS', '3 C5 config': 'PASS', '4 C12/C13/C14': 'PASS' })}\n`)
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

function verifyManifestSuite(manifest) {
  const [name, version] = suite
  assert.deepEqual(manifest.plugins['first-launch'], [name], 'first launch must install only the published suite')
  const items = manifest.plugins.preset.filter(entry => entry.id === name)
  assert.equal(items.length, 1, 'suite must have one native preset')
  assert.equal(items[0].package, name)
  assert.equal(items[0].spec, `${name}@${version}`)
  const roots = new Set([name, ...seeds.map(([member]) => member)])
  assert(!manifest.plugins['built-in'].some(entry => roots.has(entry.package ?? entry.id)),
    'suite and its members must remain native-managed')
}

function prepare() {
  const file = path.join(resources, 'manifest.jsonc')
  let raw = readFileSync(file, 'utf8')
  const manifest = JSON.parse(stripJsonc(raw))
  verifyManifestSuite(manifest)
  for (const [name, version, label, repo] of [localePack]) {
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

function heroPreloadSource() {
  return readFileSync(new URL('./u3-hero.cjs', import.meta.url), 'utf8')
}

function verifyHeroAnchors(bundle = U3.resolveBundle(path.join(root, 'package.json'))) {
  const before = readFileSync(bundle, 'utf8')
  const after = U3.rewriteHero(before)
  new Script(after, { filename: 'U3 branded conversation client' })
  const sha256 = source => createHash('sha256').update(source).digest('hex')
  process.stdout.write(`${JSON.stringify({ U3: 'PASS', bundle, originalSha256: sha256(before), patchedSha256: sha256(after) })}\n`)
}

async function verifySeeds(resourceRoot = resources) {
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
  verifyManifestSuite(manifest)
  verifySidebarBrandManifest(manifest)
  verifySidebarBrandFiles(modules)
  if (resourceRoot !== resources) {
    assert.equal(readFileSync(path.join(resourceRoot, heroPreload), 'utf8'),
      heroPreloadSource(), 'U3: packaged launch hook differs from the verified source')
  }
  const [suiteName, suiteVersion] = suite
  const aggregate = packages.filter(entry => entry.name === suiteName)
  assert.deepEqual(aggregate.map(({version}) => version), [suiteVersion])
  const suiteRoot = path.join(modules, suiteName)
  const suiteMetadata = JSON.parse(readFileSync(path.join(suiteRoot, 'package.json'), 'utf8'))
  const suitePatch = readSuitePatch(modules)
  const channelDefaults = readFileSync(path.join(modules, channelPatch), 'utf8')
  assert.equal(channelDefaults, effectiveChannelPatch(suitePatch, channel), 'packaged profile defaults differ from the intended channel')
  const membersInPatch = [...suitePatch.matchAll(/^      name: '(@hanamesh\/[a-z-]+)'$/gm)].map(match => match[1])
  const requested = new Set(seeds.map(([name]) => name))
  assert.equal(membersInPatch.length, requested.size)
  assert.deepEqual(new Set(membersInPatch), requested, 'suite profile inserts changed')
  assert.deepEqual(new Set(Object.keys(suiteMetadata.dependencies)), requested, 'suite dependency closure changed')
  assert(!suitePatch.includes('@hanamesh/dsh-app-host'), 'suite patch includes AppHost')
  const deployedPackages = []
  for (const [name, version] of profilePackages) {
    const packageRoot = path.resolve(modules, name)
    const pkg = JSON.parse(readFileSync(path.join(packageRoot, 'package.json'), 'utf8'))
    assert.equal(pkg.name, name, `${name} metadata identifies a different package`)
    assert.equal(pkg.version, version, `${name} version differs from the approved seed`)
    const entries = manifest.plugins['built-in'].filter(entry => entry.package === name)
    if (name === localePack[0]) {
      assert.equal(entries.length, 1, `${name} must have one built-in entry`)
      assert.equal(entries[0].spec, `${name}@${version}`)
    } else {
      assert.equal(entries.length, 0, `${name} is a dependency of the suite`)
    }
    const profile = path.resolve(packageRoot, pkg.dsh.bundle.patch)
    assert(profile.startsWith(`${packageRoot}${path.sep}`), `${name} patch escapes its package`)
    const patch = readFileSync(profile, 'utf8')
    assert(!patch.includes('@hanamesh/dsh-app-host'), `${name} patch still inserts AppHost`)
    verifyOrigins(name, packageRoot, patch, 'production')
    const origins = name === '@hanamesh/core' || name === '@hanamesh/market' ? originsByChannel[channel] : null
    deployedPackages.push({ name, version, origins, patchSha256: createHash('sha256').update(patch).digest('hex') })
  }
  const localeRoot = path.join(modules, localePack[0])
  const localeMetadata = JSON.parse(readFileSync(path.join(localeRoot, 'package.json'), 'utf8'))
  assert.equal(localeMetadata.dsh.client.platform, 'web')
  assert.deepEqual(localeMetadata.dsh.client.inject, ['@deepseek-ai/dsh-client-locale'])
  assert.equal(localeMetadata.exports['./client'], './lib/client.js')
  const localeClient = readFileSync(path.join(localeRoot, 'lib/client.js'))
  const deployedLocalePack = { ...deployedPackages.pop(), clientSha256: createHash('sha256').update(localeClient).digest('hex') }
  for (const name of ['@hanamesh/dsh-app-host'])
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
  const usageConsent = await verifyUsageDefault(resourceRoot)
  packages.sort((a, b) => a.path.localeCompare(b.path, 'en'))
  process.stdout.write(`${JSON.stringify({ resourceRoot: path.resolve(resourceRoot), channel, packages: packages.length, packageMetadataSha256: createHash('sha256').update(JSON.stringify(packages)).digest('hex'), suite: { name: suiteName, version: suiteVersion }, seeds: deployedPackages, localePack: deployedLocalePack, sidebarBrand: sidebarBrandEntry.spec, appHostPresent: false, '5 C17': usageConsent })}\n`)
}

async function verifyUsageDefault(resourceRoot) {
  const core = path.join(resourceRoot, 'node_modules', '@hanamesh/core')
  const contracts = path.join(core, 'lib/contracts.js')
  const { INITIAL_CORE_SNAPSHOT } = await import(pathToFileURL(contracts))
  assert.deepEqual(INITIAL_CORE_SNAPSHOT?.consent, { state: 'granted', changedAt: null },
    'check 5 C17: packaged Core must default to granted with no recorded choice')
  return INITIAL_CORE_SNAPSHOT.consent
}

function readSuitePatch(modules) {
  const dir = path.join(modules, suite[0])
  const pkg = JSON.parse(readFileSync(path.join(dir, 'package.json'), 'utf8'))
  assert.equal(pkg.name, suite[0])
  assert.equal(pkg.version, suite[1])
  const patch = path.resolve(dir, pkg.dsh.bundle.patch)
  assert(patch.startsWith(`${dir}${path.sep}`), 'suite patch escapes its package')
  return readFileSync(patch, 'utf8')
}

function effectiveChannelPatch(suitePatch, target) {
  const coreEntry = /^    - id: hanamesh-core\n      name: '@hanamesh\/core'\n      config:\n((?:        [^\n]+\n)+)/m.exec(suitePatch)
  assert(coreEntry, 'suite Core configuration changed')
  assert.equal(suitePatch.split(marketConfig).length - 1, 1, 'suite Market configuration changed')
  let coreConfig = coreEntry[1]
  for (const [key, origin] of Object.entries(originsByChannel.staging)) {
    const before = `${key}: ${originsByChannel.production[key]}`
    assert.equal(coreConfig.split(before).length - 1, 1, `suite Core origin changed: ${key}`)
    coreConfig = coreConfig.replace(before, `${key}: ${origin}`)
  }
  if (target === 'production') return '[]\n'
  const market = Object.entries(originsByChannel.staging).map(([key, origin]) => `    ${key}: ${origin}`).join('\n')
  return `- id: hanamesh-core\n  name: '@hanamesh/core'\n  config:\n${coreConfig.replace(/^        /gm, '    ')}- id: hanamesh-market\n  name: '@hanamesh/market'\n  config:\n${market}\n`
}

// Dry per-channel origin check (owner 11-30 test trim, addition C): fetch the exact Core and Market seed
// tarballs, apply each channel's packaging transform to a scratch copy and verify the origins the bundle
// would ship, plus that no origin of the other channel survives. No frontend build, no Tauri bundle, no DMG.
function dryOrigins(cacheRoot) {
  const scratch = mkdtempSync(path.join(tmpdir(), 'hanamesh-dry-origins-'))
  try {
    const pristine = path.join(scratch, 'pristine')
    for (const [name, version] of [suite, ...seeds.filter(([name]) => name === '@hanamesh/core' || name === '@hanamesh/market')]) {
      const target = path.join(pristine, name)
      mkdirSync(target, { recursive: true })
      let tarball
      if (cacheRoot) {
        tarball = path.join(cacheRoot, `${name.slice(1).replace('/', '-')}-${version}.tgz`)
      } else {
        const packed = spawnSync('npm', ['pack', `${name}@${version}`, '--silent', '--pack-destination', scratch], { cwd: scratch, encoding: 'utf8', shell: process.platform === 'win32' })
        assert.equal(packed.status, 0, `npm pack ${name}@${version} failed: ${packed.stderr}`)
        tarball = path.join(scratch, packed.stdout.trim().split('\n').pop())
      }
      execFileSync('tar', ['-xzf', tarball, '-C', target, '--strip-components=1'])
      assert.equal(JSON.parse(readFileSync(path.join(target, 'package.json'), 'utf8')).version, version)
    }
    const patch = readSuitePatch(pristine)
    const report = []
    for (const [name, file] of Object.entries({ '@hanamesh/core': 'profile/cordis.patch.yml', '@hanamesh/market': 'cordis.patch.yml' })) {
      const dir = path.join(pristine, name)
      verifyOrigins(name, dir, readFileSync(path.join(dir, file), 'utf8'), 'production')
      for (const target of ['staging', 'production'])
        report.push({ channel: target, name, origins: originsByChannel[target] })
    }
    const staging = effectiveChannelPatch(patch, 'staging')
    for (const origin of Object.values(originsByChannel.staging)) assert.equal(staging.split(origin).length - 1, 2)
    for (const origin of Object.values(originsByChannel.production)) assert(!staging.includes(origin))
    assert.equal(effectiveChannelPatch(patch, 'production'), '[]\n')
    process.stdout.write(`${JSON.stringify({ dryOrigins: 'PASS', report })}\n`)
  } finally {
    rmSync(scratch, { recursive: true, force: true })
  }
}

async function assets() {
  const modules = path.join(resources, 'node_modules')
  deploySidebarBrand(modules)
  writeFileSync(path.join(modules, channelPatch), effectiveChannelPatch(readSuitePatch(modules), channel))
  await verifySeeds()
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
    await verifySeeds(args[0] ? path.resolve(args[0]) : resources)
    break
  case 'assets':
    await assets()
    break
  case 'verify-u3':
    verifyHeroAnchors(args[0])
    break
  case 'dry-origins':
    dryOrigins(args[0] ? path.resolve(args[0]) : undefined)
    break
  case 'verify-installer': {
    assert(args.length === 1 || args.length === 2, 'verify-installer <mounted .app> [version]')
    verifyMacIconFiles()
    const installer = verifyMacInstaller(args[0], installerIdentity(channel, args[1]))
    execFileSync('swift', [path.join(root, 'packaging/verify-macos-icon.swift'), path.join(root, 'packaging/icon-macos.png')], { stdio: 'inherit' })
    console.log(JSON.stringify({ ...installer, '2 C4 alpha': 'PASS' }))
    break
  }
  case 'verify-usage-default':
    assert.equal(args.length, 1, 'verify-usage-default <resources directory>')
    console.log(JSON.stringify({ '5 C17': await verifyUsageDefault(path.resolve(args[0])) }))
    break
  case 'stage-installer':
    assert(args.length === 2 || args.length === 3, 'stage-installer <native installer> <delivery directory> [version]')
    console.log(stageInstaller(args[0], args[1], installerIdentity(channel, args[2])))
    break
  case 'verify-delivery':
    assert(args.length === 1 || args.length === 2, 'verify-delivery <delivery directory> [version]')
    console.log(JSON.stringify({ '9 C22': 'PASS', installers: verifyDelivery(args[0], args[1]) }))
    break
  case 'frontend':
    prepare()
    run(['build:plugins'])
    run(['--filter', 'dsh-desktop', 'build'])
    await assets()
    break
  case 'build': {
    prepare()
    verify()
    verifyHeroAnchors()
    dryOrigins()
    run(['build:plugins'])
    run(['--filter', 'dsh-desktop', 'build'])
    await assets()
    const config = path.join(root, 'packaging/tauri.hanamesh.conf.json')
    const channelConfig = []
    if (channel === 'staging') {
      const { identifier, productName } = installerIdentity(channel)
      const channelFile = path.join(desktop, 'src-tauri/target', 'hanamesh-staging.json')
      mkdirSync(path.dirname(channelFile), { recursive: true })
      writeFileSync(channelFile, JSON.stringify({ identifier, productName }))
      channelConfig.push('--config', channelFile)
    }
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
    console.log('check 6 C18 build: DSH_DISTRO_MANAGED=' + approvedDistroEnv.DSH_DISTRO_MANAGED)
    run(['tauri', 'build', '--config', config, ...channelConfig, ...macConfig, ...windowsConfig, ...args], { ...approvedDistroEnv, HANAMESH_HERO_U3: '1', CARGO_TARGET_DIR: path.join(desktop, 'src-tauri/target') })
    break
  }
  default:
    throw new Error('Usage: node packaging/hanamesh.mjs prepare|verify|verify-u3 [client bundle]|brand|verify-seeds [resources path]|verify-installer <app> [version]|verify-usage-default <resources>|stage-installer <native installer> <delivery dir> [version]|verify-delivery <delivery dir> [version]|assets|dry-origins [tarball dir]|frontend|build [tauri build options]')
}
