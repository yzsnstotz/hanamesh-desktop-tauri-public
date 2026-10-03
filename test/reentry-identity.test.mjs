import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { readReleaseIdentity } from '../scripts/release-identity.mjs'

const repo = fileURLToPath(new URL('..', import.meta.url))

function readJson(relative) {
  return JSON.parse(readFileSync(path.join(repo, relative), 'utf8'))
}

test('default and featured P06 bundle identities are distinct', () => {
  const base = readJson('src-tauri/tauri.conf.json')
  const featured = readJson('src-tauri/tauri.p06.conf.json')
  assert.equal(base.identifier, 'com.hanamesh.desktop')
  assert.equal(base.productName, 'HanaMesh')
  assert.equal(featured.identifier, 'com.hanamesh.desktop.p06.reentry2')
  assert.equal(featured.productName, 'HanaMesh P06 Reentry 2')
})

test('rc26 version is coherent across package, Cargo and Tauri', () => {
  assert.equal(readReleaseIdentity(repo).version, '0.1.0-rc.26')
})
