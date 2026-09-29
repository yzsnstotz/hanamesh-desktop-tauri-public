import type { ClientContext } from 'dsh-tauri/client'
import { describe, expect, it, vi } from 'vitest'
import { extensionPanelFeature } from './extension-panel'

vi.mock('../components/extension-panel', () => ({ ExtensionPanel: () => null }))
vi.mock('../store', () => ({ store: { prefill: { add: () => {} } } }))

vi.mock('dsh-tauri-ui/client', () => ({
  Icon: () => null,
  PanelPage: ({ children }: { children: unknown }) => children,
  Puzzle: () => null,
  useMountStyle: () => {},
}))

vi.mock('dsh-tauri/client', () => ({
  defineLocale: () => ({ text: (key: string) => key, NS: 'test' }),
  defineRegister: (setup: (...args: unknown[]) => void) => function (this: { ctx: ClientContext }) {
    const cleanups: Array<() => void> = []
    setup({ add: (cleanup: () => void) => cleanups.push(cleanup) }, this.ctx, {})
    return () => cleanups.forEach(cleanup => cleanup())
  },
  definePanel: (ctx: ClientContext) => {
    for (const name of ['sidebar.panellist', 'main'])
      ctx.slots.inject(name as never, () => ctx.slots.register({ name } as never, () => null))
    return { close: () => {}, dispose: () => {} }
  },
}))

describe('extension panel registration', () => {
  it('uses a slot declared by the shipped DSH settings shell', () => {
    const registered: string[] = []
    const ctx = {
      slots: {
        inject: (_name: string, mount: () => () => void) => mount(),
        register: (options: { name: string }) => {
          registered.push(options.name)
          return () => {}
        },
      },
      inject: vi.fn(),
    } as unknown as ClientContext

    const dispose = extensionPanelFeature.call({ ctx })
    expect(registered).toContain('settings.section')
    expect(registered).not.toContain('sidebar.panellist')
    expect(registered).not.toContain('main')
    dispose()
  })
})
