export type MarketTargetPhase = 'pending' | 'sending' | 'delivered' | 'unavailable' | 'missing' | 'unauthorized' | 'unsupported' | 'rejected' | 'failed'

export interface MarketTargetStatus {
  revision: number
  sequence: number
  packageName: string | null
  status: MarketTargetPhase | ''
}

export function marketTargetMessageKey(status: MarketTargetPhase): string {
  return `market_target.${status}`
}

export function marketTargetCanRetry(target: MarketTargetStatus): boolean {
  return target.packageName !== null
    && target.status !== 'pending'
    && target.status !== 'sending'
    && target.status !== 'delivered'
}
