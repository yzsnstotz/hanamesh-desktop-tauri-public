import { describe, expect, it } from 'vitest'
import { marketTargetCanRetry, marketTargetMessageKey } from './market-target'

describe('market target shell feedback', () => {
  it('maps every bounded delivery result to readable shell copy', () => {
    expect(marketTargetMessageKey('pending')).toBe('market_target.pending')
    expect(marketTargetMessageKey('sending')).toBe('market_target.sending')
    expect(marketTargetMessageKey('delivered')).toBe('market_target.delivered')
    expect(marketTargetMessageKey('unavailable')).toBe('market_target.unavailable')
    expect(marketTargetMessageKey('missing')).toBe('market_target.missing')
    expect(marketTargetMessageKey('unauthorized')).toBe('market_target.unauthorized')
    expect(marketTargetMessageKey('unsupported')).toBe('market_target.unsupported')
    expect(marketTargetMessageKey('rejected')).toBe('market_target.rejected')
    expect(marketTargetMessageKey('failed')).toBe('market_target.failed')
  })

  it('offers retry only while a validated target is still pending', () => {
    expect(marketTargetCanRetry({ revision: 2, sequence: 2, packageName: 'dsh-pet', status: 'missing' })).toBe(true)
    expect(marketTargetCanRetry({ revision: 2, sequence: 2, packageName: 'dsh-pet', status: 'unavailable' })).toBe(true)
    expect(marketTargetCanRetry({ revision: 2, sequence: 2, packageName: 'dsh-pet', status: 'sending' })).toBe(false)
    expect(marketTargetCanRetry({ revision: 2, sequence: 2, packageName: null, status: 'delivered' })).toBe(false)
    expect(marketTargetCanRetry({ revision: 2, sequence: 2, packageName: null, status: 'unsupported' })).toBe(false)
  })
})
