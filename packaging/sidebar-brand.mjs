import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const source = new URL('./sidebar-brand/', import.meta.url)
const metadata = readFileSync(new URL('package.json', source))
const { name, version } = JSON.parse(metadata)

export const sidebarBrandEntry = {
  id: name,
  package: name,
  spec: `${name}@${version}`,
  name: 'HanaMesh Desktop Sidebar Brand',
  repo: 'https://github.com/yzsnstotz/hanamesh-desktop-tauri',
}

function sidebarClientFactory(require, imageUrl) {
  const { createElement } = require('react')

  function SidebarMark({ size }) {
    return createElement('img', {
      src: imageUrl,
      alt: '',
      width: size,
      height: size,
      draggable: false,
    })
  }

  function SidebarName() {
    return createElement('span', { style: { fontWeight: 600, whiteSpace: 'nowrap' } }, 'HanaMesh')
  }

  function apply(ctx) {
    // Single slots select the lowest priority. The official occupants use 0.
    ctx.slots.inject('sidebar.brand.mark', () =>
      ctx.slots.inject('sidebar.brand.name', function* () {
        yield ctx.slots.register({ name: 'sidebar.brand.mark', priority: -1 }, SidebarMark)
        yield ctx.slots.register({ name: 'sidebar.brand.name', priority: -1 }, SidebarName)
      }))
  }

  return { inject: ['slots'], apply }
}

function sidebarBrandFiles() {
  const artwork = readFileSync(new URL('hanamesh.svg', source)).toString('base64')
  const imageUrl = JSON.stringify(`data:image/svg+xml;base64,${artwork}`)
  const client = `window.__ModuleLoader__.load({ id: ${JSON.stringify(name)}, factory: require => (${sidebarClientFactory.toString()})(require, ${imageUrl}) });\n`
  return {
    'package.json': metadata,
    'index.js': 'export function apply() {}\n',
    'client.js': client,
    'cordis.patch.yml': `- insert:\n    - id: hanamesh-desktop-sidebar-brand\n      name: '${name}'\n`,
    'HanaMesh-source-LICENSE.txt': readFileSync(new URL('HanaMesh-source-LICENSE.txt', source)),
  }
}

export function deploySidebarBrand(modules) {
  const directory = join(modules, name)
  mkdirSync(directory, { recursive: true })
  for (const [file, content] of Object.entries(sidebarBrandFiles()))
    writeFileSync(join(directory, file), content)
}

export function verifySidebarBrandManifest(manifest) {
  assert.deepEqual(
    manifest.plugins['built-in'].filter(entry => entry.id === name || entry.package === name),
    [sidebarBrandEntry],
    'the desktop sidebar brand must have one built-in entry',
  )
}

export function verifySidebarBrandFiles(modules) {
  for (const [file, content] of Object.entries(sidebarBrandFiles())) {
    const deployed = readFileSync(join(modules, name, file))
    assert(deployed.equals(Buffer.from(content)), `deployed desktop sidebar brand differs: ${file}`)
  }
}
