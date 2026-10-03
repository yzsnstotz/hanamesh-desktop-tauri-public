import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useTranslation } from 'react-i18next'
import { If } from 'react-if-lite'
import { marketTargetCanRetry, marketTargetMessageKey } from '@/utils/market-target'
import type { MarketTargetStatus } from '@/utils/market-target'

export function MarketTargetStatusBar({ serviceHealthy, serviceUnavailable }: { serviceHealthy: boolean, serviceUnavailable: boolean }) {
  const { t } = useTranslation()
  const [target, setTarget] = useState<MarketTargetStatus | null>(null)
  const autoAttemptedRevision = useRef<number>(-1)

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    // 先注册再读取快照，覆盖 OS 深链早于 React 挂载和注册中的竞态。
    void listen<MarketTargetStatus>('hanamesh-market-status', event => setTarget(previous => previous && previous.sequence > event.payload.sequence ? previous : event.payload))
      .then(async (stop) => {
        if (disposed) {
          stop()
          return
        }
        unlisten = stop
        try {
          const current = await invoke<MarketTargetStatus>('get_hanamesh_market_status')
          if (!disposed)
            setTarget(previous => previous && previous.sequence > current.sequence ? previous : current)
        }
        catch {
          console.error('[hanamesh-market] status check failed')
        }
      })
      .catch(() => console.error('[hanamesh-market] listener failed'))
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [])

  useEffect(() => {
    if (!serviceHealthy || !target?.packageName || target.status !== 'pending')
      return
    if (autoAttemptedRevision.current === target.revision)
      return
    autoAttemptedRevision.current = target.revision
    void invoke<MarketTargetStatus>('retry_hanamesh_market_target')
      .then(next => setTarget(previous => previous && previous.sequence > next.sequence ? previous : next))
      .catch(() => console.error('[hanamesh-market] delivery failed'))
  }, [serviceHealthy, target])

  function retry() {
    void invoke<MarketTargetStatus>('retry_hanamesh_market_target')
      .then(next => setTarget(previous => previous && previous.sequence > next.sequence ? previous : next))
      .catch(() => console.error('[hanamesh-market] retry failed'))
  }

  if (!target?.status)
    return null

  const visibleStatus = serviceUnavailable && target.status === 'pending' ? 'unavailable' : target.status

  return (
    <div
      className="absolute right-4 top-4 z-10 max-w-lg rounded-lg border border-default-200 bg-content1 p-3 text-sm shadow-lg"
      role="status"
      data-hanamesh-market-status={visibleStatus}
    >
      <p>{t(marketTargetMessageKey(visibleStatus), { packageName: target.packageName ?? '' })}</p>
      <If cond={marketTargetCanRetry({ ...target, status: visibleStatus })}>
        <button type="button" className="mt-2 rounded border px-3 py-1" onClick={retry}>
          {t('app.retry')}
        </button>
      </If>
    </div>
  )
}
