import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { closeSync, existsSync, openSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { appendFile, mkdir, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { createServer } from 'node:net'
import path from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { verifyDesktopHero } from './first-run-hero.mjs'

const usage = 'node packaging/first-run-isolation.mjs <installed .app> <empty work dir> <download cache dir> [--loopback-origins] [--verify-hero] [--verify-release-policy]'
const [appArg, workArg, cacheArg] = process.argv.slice(2, 5)
assert(appArg && workArg && cacheArg, usage)
const loopbackOrigins = process.argv.includes('--loopback-origins')
const verifyHero = process.argv.includes('--verify-hero')
const verifyReleasePolicy = process.argv.includes('--verify-release-policy')
assert(!verifyReleasePolicy || loopbackOrigins, 'checks 5 C17 and 6 C18 require --loopback-origins')
const root = path.resolve(import.meta.dirname, '..')
const { chromium } = createRequire(path.join(root, 'package.json'))('playwright')
const app = path.resolve(appArg)
const work = path.resolve(workArg)
const plist = path.join(app, 'Contents', 'Info.plist')
const readPlist = key => execFileSync('/usr/libexec/PlistBuddy', ['-c', `Print :${key}`, plist], { encoding: 'utf8' }).trim()
const identifier = readPlist('CFBundleIdentifier')
const exe = path.join(app, 'Contents', 'MacOS', readPlist('CFBundleExecutable'))
const home = path.join(work, 'h')
const upstreamHome = path.join(home, '.dsh')
const upstreamProfile = path.join(upstreamHome, 'profiles', 'desktop')
const expectedHome = path.join(home, `.${identifier}`)
const manifest = JSON.parse(readFileSync(path.join(app, 'Contents', 'Resources', 'resources', 'manifest.jsonc'), 'utf8')
  .replace(/^\s*\/\/.*$/gm, ''))
const builtIn = manifest.plugins['built-in'].map(entry => entry.package ?? entry.id)
assert(builtIn.length > 0)

await mkdir(work)
await mkdir(upstreamProfile, { recursive: true })
await writeFile(path.join(upstreamProfile, 'package.json'), `${JSON.stringify({
  name: 'dsh-profile-desktop',
  private: true,
  dependencies: {
    '@deepseek-ai/dsh-base': '^0.2.2',
    '@oh-story/dsh': 'git+https://github.com/worldwonderer/oh-story-dsh.git#27e9c8668ad349f49959a0207c0e3b4398ff159a&path:packages/dsh-plugin',
  },
  dsh: { profile: { bundles: ['@deepseek-ai/dsh-base', '@oh-story/dsh'] } },
}, null, 2)}\n`)
const treeDigest = dir => {
  const hash = createHash('sha256')
  const walk = current => {
    for (const name of readdirSync(current).sort()) {
      const file = path.join(current, name)
      const stat = statSync(file)
      hash.update(`${path.relative(dir, file)}\0${stat.mode}\0`)
      if (stat.isDirectory()) walk(file)
      else hash.update(readFileSync(file))
    }
  }
  walk(dir)
  return hash.digest('hex')
}
const upstreamBefore = treeDigest(upstreamHome)
const report = (stage, extra = {}) => appendFile(path.join(work, 'first-run.jsonl'), `${JSON.stringify({ stage, at: new Date().toISOString(), ...extra })}\n`)
if (loopbackOrigins) {
  await mkdir(expectedHome)
  const dead = 'http://127.0.0.1:9'
  await writeFile(path.join(expectedHome, 'cordis.patch.yml'), [
    '- id: hanamesh-core', "  name: '@hanamesh/core'", '  config:', `    serverOrigin: ${dead}`, `    websiteOrigin: ${dead}`, '    allowSystemBrowser: true',
    '- id: hanamesh-market', "  name: '@hanamesh/market'", '  config:', `    serverOrigin: ${dead}`, `    websiteOrigin: ${dead}`, '',
  ].join('\n'))
}
await report('seeded-upstream-profile', { identifier, upstreamBefore, loopbackOrigins, builtIn })

const listener = createServer()
await new Promise((resolve, reject) => { listener.on('error', reject); listener.listen(0, '127.0.0.1', resolve) })
const { port } = listener.address()
await new Promise(resolve => listener.close(resolve))
const env = {
  HOME: home,
  USER: process.env.USER,
  LOGNAME: process.env.LOGNAME,
  LANG: 'zh_CN.UTF-8',
  PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
  TMPDIR: process.env.TMPDIR,
  DSH_DOWNLOAD_CACHE_DIR: path.resolve(cacheArg),
  TAURI_RUNTIME_ELECTRON_ARGS: `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port} --headless --disable-gpu`,
}
const out = openSync(path.join(work, 'app.stdout'), 'wx')
const err = openSync(path.join(work, 'app.stderr'), 'wx')
const child = spawn(exe, [], { env, detached: true, stdio: ['ignore', out, err] })
closeSync(out)
closeSync(err)
let spawnError
child.on('error', error => { spawnError = error })
const alive = () => {
  if (spawnError) throw spawnError
  if (child.exitCode !== null || child.signalCode) throw new Error(`desktop exited: ${child.exitCode ?? child.signalCode}`)
}
const pluginErrors = () => {
  const file = path.join(home, 'Library', 'Application Support', identifier, 'plugin-errors.json')
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {}
}
let browser
let page
const invoke = (name, argument) => page.evaluate(({ name, argument }) => window.__TAURI_INTERNALS__.invoke(name, argument), { name, argument })
try {
  await report('launched', { pid: child.pid })
  const deadline = Date.now() + 900_000
  let runtime
  while (!runtime && Date.now() < deadline) {
    alive()
    assert.deepEqual(pluginErrors(), {}, 'built-in plugin installation recorded errors')
    if (!browser) {
      const response = await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(1_000) }).catch(() => null)
      if (response?.ok && (await response.json()).some(target => target.type === 'page'))
        browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 10_000 })
    }
    if (browser && !page) {
      for (const candidate of browser.contexts()[0].pages()) {
        const label = await candidate.evaluate(() => window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label).catch(() => null)
        if (label === 'main') page = candidate
      }
    }
    if (page) {
      const skip = page.locator('[data-testid="dsh-setup-preinstall-skip"]').first()
      if (await skip.isVisible().catch(() => false)) await skip.click({ timeout: 2_000 })
      const health = await invoke('proxy_health_check').catch(() => null)
      if (health?.status?.startsWith('healthy')) runtime = await invoke('get_runtime_info').catch(() => null)
    }
    if (!runtime) await delay(1_000)
  }
  assert(runtime, 'desktop never reached a healthy Harness')
  assert.equal(path.normalize(runtime.data_dir), expectedHome, 'desktop must use its own DSH home')
  const installed = await invoke('get_dsh_plugins')
  const rows = Object.fromEntries(installed.map(row => [row.id, row]))
  for (const id of builtIn) {
    assert(rows[id], `${id} is not installed`)
    assert(!rows[id].error, `${id}: ${rows[id].error}`)
    assert(existsSync(path.join(expectedHome, 'profiles', 'desktop', 'node_modules', id, 'package.json')), `${id} missing from the HanaMesh profile`)
  }
  assert.deepEqual(pluginErrors(), {}, 'built-in plugin installation recorded errors')
  if (verifyReleasePolicy) {
    assert.equal(await invoke('is_desktop_distro_managed'), true,
      'check 6 C18: packaged desktop must report installer updates are managed by its channel')
    await report('release-updater-policy', { '6 C18': { distroManaged: true } })
  }
  if (loopbackOrigins || verifyHero) {
    await page.waitForURL(url => url.origin === new URL(runtime.service_url).origin, { timeout: 45_000 })
    await page.locator('[data-slot="sidebar.brand.name"]').first().waitFor({ state: 'visible', timeout: 30_000 })
  }
  if (loopbackOrigins) {
    const core = await page.evaluate(async () => (await fetch('/api/hanamesh/core/state', { credentials: 'same-origin', redirect: 'error' })).json())
    assert.equal(core.serverOrigin, 'http://127.0.0.1:9', 'Core must use the loopback origin, never the channel server')
  }
  if (verifyReleasePolicy) {
    const consent = await page.waitForFunction(async () => {
      const response = await fetch('/api/hanamesh/core/state', { credentials: 'same-origin', redirect: 'error' })
      if (!response.ok) throw new Error(`Core state HTTP ${response.status}`)
      const state = await response.json()
      if (state.consent?.state !== 'granted' || state.consent.changedAt !== null)
        throw new Error('check 5 C17: fresh profile must default to granted with no recorded choice')
      return state.consentPrompt?.shownAt || false
    }, undefined, { timeout: 30_000 })
    const noticeShownAt = await consent.jsonValue()
    assert(typeof noticeShownAt === 'string' && Number.isFinite(Date.parse(noticeShownAt)), 'check 5 C17: invalid first-run notice receipt')
    await report('release-usage-policy', { '5 C17': { state: 'granted', noticeShownAt } })
  }
  const upstreamAfter = treeDigest(upstreamHome)
  assert.equal(upstreamAfter, upstreamBefore, 'the upstream DSH home was modified')
  if (verifyHero) {
    assert.equal(runtime.app_version, readPlist('CFBundleShortVersionString'))
    await verifyDesktopHero(page, work, invoke, report)
  }
  await report('passed', { dataDir: runtime.data_dir, appVersion: runtime.app_version, builtIn, upstreamAfter })
} catch (error) {
  await report('failed', { message: error.message })
  throw error
} finally {
  try {
    if (page && child.exitCode === null) await Promise.race([invoke('quit_app').catch(() => undefined), delay(3_000)])
    if (browser) await browser.close()
  } finally {
    if (child.pid && child.exitCode === null && !child.signalCode)
      try { process.kill(-child.pid, 'SIGTERM') } catch (error) { if (error.code !== 'ESRCH') throw error }
    await delay(3_000)
    const strays = execFileSync('/bin/ps', ['-axo', 'pid=,comm='], { encoding: 'utf8' }).split('\n')
      .map(line => line.trim().match(/^(\d+)\s+(.*)$/)).filter(match => match && match[2].startsWith(`${app}/`)).map(match => Number(match[1]))
    for (const pid of strays) try { process.kill(pid, 'SIGTERM') } catch (error) { if (error.code !== 'ESRCH') throw error }
    await report('shutdown', { strayProcessesStopped: strays.length })
  }
}
