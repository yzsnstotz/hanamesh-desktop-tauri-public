import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'
import { stripJsonc } from '../scripts/bundle-metadata.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const desktop = path.join(root, 'apps/desktop')
const resources = path.join(desktop, 'src-tauri/resources')
const channel = process.env.HANAMESH_CHANNEL ?? 'staging'
assert(['staging', 'production'].includes(channel), 'HANAMESH_CHANNEL must be staging or production')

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
  ])
  const unexpected = files.filter(file => !file.startsWith('packaging/') && !allowed.has(file))
  assert.deepEqual(unexpected, [], 'changes exceed branding, seed and packaging scope')
  const original = JSON.parse(stripJsonc(execFileSync('git', ['show', `${baseline}:apps/desktop/src-tauri/resources/manifest.jsonc`], { cwd: root, encoding: 'utf8' })))
  const current = JSON.parse(stripJsonc(readFileSync(path.join(resources, 'manifest.jsonc'), 'utf8')))
  assert.deepEqual(current.engines, original.engines)
  assert.deepEqual(current.dependencies, original.dependencies)
  process.stdout.write(`${JSON.stringify({ baseline, ownedFiles: files, implementationChanges: 0, corePolicy: 'upstream' })}\n`)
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
  const seed = {
    id: '@hanamesh/hanamesh',
    package: '@hanamesh/hanamesh',
    spec: '@hanamesh/hanamesh@0.1.9',
    name: 'HanaMesh',
    description: 'HanaMesh Core, Usage, AppHost and theme',
    repo: 'https://github.com/yzsnstotz/hanamesh-core',
  }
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

function assets() {
  brand()
  const modules = path.join(resources, 'node_modules')
  const suite = JSON.parse(readFileSync(path.join(modules, '@hanamesh/hanamesh/package.json'), 'utf8'))
  const core = JSON.parse(readFileSync(path.join(modules, '@hanamesh/core/package.json'), 'utf8'))
  assert.equal(suite.version, '0.1.9')
  assert.equal(core.version, '0.3.40')
  const suiteRequire = createRequire(path.join(modules, '@hanamesh/hanamesh/package.json'))
  const suiteCore = JSON.parse(readFileSync(suiteRequire.resolve('@hanamesh/core/package.json'), 'utf8'))
  assert.equal(suiteCore.version, '0.3.40', 'suite must resolve the approved Core seed')
  const appHost = JSON.parse(readFileSync(path.join(modules, '@hanamesh/dsh-app-host/package.json'), 'utf8'))
  const suiteAppHost = JSON.parse(readFileSync(suiteRequire.resolve('@hanamesh/dsh-app-host/package.json'), 'utf8'))
  assert.equal(appHost.version, '0.6.30')
  assert.equal(suiteAppHost.version, '0.6.30', 'suite must resolve the repaired AppHost seed')
  const usage = JSON.parse(readFileSync(path.join(modules, '@hanamesh/usage/package.json'), 'utf8'))
  const suiteUsage = JSON.parse(readFileSync(suiteRequire.resolve('@hanamesh/usage/package.json'), 'utf8'))
  assert.equal(usage.version, '0.3.0-rc.20')
  assert.equal(suiteUsage.version, '0.3.0-rc.20', 'suite must resolve the repaired Usage seed')
  const suiteProfile = path.join(modules, '@hanamesh/hanamesh/cordis.patch.yml')
  assert(existsSync(suiteProfile))
  if (channel === 'staging') {
    for (const profile of [suiteProfile, path.join(modules, '@hanamesh/core/profile/cordis.patch.yml')]) {
      let patch = readFileSync(profile, 'utf8')
      for (const [before, after] of [
        ['serverOrigin: https://api.hanamesh.com', 'serverOrigin: https://staging-api.hanamesh.com'],
        ['websiteOrigin: https://market.hanamesh.com', 'websiteOrigin: https://staging.hanamesh.com'],
      ]) {
        assert.equal(patch.split(before).length - 1, 1, `Core packaging anchor changed: ${before}`)
        patch = patch.replace(before, after)
      }
      writeFileSync(profile, patch)
    }
    const config = JSON.stringify({
      library: {
        sources: [{ manifestUrl: 'https://staging.hanamesh.com/catalog-source.json?view=hanamesh', enabled: true }],
        handoff: { allowedOrigins: ['https://staging.hanamesh.com'] },
      },
    })
    for (const profile of [suiteProfile, path.join(modules, '@hanamesh/dsh-app-host/profile/cordis.patch.yml')]) {
      const patch = readFileSync(profile, 'utf8')
      const anchor = 'name: \'@hanamesh/dsh-app-host\'\n      config: {}'
      const standalone = 'name: \'@hanamesh/dsh-app-host\'\n    config: {}'
      const expected = profile === suiteProfile ? anchor : standalone
      assert.equal(patch.split(expected).length - 1, 1, 'AppHost packaging anchor changed')
      writeFileSync(profile, patch.replace(expected, expected.replace('{}', config)))
    }
  }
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
  case 'assets':
    assets()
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
    run(['build:plugins'])
    run(['--filter', 'dsh-desktop', 'build'])
    assets()
    const config = path.join(root, 'packaging/tauri.hanamesh.conf.json')
    const channelConfig = channel === 'staging'
      ? ['--config', JSON.stringify({ identifier: 'com.hanamesh.desktop.staging', productName: 'HanaMesh Staging' })]
      : []
    run(['tauri', 'build', '--config', config, ...channelConfig, ...args], { DSH_DISTRO_MANAGED: '1' })
    break
  }
  default:
    throw new Error('Usage: node packaging/hanamesh.mjs prepare|verify|brand|assets|frontend|build [tauri build options]')
}
