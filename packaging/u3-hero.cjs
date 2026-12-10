const { createRequire, syncBuiltinESMExports } = require('node:module')
const fs = require('node:fs')
const fsPromises = require('node:fs/promises')
const path = require('node:path')

const packageName = '@deepseek-ai/dsh-client-ui-conversation'
const headlines = [
  ['zh', '探索未至之境', '每一次使用，都算数'],
  ['en', 'Into the Unknown', 'Every use counts.'],
  ['ja', '未知への挑戦', '一回一回の利用が、カウントされる。'],
  ['es', 'Hacia lo desconocido', 'Cada uso cuenta.'],
  ['fr', "Dans l'inconnu", 'Every use counts.'],
  ['de', 'Ins Unbekannte', 'Every use counts.'],
  ['ru', 'В неизвестность', 'Каждое использование учитывается.'],
  ['pt', 'Para o desconhecido', 'Cada uso conta.'],
]
const titleKey = '"hero.headline":`'
const badge = ',(0,react_jsx_runtime.jsx)(`span`,{className:HeroShell_module_css_default.previewBadge,children:t(`hero.preview`)})'

function occurrences(source, anchor) {
  return source.split(anchor).length - 1
}

function rewriteHero(source) {
  if (occurrences(source, titleKey) !== headlines.length)
    throw new Error('U3: expected eight upstream hero dictionary entries')
  for (const [locale, upstream, headline] of headlines) {
    const anchor = titleKey + upstream + '`'
    if (occurrences(source, anchor) !== 1)
      throw new Error(`U3: changed or ambiguous hero headline anchor (${locale})`)
    source = source.replace(anchor, titleKey + headline + '`')
  }
  if (occurrences(source, badge) !== 1 || occurrences(source, 't(`hero.preview`)') !== 1)
    throw new Error('U3: changed or ambiguous upstream preview badge render anchor')
  return source.replace(badge, '')
}

function resolveBundle(entry) {
  const resolve = createRequire(entry).resolve
  const manifest = resolve(`${packageName}/package.json`)
  const bundle = resolve(`${packageName}/client`)
  if (bundle !== path.join(path.dirname(manifest), 'lib', 'client.js'))
    throw new Error('U3: upstream conversation client entry path changed')
  return bundle
}

function install(entry) {
  const bundle = resolveBundle(entry)
  const originalSync = fs.readFileSync
  const originalAsync = fsPromises.readFile
  const branded = Buffer.from(rewriteHero(originalSync(bundle, 'utf8')))

  function brandedContents(options) {
    const outputEncoding = typeof options === 'string' ? options : options?.encoding
    if (outputEncoding && outputEncoding !== 'buffer') return branded.toString(outputEncoding)
    return Buffer.from(branded)
  }

  // DSH's client-modules service fingerprints the bundle synchronously and serves it asynchronously.
  fs.readFileSync = function (file, options) {
    if (file === bundle) return brandedContents(options)
    return originalSync(file, options)
  }
  fsPromises.readFile = async function (file, options) {
    if (file === bundle) {
      options?.signal?.throwIfAborted()
      return brandedContents(options)
    }
    return originalAsync(file, options)
  }
  syncBuiltinESMExports()
}

if (module.isPreloading) install(process.argv[1])
module.exports = { resolveBundle, rewriteHero }
