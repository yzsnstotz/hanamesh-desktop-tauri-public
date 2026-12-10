import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { closeSync, constants, copyFileSync, openSync, readdirSync, readFileSync, readSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const readPlist = file => JSON.parse(execFileSync('/usr/bin/plutil', ['-convert', 'json', '-o', '-', file], { encoding: 'utf8' }))
const config = JSON.parse(readFileSync(new URL('./tauri.hanamesh.conf.json', import.meta.url), 'utf8'))

export function installerIdentity(channel, version = config.version) {
  assert(['production', 'staging'].includes(channel), 'installer channel must be production or staging')
  assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/, 'expected a three-part release version')
  const staging = channel === 'staging'
  return {
    channel,
    version,
    productName: config.productName + (staging ? ' Staging' : ''),
    identifier: config.identifier + (staging ? '.staging' : ''),
    nativePrefix: config.productName + (staging ? ' Staging_' : '_') + version + '_',
    deliveryPrefix: config.productName + '_' + version + (staging ? '-staging_' : '_'),
  }
}

export function verifyMacInstaller(app, { channel, version, productName, identifier }) {
  assert.equal(process.platform, 'darwin', 'checks 1 and 2 require macOS')
  const contents = path.join(path.resolve(app), 'Contents')
  const plist = readPlist(path.join(contents, 'Info.plist'))
  const permissions = readPlist(fileURLToPath(new URL('./Info.plist', import.meta.url)))
  assert.equal(path.basename(path.resolve(app)), `${productName}.app`, 'check 1 C1: .app directory name')
  for (const key of ['CFBundleName', 'CFBundleDisplayName'])
    assert.equal(plist[key], productName, `check 1 C1: ${key}`)
  assert.equal(plist.CFBundleIdentifier, identifier, 'check 1 C2: CFBundleIdentifier')
  for (const key of ['CFBundleShortVersionString', 'CFBundleVersion'])
    assert.equal(plist[key], version, `check 1 C3: ${key}`)
  for (const key of ['NSMicrophoneUsageDescription', 'NSCameraUsageDescription']) {
    assert.match(permissions[key], /\bHanaMesh\b/, `check 1 C8: reference ${key} lacks the HanaMesh name`)
    assert.doesNotMatch(permissions[key], /DeepSeek Harness/i, `check 1 C8: reference ${key} uses upstream branding`)
    assert.equal(plist[key], permissions[key], `check 1 C8: ${key}`)
  }
  assert.deepEqual(plist.CFBundleURLTypes?.map(type => type.CFBundleURLSchemes), [['dsh']], 'check 1 C24: only the dsh scheme may be registered')

  const iconName = plist.CFBundleIconFile
  assert.match(iconName, /^[a-z0-9_-]+(?:\.icns)?$/i, 'check 2 C4: invalid CFBundleIconFile')
  const icon = iconName.endsWith('.icns') ? iconName : `${iconName}.icns`
  const resources = path.join(contents, 'Resources')
  const sourceIcon = readFileSync(new URL('./icon.icns', import.meta.url))
  assert(readFileSync(path.join(resources, icon)).equals(sourceIcon), 'check 2 C4: bundled ICNS differs from packaging/icon.icns')
  assert(readFileSync(path.join(resources, 'icons/hanamesh.png')).equals(readFileSync(new URL('./32x32.png', import.meta.url))),
    'check 3 C5: packaged notification icon differs from packaging/32x32.png')
  return { '1 C1/C2/C3/C8/C24': 'PASS', '2 C4 bundled ICNS': 'PASS', '3 C5 notification PNG': 'PASS', channel, version, productName, identifier }
}

const artifactSuffix = /^(?:(?:aarch64|x64)\.dmg|(?:x64|arm64|x86)-setup\.exe)$/

function checkArtifactName(file, prefix) {
  assert(prefix && file.startsWith(prefix) && artifactSuffix.test(file.slice(prefix.length)), `check 9 C22: unexpected installer filename ${file}`)
  return file.slice(prefix.length)
}

export function stageInstaller(source, directory, { nativePrefix, deliveryPrefix }) {
  const suffix = checkArtifactName(path.basename(source), nativePrefix)
  const target = path.join(directory, deliveryPrefix + suffix)
  copyFileSync(source, target, constants.COPYFILE_EXCL)
  return target
}

function sha256(file) {
  const descriptor = openSync(file, 'r')
  try {
    const hash = createHash('sha256')
    const bytes = Buffer.allocUnsafe(1024 * 1024)
    let length
    while ((length = readSync(descriptor, bytes)) > 0) hash.update(bytes.subarray(0, length))
    return hash.digest('hex')
  } finally {
    closeSync(descriptor)
  }
}

export function verifyDelivery(directory, version) {
  const prefixes = ['production', 'staging'].map(channel => installerIdentity(channel, version).deliveryPrefix)
  const files = readdirSync(directory, { withFileTypes: true })
  const installers = files.filter(entry => /\.(?:dmg|exe)$/i.test(entry.name))
  assert(installers.length > 0, 'check 9 C22: no installers in delivery directory')
  for (const entry of installers) {
    assert(entry.isFile(), `check 9 C22: installer is not a regular file: ${entry.name}`)
    checkArtifactName(entry.name, prefixes.find(prefix => entry.name.startsWith(prefix)))
  }
  const checksums = files.find(entry => entry.name === 'SHA256SUMS')
  assert(checksums?.isFile(), 'check 9 C22: missing regular SHA256SUMS file')
  const entries = new Map()
  for (const line of readFileSync(path.join(directory, checksums.name), 'utf8').trimEnd().split(/\r?\n/)) {
    const row = /^([0-9a-f]{64}) [ *]([^/\\]+)$/.exec(line)
    assert(row, 'check 9 C22: malformed SHA256SUMS entry')
    assert(!entries.has(row[2]), `check 9 C22: duplicate checksum entry: ${row[2]}`)
    entries.set(row[2], row[1])
  }
  for (const entry of installers)
    assert(entries.has(entry.name), `check 9 C22: SHA256SUMS lacks ${entry.name}`)
  for (const [name, hash] of entries) {
    assert(files.some(entry => entry.isFile() && entry.name === name), `check 9 C22: unexpected checksum entry: ${name}`)
    assert.equal(sha256(path.join(directory, name)), hash, `check 9 C22: SHA256SUMS mismatch for ${name}`)
  }
  return installers.map(entry => entry.name)
}
