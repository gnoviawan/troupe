/**
 * Admission budgets for relay client channels (`/ws`, `/terminal/ws`).
 *
 * The edge cannot tell a pairing device from an attacker: both may open a
 * channel with no Connect session, and the host gates it (E2EE handshake, then
 * device credential, Connect grant or single-use pairing code; the host closes
 * a channel that has not authenticated within its auth deadline). So channels
 * are admitted from two separate budgets per host:
 *
 * - `session`: the channel presented a Connect session of the host's owner.
 *   An anonymous flood can never take these slots, so the owner keeps a way in.
 * - `anonymous`: everything else (pairing devices, devices paired without
 *   GitHub, attackers). Also limited per client address (CF-Connecting-IP), so
 *   one address cannot take the whole anonymous budget.
 */

export type RelayClientClass = 'session' | 'anonymous'

export interface RelayClientOrigin {
  clientClass: RelayClientClass
  /** Client address as seen by the edge; `null` skips the per-address limit (internal callers). */
  address: string | null
}

export const ANONYMOUS_RELAY_CLIENT: RelayClientOrigin = { clientClass: 'anonymous', address: null }

export interface RelayBudget {
  maxOpen: number
  maxOpensPerWindow: number
}

export const RELAY_CLIENT_OPEN_WINDOW_MS = 60_000
export const RELAY_SESSION_BUDGET: RelayBudget = { maxOpen: 64, maxOpensPerWindow: 120 }
export const RELAY_ANONYMOUS_BUDGET: RelayBudget = { maxOpen: 32, maxOpensPerWindow: 60 }
export const RELAY_ANONYMOUS_PER_ADDRESS_BUDGET: RelayBudget = { maxOpen: 4, maxOpensPerWindow: 12 }

export type RelayClientAdmission =
  | 'ok'
  | 'too_many_channels'
  | 'rate_limited'
  | 'address_too_many_channels'
  | 'address_rate_limited'

/** Bound on tracked addresses; idle entries are swept when it is reached. */
const MAX_TRACKED_ADDRESSES = 4096

class Bucket {
  readonly open = new Set<string>()
  opens: number[] = []

  prune(nowMs: number): void {
    const cutoff = nowMs - RELAY_CLIENT_OPEN_WINDOW_MS
    if (this.opens.length > 0 && this.opens[0]! <= cutoff) {
      this.opens = this.opens.filter((t) => t > cutoff)
    }
  }

  verdict(budget: RelayBudget, nowMs: number): 'ok' | 'too_many_channels' | 'rate_limited' {
    this.prune(nowMs)
    if (this.open.size >= budget.maxOpen) return 'too_many_channels'
    if (this.opens.length >= budget.maxOpensPerWindow) return 'rate_limited'
    return 'ok'
  }

  idle(nowMs: number): boolean {
    this.prune(nowMs)
    return this.open.size === 0 && this.opens.length === 0
  }
}

export class RelayClientAdmissions {
  private readonly classes: Record<RelayClientClass, Bucket> = {
    session: new Bucket(),
    anonymous: new Bucket()
  }
  private readonly addresses = new Map<string, Bucket>()
  private readonly channels = new Map<string, RelayClientOrigin>()

  /** Whether one more channel from `origin` may open now. Read-only. */
  check(origin: RelayClientOrigin, nowMs: number): RelayClientAdmission {
    const budget = origin.clientClass === 'session' ? RELAY_SESSION_BUDGET : RELAY_ANONYMOUS_BUDGET
    const hostVerdict = this.classes[origin.clientClass].verdict(budget, nowMs)
    if (hostVerdict !== 'ok') return hostVerdict
    if (origin.clientClass === 'anonymous' && origin.address !== null) {
      const bucket = this.addresses.get(origin.address)
      const verdict = bucket?.verdict(RELAY_ANONYMOUS_PER_ADDRESS_BUDGET, nowMs) ?? 'ok'
      if (verdict === 'too_many_channels') return 'address_too_many_channels'
      if (verdict === 'rate_limited') return 'address_rate_limited'
    }
    return 'ok'
  }

  /** Count an admitted channel against its budgets until `release`. */
  admit(channelId: string, origin: RelayClientOrigin, nowMs: number): void {
    this.channels.set(channelId, origin)
    const cls = this.classes[origin.clientClass]
    cls.open.add(channelId)
    cls.opens.push(nowMs)
    if (origin.clientClass === 'anonymous' && origin.address !== null) {
      let bucket = this.addresses.get(origin.address)
      if (!bucket) {
        if (this.addresses.size >= MAX_TRACKED_ADDRESSES) this.sweep(nowMs)
        bucket = new Bucket()
        this.addresses.set(origin.address, bucket)
      }
      bucket.open.add(channelId)
      bucket.opens.push(nowMs)
    }
  }

  release(channelId: string): void {
    const origin = this.channels.get(channelId)
    if (!origin) return
    this.channels.delete(channelId)
    this.classes[origin.clientClass].open.delete(channelId)
    if (origin.address !== null) this.addresses.get(origin.address)?.open.delete(channelId)
  }

  releaseAll(): void {
    for (const channelId of [...this.channels.keys()]) this.release(channelId)
  }

  openCount(clientClass: RelayClientClass): number {
    return this.classes[clientClass].open.size
  }

  private sweep(nowMs: number): void {
    for (const [address, bucket] of this.addresses) {
      if (bucket.idle(nowMs)) this.addresses.delete(address)
    }
  }
}

/** Human-readable close reason / log label for a refusal. */
export function admissionRefusalReason(admission: Exclude<RelayClientAdmission, 'ok'>): string {
  switch (admission) {
    case 'rate_limited':
      return 'rate limited'
    case 'too_many_channels':
      return 'too many channels'
    case 'address_rate_limited':
      return 'rate limited for this address'
    case 'address_too_many_channels':
      return 'too many channels for this address'
  }
}
