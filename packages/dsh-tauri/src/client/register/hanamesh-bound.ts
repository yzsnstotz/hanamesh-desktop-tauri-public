import type { ClientContext, ParentMessage } from '../types'
import { listenParent } from '../service/listen-parent'
import { defineRegister } from './index'

const MESSAGE = 'hanamesh://bound-refresh'

export const hanameshBoundFeature = defineRegister<ClientContext>((controller) => {
  controller.add(listenParent<ParentMessage>(() => {
    void fetch('/api/hanamesh/core/refresh', {
      method: 'POST',
      headers: { 'x-hanamesh-client': 'workspace-v1' },
      credentials: 'same-origin',
    }).then(response => window.parent.postMessage({
      type: 'hanamesh://bound-refresh-result',
      ok: response.ok,
      status: response.status,
    })).catch(error => window.parent.postMessage({
      type: 'hanamesh://bound-refresh-result',
      ok: false,
      error: String(error),
    }))
  }, MESSAGE))
})
