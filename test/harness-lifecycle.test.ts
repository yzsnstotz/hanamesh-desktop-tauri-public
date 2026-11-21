import type { HarnessLifecycle } from '../src/store/modules/harness-lifecycle'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => vi.fn()) }))
vi.mock('@/config/client', () => ({ queryClient: { invalidateQueries: vi.fn() } }))

vi.stubGlobal('window', { crypto: globalThis.crypto })
mockIPC((command) => {
  if (command === 'plugin:store|load')
    return 1
  throw new Error(`unexpected native command: ${command}`)
}, { shouldMockEvents: true })

const { harness } = await import('../src/store/modules/harness')
const { bindHarness, getHarness } = await import('../src/store/modules/harness-lifecycle')
const { preinstall } = await import('../src/store/modules/preinstall')
const { harnessUpdater } = await import('../src/store/modules/harness-updater')
const { recovery } = await import('../src/store/modules/recovery')

function fixture(): HarnessLifecycle {
  const lifecycle: HarnessLifecycle = {
    status: 'ready',
    launchAndWait: vi.fn(async () => {}),
    listenInstallProgress: vi.fn(async () => vi.fn()),
    prepareInstall: vi.fn(() => {
      lifecycle.status = 'installing'
    }),
    fail: vi.fn(),
    restart: vi.fn(async () => {}),
  }
  bindHarness(lifecycle)
  return lifecycle
}

afterEach(() => {
  bindHarness(harness)
  invoke.mockReset()
  preinstall.installing = false
  harnessUpdater.updating = false
  recovery.reset()
})

afterAll(() => {
  clearMocks()
  vi.unstubAllGlobals()
})

describe('harness lifecycle composition', () => {
  it('binds the original reactive singleton before consumers run', () => {
    const lifecycle = getHarness()
    expect(lifecycle).toBe(harness)
    lifecycle.status = 'preinstall'
    expect(harness.status).toBe('preinstall')
    harness.status = 'ready'
    expect(lifecycle.status).toBe('ready')
  })

  it('launches before checking for updates after preinstall', async () => {
    const order: string[] = []
    const lifecycle = fixture()
    vi.mocked(lifecycle.launchAndWait).mockImplementation(async () => {
      order.push('launch')
    })
    invoke.mockImplementation(async (command: string) => {
      expect(command).toBe('check_dsh_update')
      order.push('check')
      return null
    })
    await preinstall.continueStartup()
    expect(order).toEqual(['launch', 'check'])
    expect(invoke).toHaveBeenCalledExactlyOnceWith('check_dsh_update')
  })

  it('keeps the ready state and avoids restarting when no update is installed', async () => {
    const lifecycle = fixture()
    invoke.mockImplementation(async (command: string) => {
      if (command === 'install_dependencies')
        return false
      expect(command).toBe('check_dsh_update')
      return null
    })
    await harnessUpdater.handleUpdate()
    expect(invoke.mock.calls).toEqual([['install_dependencies'], ['check_dsh_update']])
    expect(lifecycle.status).toBe('ready')
    expect(lifecycle.launchAndWait).not.toHaveBeenCalled()
    expect(lifecycle.fail).not.toHaveBeenCalled()
    expect(harnessUpdater.updating).toBe(false)
  })

  it('uses the same lifecycle to launch after a real update and releases its listener', async () => {
    const lifecycle = fixture()
    const unlisten = vi.fn()
    vi.mocked(lifecycle.listenInstallProgress).mockResolvedValue(unlisten)
    invoke.mockResolvedValue(true)
    await harnessUpdater.handleUpdate()
    expect(invoke).toHaveBeenCalledExactlyOnceWith('install_dependencies')
    expect(lifecycle.prepareInstall).toHaveBeenCalledOnce()
    expect(lifecycle.launchAndWait).toHaveBeenCalledOnce()
    expect(lifecycle.fail).not.toHaveBeenCalled()
    expect(unlisten).toHaveBeenCalledOnce()
    expect(harnessUpdater.updateInfo).toBeNull()
  })

  it('restarts the bound lifecycle after recovering a plugin', async () => {
    const lifecycle = fixture()
    invoke.mockResolvedValue(undefined)
    await recovery.recoverAndRedetect(['broken-plugin'])
    expect(invoke).toHaveBeenCalledExactlyOnceWith('recover_plugin', { id: 'broken-plugin' })
    expect(lifecycle.restart).toHaveBeenCalledOnce()
  })
})
