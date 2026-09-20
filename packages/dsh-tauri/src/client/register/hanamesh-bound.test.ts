import type { ClientContext } from '../types'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { hanameshBoundFeature } from './hanamesh-bound'

describe('hanamesh bound callback', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('turns one parent message into exactly one same-origin refresh request', async () => {
    const listeners = new Set<(event: MessageEvent) => void>()
    const sent: unknown[] = []
    const parent = { postMessage: (message: unknown) => sent.push(message) }
    vi.stubGlobal('window', {
      parent,
      addEventListener: (_type: string, handler: (event: MessageEvent) => void) => listeners.add(handler),
      removeEventListener: (_type: string, handler: (event: MessageEvent) => void) => listeners.delete(handler),
    })
    const fetch = vi.fn(async () => ({ ok: false, status: 404 }))
    vi.stubGlobal('fetch', fetch)
    const dispose = hanameshBoundFeature.call({ ctx: {} as ClientContext })
    for (const listener of listeners)
      listener({ source: window.parent, data: { type: 'hanamesh://bound-refresh' } } as MessageEvent)
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1))
    expect(fetch).toHaveBeenCalledWith('/api/hanamesh/core/refresh', {
      method: 'POST',
      headers: { 'x-hanamesh-client': 'workspace-v1' },
      credentials: 'same-origin',
    })
    expect(sent).toContainEqual({ type: 'hanamesh://bound-refresh-result', ok: false, status: 404 })
    dispose()
  })
})
