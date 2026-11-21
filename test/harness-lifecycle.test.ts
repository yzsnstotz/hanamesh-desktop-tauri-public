import { afterEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => vi.fn()) }))
vi.mock('@/config/client', () => ({ queryClient: { invalidateQueries: vi.fn() } }))

const { harness } = await import('../src/store/modules/harness')
const { getHarness } = await import('../src/store/modules/harness-lifecycle')
const { preinstall } = await import('../src/store/modules/preinstall')
const { harnessUpdater } = await import('../src/store/modules/harness-updater')
const { recovery } = await import('../src/store/modules/recovery')

afterEach(() => {
  vi.restoreAllMocks()
  invoke.mockReset()
  preinstall.installing = false
  harnessUpdater.updating = false
  recovery.reset()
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
    vi.spyOn(harness, 'launchAndWait').mockImplementation(async () => {
      order.push('launch')
    })
    vi.spyOn(harnessUpdater, 'checkForUpdate').mockImplementation(async () => {
      order.push('check')
    })
    await preinstall.continueStartup()
    expect(order).toEqual(['launch', 'check'])
  })

  it('keeps the ready state and avoids restarting when no update is installed', async () => {
    const launch = vi.spyOn(harness, 'launchAndWait').mockResolvedValue()
    vi.spyOn(harness, 'prepareInstall').mockImplementation(() => {
      harness.status = 'installing'
    })
    vi.spyOn(harness, 'listenInstallProgress').mockResolvedValue(vi.fn())
    const check = vi.spyOn(harnessUpdater, 'checkForUpdate').mockResolvedValue()
    invoke.mockResolvedValue(false)
    await harnessUpdater.handleUpdate()
    expect(invoke).toHaveBeenCalledExactlyOnceWith('install_dependencies')
    expect(harness.status).toBe('ready')
    expect(launch).not.toHaveBeenCalled()
    expect(check).toHaveBeenCalledOnce()
    expect(harnessUpdater.updating).toBe(false)
  })

  it('uses the same lifecycle to launch after a real update and releases its listener', async () => {
    const unlisten = vi.fn()
    vi.spyOn(harness, 'listenInstallProgress').mockResolvedValue(unlisten)
    const prepare = vi.spyOn(harness, 'prepareInstall').mockImplementation(() => {})
    const launch = vi.spyOn(harness, 'launchAndWait').mockResolvedValue()
    invoke.mockResolvedValue(true)
    await harnessUpdater.handleUpdate()
    expect(prepare).toHaveBeenCalledOnce()
    expect(launch).toHaveBeenCalledOnce()
    expect(unlisten).toHaveBeenCalledOnce()
    expect(harnessUpdater.updateInfo).toBeNull()
  })

  it('restarts the original harness after recovering a plugin', async () => {
    const restart = vi.spyOn(harness, 'restart').mockResolvedValue()
    invoke.mockResolvedValue(undefined)
    await recovery.recoverAndRedetect(['broken-plugin'])
    expect(invoke).toHaveBeenCalledExactlyOnceWith('recover_plugin', { id: 'broken-plugin' })
    expect(restart).toHaveBeenCalledOnce()
  })
})
