import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import path from 'node:path'

const artworkSha256 = 'd0cd662b6b04741e1fbc7b4e64ae3b7f32b1b90712dabd15e4c156ed44b24630'
const heroSlot = '[data-slot="conversation.hero.brand.mark"]'
const sideSlot = '[data-slot="sidebar.brand.mark"]'
const nameSlot = '[data-slot="sidebar.brand.name"]'
const brandPlugin = '@hanamesh/desktop-sidebar-brand'
const languages = [
  ['zh', 'zh-CN', '中文', '每一次使用，都算数'],
  ['en', 'en', 'English', 'Every use counts.'],
  ['ko', 'ko', '한국어', '모든 사용이 집계됩니다.'],
]
const ready = { state: 'visible', timeout: 30_000 }

export async function verifyDesktopHero(page, work, invoke, report) {
  for (const [language, documentLanguage, label, headline] of languages) {
    if (await page.locator('html').getAttribute('lang') !== documentLanguage)
      await chooseLanguage(page, invoke, label)
    await page.waitForFunction(expected => document.documentElement.lang === expected, documentLanguage)
    for (const theme of ['light', 'dark']) {
      await setTheme(page, theme)
      const details = await readHero(page, headline)
      const screenshot = `hero-${language}-${theme}.png`
      await screenshotDesktop(page, work, screenshot)
      await report('hero-screenshot', { language, theme, ...details, screenshot })
    }
  }

  await invoke('disable_dsh_plugin', { id: brandPlugin })
  await emit(page, invoke, 'macos-menu-action', 'desktop-restart')
  await page.locator(`${heroSlot} svg`).waitFor({ ...ready, timeout: 120_000 })
  await page.locator(`${sideSlot} svg:visible`).first().waitFor(ready)
  await page.locator(`${nameSlot} svg:visible`).first().waitFor(ready)
  assert.equal(await page.locator('[data-hanamesh-brand-name]').count(), 0)
  assert.equal(await page.locator(`${heroSlot} img, ${sideSlot} img`).count(), 0)
  await setTheme(page, 'light')
  await screenshotDesktop(page, work, 'hero-brand-disabled.png')
  await report('hero-slots-withdrawn', { screenshot: 'hero-brand-disabled.png' })
}

async function chooseLanguage(page, invoke, label) {
  await emit(page, invoke, 'dsh://settings:open', { section: 'general' })
  const dialog = page.locator('[role="dialog"][data-slot-sidebar="dsh-tauri-ui"]')
  await dialog.waitFor(ready)
  const languages = dialog.locator('[class$="_selector"][aria-haspopup="menu"]')
    .filter({ hasText: /简体中文|中文|English|한국어/ })
  await languages.click()
  await page.getByRole('menu').getByText(label, { exact: true }).click()
  await page.keyboard.press('Escape')
  await dialog.waitFor({ state: 'hidden' })
}

async function emit(page, invoke, event, payload) {
  const label = await page.evaluate(() => window.__TAURI_INTERNALS__.metadata.currentWindow.label)
  await invoke('plugin:event|emit_to', { target: { kind: 'Window', label }, event, payload })
}

async function setTheme(page, theme) {
  await page.emulateMedia({ colorScheme: theme, reducedMotion: 'no-preference' })
  await page.waitForFunction(
    dark => document.body.hasAttribute('data-ds-dark-theme') === dark, theme === 'dark',
  )
}

async function readHero(page, expected) {
  const hero = page.locator(heroSlot)
  const titleGroup = hero.locator('xpath=../..').locator('[class$="_titleGroup"]')
  const headline = titleGroup.getByText(expected, { exact: true })
  await headline.waitFor(ready)
  assert.equal(await titleGroup.locator(':scope > *').count(), 1, 'hero must have no badge or empty pill')
  assert.equal(await hero.locator('svg').count(), 0, 'official whale must be withdrawn')
  const heroImage = hero.locator('img')
  await heroImage.waitFor(ready)
  await heroImage.hover()
  await verifyLogo(heroImage, 34)
  const sideLogo = page.locator(`${sideSlot} img:visible`).first()
  await verifyLogo(sideLogo, 24)
  const wordmark = page.locator(`${nameSlot} [data-hanamesh-brand-name]`)
  assert.equal(await wordmark.innerText(), 'HanaMesh')
  const sidebar = await sideLogo.evaluate(image => {
    const row = image.closest('[data-window-drag]')
    const brand = row.querySelector(':scope > :is(button, span):has([data-hanamesh-brand-name])')
    const style = getComputedStyle(brand)
    const markLeft = image.getBoundingClientRect().left
    return {
      align: style.justifyContent,
      gap: markLeft - row.getBoundingClientRect().left,
    }
  })
  assert.equal(sidebar.align, 'flex-start')
  assert(Math.abs(sidebar.gap - 8) <= 1, `expected an 8 px sidebar inset, got ${sidebar.gap}`)
  const title = await headline.boundingBox()
  const mark = await heroImage.boundingBox()
  const offset = title.x - (mark.x + mark.width)
  assert(Math.abs(offset - 10) <= 1, `expected the 10 px hero gap, got ${offset}`)
  return { headline: expected, sidebar, hero: { width: mark.width, height: mark.height, gap: offset } }
}

async function verifyLogo(locator, size) {
  await locator.waitFor(ready)
  const image = await locator.evaluate(async node => {
    await node.decode()
    const style = getComputedStyle(node)
    const { width, height } = node.getBoundingClientRect()
    return {
      src: node.getAttribute('src'), width, height,
      animation: style.animationName,
      paint: [style.backgroundColor, style.boxShadow],
      widths: [style.borderTopWidth, style.borderRightWidth, style.borderBottomWidth, style.borderLeftWidth, style.outlineWidth],
    }
  })
  assert.match(image.src, /^data:image\/svg\+xml;base64,/)
  assert.equal(createHash('sha256').update(Buffer.from(image.src.split(',')[1], 'base64')).digest('hex'), artworkSha256)
  assert.deepEqual([image.width, image.height], [size, size])
  assert.equal(image.animation, 'none')
  assert.deepEqual(image.paint, ['rgba(0, 0, 0, 0)', 'none'])
  assert.deepEqual(image.widths, Array(5).fill('0px'))
}

async function screenshotDesktop(page, work, filename) {
  const screenshot = await page.screenshot({ path: path.join(work, filename), animations: 'disabled' })
  assert.equal(screenshot.subarray(0, 8).toString('hex'), '89504e470d0a1a0a')
  assert(screenshot.readUInt32BE(16) >= 1000 && screenshot.readUInt32BE(20) >= 700)
}
