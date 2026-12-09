/**
 * Host-authorized lazy migration of legacy device-scoped store keys
 * (`device/<localStorage-deviceId>/<key>`) into the enrolled v2 registry
 * partition (`device/<authenticatedDeviceId>/<key>`).
 *
 * The server strictly scopes every `store_read` / `store_write` to the
 * connection's authenticated `deviceId`, so a v2-authenticated socket cannot
 * read `device/<legacyDeviceId>/...` directly. While the browser still holds
 * its legacy shared token (before 3-channel migration clears it) and the
 * primary v2 socket is already authenticated and approved, a read miss on a
 * device-scoped key probes the legacy partition once over a silent read-only
 * legacy socket, copies any existing value into the v2 partition, and closes
 * the helper socket after a short idle window.
 */

import { scopedKey, scopeOf } from '@shared/types/persistence.types'
import { isTauriContext } from './tauri-runtime'
import { getWebAuthToken } from './web-auth-token'
import { getDeviceId } from './web-client-identity'

const LEGACY_SOCKET_IDLE_CLOSE_MS = 3_000

export interface LegacyReadReply {
  value?: unknown
  revision?: number
}

export interface LegacyStoreSocketHandle {
  request<T>(type: 'store_read', payload: { key: string }): Promise<T>
  close(): void
}

export interface LegacyPartitionMigratorOptions {
  /** Explicit test partition overrides skip legacy migration. */
  explicitDeviceId?: string
  /** Legacy shared token override (e.g. from test options); defaults to `getWebAuthToken()`. */
  authToken?: () => string | null
  /** Factory for a silent, read-only legacy `WebStoreSocket`. */
  createLegacySocket: (legacyDeviceId: string, token: string) => LegacyStoreSocketHandle
}

export class LegacyPartitionMigrator {
  private socket: LegacyStoreSocketHandle | null = null
  private socketDeviceId: string | null = null
  private idleTimer: ReturnType<typeof setTimeout> | null = null
  private disabled = false
  private readonly checkedKeys = new Set<string>()

  constructor(private readonly opts: LegacyPartitionMigratorOptions) {}

  /** Mark a device key as settled (found, written, or deleted) so legacy data never resurrects. */
  markSettled(logicalKey: string): void {
    if (scopeOf(logicalKey) === 'device') {
      this.checkedKeys.add(logicalKey)
    }
  }

  /**
   * Attempt to read `logicalKey` from the legacy browser device partition and
   * copy it into the enrolled v2 partition. Returns the raw stored envelope
   * when found, or `null` when absent/unavailable. Never throws.
   */
  async readAndMigrate(
    logicalKey: string,
    authenticatedDeviceId: string | null,
    copyToEnrolled: (rawEnvelope: unknown) => Promise<number | null>
  ): Promise<{ raw: unknown; revision: number } | null> {
    if (
      this.disabled ||
      isTauriContext() ||
      this.opts.explicitDeviceId ||
      scopeOf(logicalKey) !== 'device' ||
      !authenticatedDeviceId ||
      this.checkedKeys.has(logicalKey)
    ) {
      return null
    }
    const legacyId = getDeviceId()
    if (!legacyId || legacyId === authenticatedDeviceId) return null
    const token = this.opts.authToken ? this.opts.authToken() : getWebAuthToken()
    if (!token) return null

    try {
      const legacySocket = this.ensureSocket(legacyId, token)
      const legacyHostKey = scopedKey(logicalKey, legacyId)
      const reply = await legacySocket.request<LegacyReadReply>('store_read', {
        key: legacyHostKey
      })
      this.scheduleIdleClose()
      this.checkedKeys.add(logicalKey)
      const raw = reply?.value ?? null
      if (raw === null) return null
      const copiedRevision = await copyToEnrolled(raw).catch(() => null)
      const fallbackRevision = typeof reply?.revision === 'number' ? reply.revision : 0
      return { raw, revision: copiedRevision ?? fallbackRevision }
    } catch {
      this.disabled = true
      this.closeSocket()
      return null
    }
  }

  private ensureSocket(legacyId: string, token: string): LegacyStoreSocketHandle {
    if (this.socket && this.socketDeviceId === legacyId) {
      this.clearIdleTimer()
      return this.socket
    }
    this.closeSocket()
    this.socket = this.opts.createLegacySocket(legacyId, token)
    this.socketDeviceId = legacyId
    return this.socket
  }

  private clearIdleTimer(): void {
    if (this.idleTimer) {
      clearTimeout(this.idleTimer)
      this.idleTimer = null
    }
  }

  private scheduleIdleClose(): void {
    this.clearIdleTimer()
    this.idleTimer = setTimeout(() => {
      this.closeSocket()
    }, LEGACY_SOCKET_IDLE_CLOSE_MS)
  }

  private closeSocket(): void {
    this.clearIdleTimer()
    try {
      this.socket?.close()
    } catch {
      /* already closing */
    }
    this.socket = null
    this.socketDeviceId = null
  }
}
