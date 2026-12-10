import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { it } from 'node:test'
import { installerIdentity, stageInstaller, verifyDelivery } from './verify-installer.mjs'

function fixture(t) {
  const root = mkdtempSync(path.join(tmpdir(), 'hanamesh-installer-test-'))
  t.after(() => rmSync(root, { recursive: true }))
  const delivery = path.join(root, 'delivery')
  mkdirSync(delivery)
  return { root, delivery }
}

it('stages a native staging DMG under its exact download name and preserves the input', t => {
  const { root, delivery } = fixture(t)
  const native = path.join(root, 'HanaMesh Staging_0.33.5_aarch64.dmg')
  writeFileSync(native, 'disk image')
  const staging = installerIdentity('staging', '0.33.5')
  const staged = path.join(delivery, 'HanaMesh_0.33.5-staging_aarch64.dmg')
  assert.equal(stageInstaller(native, delivery, staging), staged)
  assert.equal(readFileSync(staged, 'utf8'), 'disk image')
  assert.equal(readFileSync(native, 'utf8'), 'disk image')
  assert.throws(() => stageInstaller(native, delivery, staging), { code: 'EEXIST' })
  assert.throws(() => stageInstaller(native, delivery, installerIdentity('production', '0.33.5')), /check 9 C22/)
})

it('verifies a manifest containing both the production setup and the staging DMG', t => {
  const { delivery } = fixture(t)
  const filenames = ['HanaMesh_0.33.5_x64-setup.exe', 'HanaMesh_0.33.5-staging_aarch64.dmg']
  for (const name of filenames) writeFileSync(path.join(delivery, name), name)
  const lines = filenames.map(name => `${createHash('sha256').update(name).digest('hex')}  ${name}`)
  const sums = path.join(delivery, 'SHA256SUMS')
  writeFileSync(sums, lines.join('\n') + '\n')
  assert.deepEqual(new Set(verifyDelivery(delivery, '0.33.5')), new Set(filenames))
  writeFileSync(sums, lines[0] + '\n')
  assert.throws(() => verifyDelivery(delivery, '0.33.5'), /SHA256SUMS lacks/)
  writeFileSync(sums, [...lines, lines[0]].join('\n') + '\n')
  assert.throws(() => verifyDelivery(delivery, '0.33.5'), /duplicate checksum/)
  writeFileSync(sums, lines.join('\n') + '\n')
  writeFileSync(path.join(delivery, filenames[0]), 'changed')
  assert.throws(() => verifyDelivery(delivery, '0.33.5'), /SHA256SUMS mismatch/)
})

it('rejects a raw staging filename even when its checksum is correct', t => {
  const { delivery } = fixture(t)
  const name = 'HanaMesh Staging_0.33.5_aarch64.dmg'
  const content = 'disk image'
  writeFileSync(path.join(delivery, name), content)
  writeFileSync(path.join(delivery, 'SHA256SUMS'), `${createHash('sha256').update(content).digest('hex')}  ${name}\n`)
  assert.throws(() => verifyDelivery(delivery, '0.33.5'), /unexpected installer filename/)
})
