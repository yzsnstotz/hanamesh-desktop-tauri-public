import type {
  DesktopAboutInfo,
  DesktopDownloadProgress,
  DesktopUpdateInfo,
} from './types'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { defineStore } from 'valtio-define'

/** Desktop updates require an explicit check and an explicit install click. */
export const desktopUpdater = defineStore({
  state: () => ({
    updateInfo: null as DesktopUpdateInfo | null,
    checking: false,
    installing: false,
    downloadProgress: 0,
    lastError: '',
    about: null as DesktopAboutInfo | null,
  }),
  actions: {
    async check(): Promise<DesktopUpdateInfo | null> {
      if (this.checking)
        return this.updateInfo
      this.checking = true
      try {
        const info = await invoke<DesktopUpdateInfo | null>('check_desktop_update')
        this.updateInfo = info
        this.lastError = ''
        return info
      }
      catch (err) {
        this.lastError = String(err)
        throw err
      }
      finally {
        this.checking = false
      }
    },

    /** Rust rechecks the selected version, downloads, verifies, and installs. */
    async install(): Promise<boolean> {
      const info = this.updateInfo
      if (!info || this.installing)
        return false
      this.installing = true
      this.downloadProgress = 0
      this.lastError = ''
      try {
        await invoke('install_desktop_update', { selectedVersion: info.version })
        return true
      }
      catch (err) {
        this.lastError = String(err)
        console.error('[DesktopUpdater] signed update failed:', err)
        return false
      }
      finally {
        this.installing = false
      }
    },

    async loadAbout(): Promise<DesktopAboutInfo | null> {
      if (!this.about) {
        try {
          this.about = await invoke<DesktopAboutInfo>('get_desktop_about')
        }
        catch (err) {
          console.warn('[DesktopUpdater] failed to load about info:', err)
        }
      }
      return this.about
    },
  },
})

listen<DesktopDownloadProgress>('desktop-update-progress', (e) => {
  desktopUpdater.downloadProgress = e.payload.percentage
}).catch((err) => {
  console.error('[DesktopUpdater] failed to listen desktop-update-progress:', err)
})
