import type { UnlistenFn } from '@tauri-apps/api/event'
import type { HanameshSuiteStatus } from '@/types'
import { ArrowRotateRight, CircleExclamation } from '@gravity-ui/icons'
import { Button, Chip, Label, Spinner, Tooltip } from '@heroui/react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { If } from 'react-if-lite'
import { Item } from '@/components/item'
import { Panel } from '@/components/panel'
import { queryKeys } from '@/config/query-keys'
import { store } from '@/store'
import { silence } from '@/utils/silence'
import { toast } from '@/utils/toast'

interface PreinstallLogPayload {
  line: string
}

type BusyAction = 'baseline' | 'upgrade' | 'rollback'

export function ConfigHanameshSuite() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const [busyAction, setBusyAction] = useState<BusyAction | null>(null)
  const [logs, setLogs] = useState<string[]>([])

  const { data, isLoading, error, refetch } = useQuery({
    queryKey: queryKeys.hanameshSuite,
    queryFn: () => invoke<HanameshSuiteStatus>('get_hanamesh_suite_status'),
  })

  useEffect(() => {
    let unlisten: UnlistenFn | null = null
    void listen<PreinstallLogPayload>('preinstall-log', (event) => {
      setLogs(current => [...current, event.payload.line].slice(-80))
    }).then((next) => {
      unlisten = next
    })
    return () => {
      unlisten?.()
    }
  }, [])

  const upgrade = useMutation({
    mutationFn: () => invoke<HanameshSuiteStatus>('install_hanamesh_suite_update'),
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.hanameshSuite, status)
      toast(t('hanamesh_suite.upgraded_toast'), {})
    },
    onError: (err) => {
      console.error('[ConfigHanameshSuite] upgrade failed:', err)
      toast(t('hanamesh_suite.upgrade_failed'), {})
    },
  })

  const baseline = useMutation({
    mutationFn: () => invoke<HanameshSuiteStatus>('install_hanamesh_suite_baseline'),
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.hanameshSuite, status)
      toast(t('hanamesh_suite.baseline_installed_toast'), {})
    },
    onError: (err) => {
      console.error('[ConfigHanameshSuite] baseline install failed:', err)
      toast(t('hanamesh_suite.baseline_install_failed'), {})
    },
  })

  const rollback = useMutation({
    mutationFn: () => invoke<HanameshSuiteStatus>('rollback_hanamesh_suite_update'),
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.hanameshSuite, status)
      toast(t('hanamesh_suite.rollback_toast'), {})
    },
    onError: (err) => {
      console.error('[ConfigHanameshSuite] rollback failed:', err)
      toast(t('hanamesh_suite.rollback_failed'), {})
    },
  })

  const status = data
  const loading = isLoading
  const loadError = error ? String(error) : ''
  const busy = busyAction !== null
  const lastError = status?.lastError ?? ''
  const safeProfile = status?.profile === 'safe'

  async function onBaseline() {
    if (busy || !status?.baselineAvailable)
      return
    setBusyAction('baseline')
    setLogs([])
    try {
      await baseline.mutateAsync()
      await store.harness.restart()
    }
    catch (err) {
      silence(err, 'suite baseline: error already shown by mutation onError')
    }
    finally {
      setBusyAction(null)
      void refetch()
    }
  }

  async function onUpgrade() {
    if (busy)
      return
    setBusyAction('upgrade')
    setLogs([])
    try {
      await upgrade.mutateAsync()
      await store.harness.restart()
    }
    catch (err) {
      silence(err, 'suite upgrade: error already shown by mutation onError')
    }
    finally {
      setBusyAction(null)
      void refetch()
    }
  }

  async function onRollback() {
    if (busy || !status?.rollbackAvailable)
      return
    setBusyAction('rollback')
    try {
      await rollback.mutateAsync()
      await store.harness.restart()
    }
    catch (err) {
      silence(err, 'suite rollback: error already shown by mutation onError')
    }
    finally {
      setBusyAction(null)
      void refetch()
    }
  }

  function onRetry() {
    if (status?.baselineAvailable) {
      void onBaseline()
      return
    }
    void onUpgrade()
  }

  return (
    <div>
      <Panel.Header
        className="sticky top-0 bg-canvas z-10 pb-3"
        title={t('hanamesh_suite.title')}
        description={t('hanamesh_suite.tooltip')}
        action={(
          <div className="flex items-center gap-2">
            <If cond={status?.baselineAvailable}>
              <Button size="sm" variant="primary" className="rounded-md" isDisabled={busy} onPress={onBaseline}>
                {t('hanamesh_suite.install_baseline')}
              </Button>
            </If>
            <Button
              size="sm"
              className="rounded-md"
              isDisabled={busy}
              onPress={() => void refetch()}
            >
              {t('core.refresh')}
            </Button>
            <Button
              size="sm"
              variant="primary"
              className="rounded-md"
              isDisabled={busy || safeProfile || status?.baselineAvailable || !status?.upgradeAvailable}
              onPress={onUpgrade}
            >
              <span className="flex items-center gap-1.5">
                <If cond={busyAction === 'upgrade'} then={<Spinner size="sm" color="current" />} else={<ArrowRotateRight />} />
                {t('hanamesh_suite.upgrade')}
              </span>
            </Button>
          </div>
        )}
      />

      <Panel.Loadable loading={loading} error={loadError}>
        <div className="flex flex-col gap-4">
          <If cond={safeProfile}>
            <p className="rounded-md border border-warning/30 bg-warning/5 p-3 text-xs text-ink">
              {t('hanamesh_suite.safe_profile_notice')}
            </p>
          </If>
          <If cond={status?.baselineAvailable}>
            <div className="rounded-md border border-default bg-panel2 p-3 text-xs text-ink">
              <p className="font-medium">{t('hanamesh_suite.baseline_description')}</p>
              <p className="mt-1 font-mono text-[11px]">
                {status?.baselineComponents.map(component => `${component.package} ${component.targetVersion}`).join(' · ')}
              </p>
            </div>
          </If>
          <div className="rounded-md border border-default bg-panel2 p-3 text-xs text-muted">
            <div className="flex min-w-0 items-center gap-2">
              <span>{t('hanamesh_suite.profile')}</span>
              <code className="rounded bg-default px-1.5 py-0.5 font-mono text-[11px] text-ink">{status?.profile}</code>
              <Chip size="sm" variant="soft" color={status?.upgradeAvailable ? 'warning' : 'success'}>
                {status?.upgradeAvailable ? t('hanamesh_suite.update_available') : t('update.up_to_date')}
              </Chip>
            </div>
            <p className="mt-2 break-all font-mono text-[11px]">
              {status?.source}
            </p>
          </div>

          <If cond={lastError !== ''}>
            <div className="rounded-md border border-danger/30 bg-danger/5 p-3 text-xs text-danger">
              <div className="flex items-start gap-2">
                <CircleExclamation className="mt-0.5 size-4 shrink-0" />
                <div className="min-w-0 flex-1">
                  <p className="font-medium">{t('hanamesh_suite.failure_title')}</p>
                  <p className="mt-1 break-all font-mono text-[11px]">{lastError}</p>
                  <div className="mt-3 flex flex-wrap gap-2">
                    <Button size="sm" variant="primary" className="rounded-md" isDisabled={busy || safeProfile} onPress={onRetry}>
                      {t('hanamesh_suite.retry')}
                    </Button>
                    <Button size="sm" className="rounded-md" isDisabled={busy || !status?.rollbackAvailable} onPress={onRollback}>
                      {t('hanamesh_suite.rollback')}
                    </Button>
                  </div>
                </div>
              </div>
            </div>
          </If>

          <div className="flex flex-col gap-3">
            {status?.components.map(component => (
              <Item
                key={component.package}
                left={(
                  <div className="min-w-0">
                    <div className="flex min-w-0 items-center gap-2">
                      <Label className="min-w-0 truncate text-sm font-medium text-ink">
                        {component.package}
                      </Label>
                      <Chip size="sm" variant="soft" color={component.upToDate ? 'success' : 'warning'}>
                        <If cond={component.installed} else={t('hanamesh_suite.not_installed')}>
                          <If cond={component.upToDate} then={t('hanamesh_suite.current')} else={t('preinstall.update')} />
                        </If>
                      </Chip>
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted">
                      <span>
                        {t('hanamesh_suite.installed_version')}
                        :
                        {' '}
                        <code className="font-mono">{component.currentVersion ?? t('core.not_downloaded')}</code>
                      </span>
                      <span>
                        {t('hanamesh_suite.target_version')}
                        :
                        {' '}
                        <code className="font-mono">{component.targetVersion}</code>
                      </span>
                    </div>
                  </div>
                )}
                right={(
                  <Tooltip delay={0}>
                    <code className="max-w-[132px] truncate rounded bg-default px-1.5 py-0.5 font-mono text-[10px] text-muted">
                      {component.targetSha256.slice(0, 12)}
                    </code>
                    <Tooltip.Content className="max-w-[360px]">
                      <div className="space-y-1 text-[11px]">
                        <p className="break-all font-mono">{component.targetArtifact}</p>
                        <p className="break-all font-mono">{component.targetSha256}</p>
                        <If cond={component.currentSpec != null}>
                          <p className="break-all font-mono">{component.currentSpec}</p>
                        </If>
                      </div>
                    </Tooltip.Content>
                  </Tooltip>
                )}
              />
            ))}
          </div>

          <If cond={busy || logs.length > 0}>
            <Panel.Progress logs={logs} />
          </If>
        </div>
      </Panel.Loadable>
    </div>
  )
}
