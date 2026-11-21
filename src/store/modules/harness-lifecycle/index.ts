import type { UnlistenFn } from '@tauri-apps/api/event'
import type { SetupStatus } from '../harness/types'

export interface HarnessLifecycle {
  status: SetupStatus
  launchAndWait: (token?: number) => Promise<void>
  listenInstallProgress: () => Promise<UnlistenFn>
  prepareInstall: (title: string) => void
  fail: (message: string) => void
  restart: () => Promise<void>
}

let harness: HarnessLifecycle

export function bindHarness(value: HarnessLifecycle): void {
  harness = value
}

export function getHarness(): HarnessLifecycle {
  return harness
}
