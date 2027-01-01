/**
 * Persistence facade over the host store (issue #613, scoped in #1073).
 *
 * Persists app state (settings, terminal layout, editor state, command
 * history, snapshots, SSH profiles) to the host's server-side JSON store over
 * the authenticated `/ws` store requests, so state survives browser switches,
 * refreshes and device changes. It is the one `PersistenceApi` of every
 * surface: browsers and phones reach the host over a WebSocket, the desktop
 * over the Tauri Channel carrier (the `WebSocketImpl` option, see
 * `persistence-api.ts`). Values are stored versioned (`{ _version, data }`).
 */

import {
  type IpcResult,
  PERSISTENCE_ERROR_CODES,
  type PersistenceApi,
  type PersistenceErrorCode,
  type PersistenceErrorListener,
  type PersistenceKeyChange,
  type PersistenceWriteOpts,
  type StampedValue
} from '@shared/types/ipc.types'
import { scopedKey, scopeOf } from '@shared/types/persistence.types'
import type {
  StoreMigrateLegacyDeviceReply,
  StoreWatchState
} from '@shared/types/web-protocol.types'
import { getAcpTransport } from './acp-transport'
import { findUnresolvedCommand, openCommand, resolveCommand } from './command-journal'
import {
  canUseDeviceSession,
  isHostLegacyStoreMigrated,
  isHostLegacyStoreMigrationRefused,
  isPermanentLegacyStoreMigrationRefusal,
  markLegacyStoreMigrated,
  markLegacyStoreMigrationRefused
} from './device-session'
import { authenticatedHostReady } from './host-context'
import { logFrontendError } from './log-api'
import { STORE_VALUE_MAX_BYTES, STORED_VALUE_VERSION, storedValueBytes } from './persistence-trim'
import { deepEqual, isRecord, SharedWatchTracker } from './shared-key-watch'
import { type LwwWrite, SharedLwwBook } from './shared-lww-book'
import { isTauriContext } from './tauri-runtime'
import { getWebAuthToken } from './web-auth-token'
import { getDeviceId } from './web-client-identity'
import { type StoreError, WebStoreSocket } from './web-store-socket'

export { WebStoreSocket }

const DEBOUNCE_MS = 500
const CURRENT_VERSION = STORED_VALUE_VERSION

interface PendingDebounceEntry {
  timer: ReturnType<typeof setTimeout> | null
  write: LwwWrite
  resolvers: ((result: IpcResult<void>) => void)[]
}

function isPersistenceErrorCode(code: string): code is PersistenceErrorCode {
  return (PERSISTENCE_ERROR_CODES as readonly string[]).includes(code)
}

interface StoredValue<T> {
  _version: number
  data: T
}

/** Wire reply shapes (camelCase) of `store_read` / `store_write` / `store_delete`. */
interface StoreReadReply {
  value?: unknown
  revision?: number
  clientInstanceId?: string | null
}

interface StoreWriteReply {
  value?: unknown
  revision?: number
  merged?: boolean
}

/** Listener for a shared key whose merged value differs from what this page wrote. */
export type SharedChangeListener = (data: unknown, revision: number) => void

export interface WebPersistenceApi extends PersistenceApi {
  /**
   * Subscribe to shared-key changes this page learns about (by logical key).
   * Fires when a shared/lww write reply carries a merged value that differs
   * from the value written. Returns the unsubscribe function.
   */
  onSharedChange: (key: string, listener: SharedChangeListener) => () => void
  watchShared: (key: string, listener: (change: PersistenceKeyChange) => void) => () => void
  loadedAs: (key: string, data: unknown) => void
}

function unwrap<T>(raw: unknown): T {
  if (isRecord(raw) && '_version' in raw) return (raw as unknown as StoredValue<T>).data
  return raw as T
}

function failure(code: string, error: string): IpcResult<never> {
  return { success: false, error, code }
}

/**
 * Factory for a web-mode `PersistenceApi`. Each instance owns its debounce
 * queue, revision book and hydration state (and, via `opts`, an injectable
 * socket and device id for tests).
 *
 * Logical keys are mapped to host-store keys by `scopedKey` (device partition
 * from the page's `deviceId`, or `shared/lww` / `shared/cas`). The per-key
 * revision seen in read/write replies is tracked in memory: shared/lww writes
 * send it as `baseRevision`, shared/cas writes send `expected` + a journaled
 * `commandId`. A key whose read failed (anything but KEY_NOT_FOUND) refuses
 * writes until a later read succeeds, so defaults can never overwrite data the
 * page could not read.
 */
export function createWebPersistenceApi(opts?: {
  url?: string
  WebSocketImpl?: typeof WebSocket
  /** Test seam: the device partition to use instead of the page's stored id. */
  deviceId?: string
  /** The `authenticate` token; default the page's web token (`null` presents none). */
  authToken?: () => string | null
  /** Send an app-level `ping` this often while connected (default: never). */
  keepAliveMs?: number
}): WebPersistenceApi {
  const socket = new WebStoreSocket(opts)
  let legacyMigrationDone = false
  let legacyMigrationFailedThisBoot = false
  let legacyMigrationInFlight: Promise<void> | null = null
  /** The durable marker pair is read once per boot, not on every key operation. */
  let legacyMigrationMarkersChecked = false
  /**
   * Store-socket auth epoch at which the host transiently refused the
   * migration (`forbidden`: device not currently full-control, or
   * `REMOTE_POLICY_OFF`). The refusal is never persisted, and the migration is
   * retried on the next authenticated boot or as soon as this socket
   * re-authenticates (which is when a changed grant or policy is observable).
   */
  let legacyMigrationRetryBlockedAtAuthEpoch: number | null = null
  const pendingDebounce = new Map<string, PendingDebounceEntry>()
  /** Last revision seen per host key; present = the key was read/written in this page. */
  const revisions = new Map<string, number>()
  /**
   * The revision of the shared record the page last showed or stored. A read
   * after a failed write moves only `revisions`: the page never saw that value,
   * so it must not delete it.
   */
  const seenRevisions = new Map<string, number>()
  /** Host keys whose last read failed with something other than KEY_NOT_FOUND. */
  const unhydrated = new Set<string>()
  /** Last known stored (wrapped) value of shared/cas keys: the default `expected`. */
  const casValues = new Map<string, unknown>()
  const listeners = new Map<string, Set<SharedChangeListener>>()
  const errorListeners = new Set<PersistenceErrorListener>()
  const watchTracker = new SharedWatchTracker()
  /** What the writes of shared/lww records are built from and laid over. */
  const lww = new SharedLwwBook()
  /** Per host key operation chain: replies must land in request order. */
  const chains = new Map<string, Promise<unknown>>()

  const ok = (): IpcResult<void> => ({ success: true, data: undefined })
  const deviceId = (): string => opts?.deviceId ?? socket.authenticatedDeviceId ?? getDeviceId()

  /**
   * Run the atomic host-side legacy partition copy once after the first
   * approved v2 authentication.
   *
   * The client marks migration complete (which is what enables clearing the
   * legacy shared token) ONLY after the host replies `{ done: true }` and the
   * durable marker persists. A missing legacy token means "waiting for
   * token": channels keep authenticating with the device key, nothing is
   * marked, and the migration runs later when a token reappears
   * (`submitWebAuthToken` / stored token / `#token=` fragment). A `forbidden`
   * refusal is transient (the device is not currently full-control, and grants
   * and policy are mutable), so it is never persisted and the migration is
   * retried on the next boot or the next re-authentication.
   */
  async function runLegacyPartitionMigration(): Promise<void> {
    const hostId = socket.authenticatedHostId
    const v2DeviceId = socket.authenticatedDeviceId
    if (
      !socket.isSignedDeviceAuth ||
      !hostId ||
      hostId === 'local' ||
      !v2DeviceId ||
      isTauriContext() ||
      opts?.deviceId
    ) {
      return
    }
    if (!legacyMigrationMarkersChecked) {
      legacyMigrationMarkersChecked = true
      if (
        (await isHostLegacyStoreMigrated(hostId)) ||
        (await isHostLegacyStoreMigrationRefused(hostId))
      ) {
        legacyMigrationDone = true
        return
      }
    }
    if (!socket.allowPageToken) {
      return
    }
    const legacyToken = opts?.authToken ? opts.authToken() : getWebAuthToken()
    if (!legacyToken) {
      // Waiting for a legacy token. Never infer completion from its absence:
      // leave the migration pending so a later token still triggers the copy.
      return
    }
    if (legacyMigrationRetryBlockedAtAuthEpoch === socket.authEpoch) {
      // Already transiently refused on this authentication; do not hammer the
      // host. A re-authentication (new boot, re-pair, policy recovery) changes
      // the epoch and retries.
      return
    }
    try {
      const reply = await socket.request<StoreMigrateLegacyDeviceReply>(
        'store_migrate_legacy_device',
        { legacyToken }
      )
      if (reply?.done !== true) {
        throw new Error('host did not confirm legacy device store migration')
      }
      const persisted = await markLegacyStoreMigrated(hostId)
      if (!persisted) {
        throw new Error('failed to persist legacyStoreMigrated marker in device credential store')
      }
      legacyMigrationDone = true
    } catch (err) {
      const code = isRecord(err) && typeof err.code === 'string' ? err.code : null
      if (isPermanentLegacyStoreMigrationRefusal(code)) {
        legacyMigrationDone = true
        await markLegacyStoreMigrationRefused(hostId, code).catch(() => undefined)
        void logFrontendError({
          level: 'warn',
          source: 'WebPersistenceApi.legacyMigration',
          message: `legacy device store migration permanently refused (${code}); stopping retries without clearing tokens`
        })
        return
      }
      if (code === 'forbidden' || code === 'REMOTE_POLICY_OFF') {
        // Access/policy-dependent, NOT permanent: retry once this device has
        // full control again (next boot, or the next re-authentication).
        legacyMigrationRetryBlockedAtAuthEpoch = socket.authEpoch
        void logFrontendError({
          level: 'warn',
          source: 'WebPersistenceApi.legacyMigration',
          message: `legacy device store migration refused (${code}); it will retry once this device has full control`
        })
        return
      }
      legacyMigrationFailedThisBoot = true
      void logFrontendError({
        level: 'warn',
        source: 'WebPersistenceApi.legacyMigration',
        message: `legacy device store migration did not complete and will retry on next boot: ${
          err instanceof Error ? err.message : String(err)
        }`
      })
    }
  }

  async function ensureLegacyPartitionMigrated(): Promise<void> {
    if (legacyMigrationDone || legacyMigrationFailedThisBoot) return
    if (legacyMigrationInFlight) return legacyMigrationInFlight
    const run = runLegacyPartitionMigration().finally(() => {
      if (legacyMigrationInFlight === run) legacyMigrationInFlight = null
    })
    legacyMigrationInFlight = run
    return run
  }

  async function resolveHostKey(logicalKey: string): Promise<IpcResult<string>> {
    if (scopeOf(logicalKey) !== 'device' || opts?.deviceId || !canUseDeviceSession()) {
      return { success: true, data: scopedKey(logicalKey, deviceId()) }
    }
    if (!socket.authenticatedDeviceId) {
      const connected = await toResult(() => socket.connect())
      if (!connected.success) return connected
    }
    await ensureLegacyPartitionMigrated()
    return { success: true, data: scopedKey(logicalKey, deviceId()) }
  }

  async function toResult<T>(op: () => Promise<T>): Promise<IpcResult<T>> {
    try {
      return { success: true, data: await op() }
    } catch (err) {
      const e = err as Partial<StoreError>
      return {
        success: false,
        error: e.message ?? String(err),
        code: e.code ?? 'WS_ERROR'
      }
    }
  }

  /** Runs `op` after every earlier operation on the same logical key settled. */
  function serialized<T>(key: string, op: () => Promise<T>): Promise<T> {
    const prev = chains.get(key) ?? Promise.resolve()
    const run = prev.then(op, op)
    const tail = run.then(
      () => undefined,
      () => undefined
    )
    chains.set(key, tail)
    void tail.then(() => {
      if (chains.get(key) === tail) chains.delete(key)
    })
    return run
  }

  /** Why a write/delete to this key must not be sent, or null when it may go. */
  function blockedWrite(logicalKey: string): IpcResult<never> | null {
    if (unhydrated.has(logicalKey)) {
      return failure(
        'STORE_NOT_HYDRATED',
        `Refusing to write ${logicalKey}: its last read failed, so the stored value is unknown`
      )
    }
    if (scopeOf(logicalKey) !== 'device' && !revisions.has(logicalKey)) {
      return failure(
        'STORE_BASE_REQUIRED',
        `Refusing to write ${logicalKey}: shared key was never read in this page`
      )
    }
    return null
  }

  function notifyShared(logicalKey: string, data: unknown, revision: number): void {
    if (listeners.get(logicalKey)?.size) lww.shown(logicalKey, data)
    for (const listener of Array.from(listeners.get(logicalKey) ?? [])) {
      try {
        listener(data, revision)
      } catch (err) {
        void logFrontendError({
          level: 'warn',
          source: 'WebPersistenceApi.onSharedChange',
          message: `shared-change listener for ${logicalKey} threw: ${String(err)}`
        })
      }
    }
  }

  /**
   * The journaled `commandId` for one CAS intent: a resend of the same write
   * (same key, expected and value) reuses the id; a different write mints one.
   */
  function casCommandId(kind: string, intent: string, explicit: string | undefined): string {
    if (explicit) return explicit
    return (findUnresolvedCommand(kind, intent) ?? openCommand(kind, intent)).commandId
  }

  /** A CAS command stays journaled only while its outcome is unknown (transport loss). */
  function settleCas(kind: string, intent: string, result: IpcResult<unknown>): void {
    const transportLoss = !result.success && result.code.startsWith('WS_')
    if (!transportLoss) {
      const entry = findUnresolvedCommand(kind, intent)
      if (entry) resolveCommand(entry.commandId)
    }
  }

  async function readRaw<T>(logicalKey: string): Promise<IpcResult<StampedValue<T>>> {
    return serialized(logicalKey, () => readNow<T>(logicalKey))
  }

  /**
   * A device key whose read failed (often only because the page was still
   * connecting) is read again before a write or delete, so one failed read
   * does not refuse it for the life of the page. Shared keys are not: a
   * fresh base would let a value built without the stored one merge over it.
   */
  async function rehydrateDeviceKey(logicalKey: string): Promise<void> {
    if (unhydrated.has(logicalKey) && scopeOf(logicalKey) === 'device') {
      await readNow(logicalKey)
    }
  }

  /** `readRaw` without the per-key chain: for callers already running on it. */
  async function readNow<T>(logicalKey: string): Promise<IpcResult<StampedValue<T>>> {
    const resolved = await resolveHostKey(logicalKey)
    if (!resolved.success) {
      unhydrated.add(logicalKey)
      return resolved
    }
    const hostKey = resolved.data
    const result = await toResult(() =>
      socket.request<StoreReadReply>('store_read', { key: hostKey })
    )
    if (!result.success) {
      unhydrated.add(logicalKey)
      watchTracker.readFailed(hostKey)
      return result
    }
    const reply = result.data
    const revision = typeof reply?.revision === 'number' ? reply.revision : 0
    const raw = reply?.value ?? null
    unhydrated.delete(logicalKey)
    revisions.set(logicalKey, raw === null ? 0 : revision)
    seenRevisions.set(logicalKey, raw === null ? 0 : revision)
    if (scopeOf(logicalKey) === 'sharedCas') casValues.set(logicalKey, raw)
    if (scopeOf(logicalKey) === 'sharedLww') {
      lww.read(logicalKey, raw === null ? undefined : unwrap(raw))
    }
    watchTracker.read(
      hostKey,
      raw === null ? { exists: false } : { exists: true, data: unwrap(raw) }
    )
    if (raw === null) {
      return failure('KEY_NOT_FOUND', `Key not found: ${logicalKey}`)
    }
    return {
      success: true as const,
      data: {
        value: unwrap<T>(raw),
        revision,
        clientInstanceId: reply?.clientInstanceId ?? null
      }
    }
  }

  /**
   * A shared/lww write failed: whether the host took it is unknown, or its
   * changes are still to be stored. Reads the key, so that the next write goes
   * over what it holds now.
   */
  async function rereadAfterFailure(logicalKey: string, hostKey: string): Promise<IpcResult<void>> {
    const result = await toResult(() =>
      socket.request<StoreReadReply>('store_read', { key: hostKey })
    )
    if (!result.success) return result
    const raw = result.data?.value ?? null
    if (lww.reread(logicalKey, raw === null ? undefined : unwrap(raw))) {
      revisions.set(logicalKey, raw === null ? 0 : (result.data?.revision ?? 0))
    }
    return ok()
  }

  /** The write of `data`, which also takes over a debounced write of the key. */
  function overPending(logicalKey: string, data: unknown): LwwWrite {
    if (scopeOf(logicalKey) !== 'sharedLww') return { from: undefined, data, asked: data }
    const waiting = pendingDebounce.get(logicalKey)
    if (!waiting) return { from: lww.take(logicalKey, data), data, asked: data }
    return lww.takeOver(logicalKey, waiting.write, data)
  }

  async function persist<T>(
    logicalKey: string,
    data: T,
    writeOpts?: PersistenceWriteOpts
  ): Promise<IpcResult<void>> {
    const next = overPending(logicalKey, data)
    return flushOrSupersede(logicalKey, () => sendWrite(logicalKey, next, writeOpts))
  }

  /** Tells every error listener about a failed write; returns `result` unchanged. */
  function reportFailure<T>(
    logicalKey: string,
    result: IpcResult<T>,
    retrying = false
  ): IpcResult<T> {
    if (result.success || !isPersistenceErrorCode(result.code)) return result
    // The caller resends a lost compare-and-set race itself; only its last
    // failure is worth the user's attention.
    if (retrying && result.code === 'STORE_CAS_FAILED') return result
    const event = { key: logicalKey, code: result.code, message: result.error }
    for (const listener of Array.from(errorListeners)) {
      try {
        listener(event)
      } catch (err) {
        void logFrontendError({
          level: 'warn',
          source: 'WebPersistenceApi.onPersistenceError',
          message: `persistence-error listener for ${logicalKey} threw: ${String(err)}`
        })
      }
    }
    return result
  }

  function sendWrite(
    logicalKey: string,
    write: LwwWrite,
    writeOpts?: PersistenceWriteOpts
  ): Promise<IpcResult<void>> {
    return attemptWrite(logicalKey, write, writeOpts).then((result) =>
      reportFailure(logicalKey, result, writeOpts?.retrying)
    )
  }

  function attemptWrite(
    logicalKey: string,
    write: LwwWrite,
    writeOpts?: PersistenceWriteOpts
  ): Promise<IpcResult<void>> {
    const { data, from } = write
    const scope = scopeOf(logicalKey)
    const wrapped: StoredValue<unknown> = { _version: CURRENT_VERSION, data }
    const size = storedValueBytes(data)
    if (size > STORE_VALUE_MAX_BYTES) {
      const refused = failure(
        'STORE_VALUE_TOO_LARGE',
        `value for ${logicalKey} is ${size} bytes (max ${STORE_VALUE_MAX_BYTES})`
      )
      lww.refused(logicalKey, write)
      return Promise.resolve(refused)
    }
    return serialized(logicalKey, async () => {
      await rehydrateDeviceKey(logicalKey)
      const blocked = blockedWrite(logicalKey)
      if (blocked) return blocked
      const resolved = await resolveHostKey(logicalKey)
      if (!resolved.success) return resolved
      const hostKey = resolved.data
      const payload: Record<string, unknown> = { key: hostKey, value: wrapped }
      let intent = ''
      let kind = ''
      let sent: unknown = data
      if (scope === 'sharedLww') {
        const reread = lww.mustReread(logicalKey)
          ? await rereadAfterFailure(logicalKey, hostKey)
          : ok()
        sent = lww.toSend(logicalKey, from, data)
        if (!reread.success) {
          lww.unsent(logicalKey, sent)
          return reread
        }
        payload.value = { _version: CURRENT_VERSION, data: sent }
        payload.baseRevision = revisions.get(logicalKey) ?? 0
      } else if (scope === 'sharedCas') {
        const expected =
          writeOpts?.expected === undefined
            ? (casValues.get(logicalKey) ?? null)
            : writeOpts.expected === null
              ? null
              : ({
                  _version: CURRENT_VERSION,
                  data: writeOpts.expected
                } satisfies StoredValue<unknown>)
        kind = 'store_cas_write'
        intent = `${hostKey}|${JSON.stringify(expected)}|${JSON.stringify(wrapped)}`
        payload.expected = expected
        const prepared = await toResult(async () => {
          await socket.connect()
          if (!isTauriContext()) await authenticatedHostReady()
          payload.commandId = casCommandId(kind, intent, writeOpts?.commandId)
        })
        if (!prepared.success) return prepared
      } else if (writeOpts?.ifUnchanged) {
        payload.baseRevision = revisions.get(logicalKey)
      }
      watchTracker.sendStarted(hostKey, { exists: true, data })
      let result = await toResult(() => socket.request<StoreWriteReply>('store_write', payload))
      const listAgain = lww.listAgain(logicalKey, write, sent)
      let again = false
      while (scope === 'sharedLww' && result.success && result.data?.value !== undefined) {
        const stored = unwrap(result.data.value)
        const next = listAgain(stored)
        if (next === undefined) break
        // The host kept another device's list: this page's changes go over that one. Another
        // round needs yet another device to write first, so this has no limit.
        lww.stored(logicalKey, stored)
        revisions.set(logicalKey, result.data.revision ?? 0)
        again = true
        sent = next
        payload.value = { _version: CURRENT_VERSION, data: next }
        payload.baseRevision = revisions.get(logicalKey) ?? 0
        result = await toResult(() => socket.request<StoreWriteReply>('store_write', payload))
      }
      if (kind) settleCas(kind, intent, result)
      if (!result.success) {
        watchTracker.sendSettled(hostKey, null)
        if (result.code === 'STORE_VALUE_TOO_LARGE') lww.refused(logicalKey, write)
        else if (scope === 'sharedLww') lww.failed(logicalKey, sent)
        return result
      }
      const reply = result.data
      const stored = scope === 'device' || reply?.value === undefined ? sent : unwrap(reply.value)
      if (scope === 'sharedLww') lww.stored(logicalKey, stored)
      // The page doesn't hold another device's fields yet: the watch's frame brings them.
      const holds = scope !== 'sharedLww' || deepEqual(stored, write.asked)
      if (again) watchTracker.sendOverwrote(hostKey, { exists: true, data: stored })
      else watchTracker.sendSettled(hostKey, holds ? { exists: true, data: stored } : null)
      if (typeof reply?.revision === 'number') {
        revisions.set(logicalKey, reply.revision)
        seenRevisions.set(logicalKey, reply.revision)
      }
      // What is stored is now what this page wrote, so it is known again.
      unhydrated.delete(logicalKey)
      if (scope === 'sharedCas') casValues.set(logicalKey, reply?.value ?? wrapped)
      if (scope === 'sharedLww' && reply?.value !== undefined) {
        const changed =
          typeof reply.merged === 'boolean' ? reply.merged : !deepEqual(reply.value, payload.value)
        if (changed || again) notifyShared(logicalKey, unwrap(reply.value), reply.revision ?? 0)
      }
      return ok()
    })
  }

  function sendDelete(logicalKey: string): Promise<IpcResult<void>> {
    return attemptDelete(logicalKey).then((result) => reportFailure(logicalKey, result))
  }

  function attemptDelete(logicalKey: string): Promise<IpcResult<void>> {
    const scope = scopeOf(logicalKey)
    return serialized(logicalKey, async () => {
      await rehydrateDeviceKey(logicalKey)
      const blocked = blockedWrite(logicalKey)
      if (blocked) return blocked
      const resolved = await resolveHostKey(logicalKey)
      if (!resolved.success) return resolved
      const hostKey = resolved.data
      const payload: Record<string, unknown> = { key: hostKey }
      let intent = ''
      let kind = ''
      if (scope === 'sharedLww') {
        payload.baseRevision = seenRevisions.get(logicalKey) ?? 0
      } else if (scope === 'sharedCas') {
        const expected = casValues.get(logicalKey) ?? null
        kind = 'store_cas_delete'
        intent = `${hostKey}|${JSON.stringify(expected)}`
        payload.expected = expected
        const prepared = await toResult(async () => {
          await socket.connect()
          if (!isTauriContext()) await authenticatedHostReady()
          payload.commandId = casCommandId(kind, intent, undefined)
        })
        if (!prepared.success) return prepared
      }
      watchTracker.sendStarted(hostKey, { exists: false })
      const result = await toResult(() => socket.request('store_delete', payload))
      if (kind) settleCas(kind, intent, result)
      watchTracker.sendSettled(hostKey, result.success ? { exists: false } : null)
      if (!result.success) return result
      if (scope !== 'device') {
        revisions.set(logicalKey, 0)
        seenRevisions.set(logicalKey, 0)
      }
      lww.deleted(logicalKey)
      if (scope === 'sharedCas') casValues.set(logicalKey, null)
      return ok()
    })
  }

  async function flushOrSupersede(
    key: string,
    supersedeAction: () => Promise<IpcResult<void>>
  ): Promise<IpcResult<void>> {
    const existing = pendingDebounce.get(key)
    if (existing?.timer) {
      clearTimeout(existing.timer)
      existing.timer = null
    }
    pendingDebounce.delete(key)
    const result = await supersedeAction()
    if (existing) {
      existing.resolvers.forEach((resolve) => {
        resolve(result)
      })
    }
    return result
  }

  async function flushEntry(key: string, entry: PendingDebounceEntry): Promise<IpcResult<void>> {
    if (entry.timer) {
      clearTimeout(entry.timer)
      entry.timer = null
    }
    pendingDebounce.delete(key)
    const result = await sendWrite(key, entry.write)
    entry.resolvers.forEach((resolve) => {
      resolve(result)
    })
    return result
  }

  async function flushPendingWrites(): Promise<IpcResult<void>> {
    let firstFailure: IpcResult<void> | null = null
    for (const [key, entry] of Array.from(pendingDebounce.entries())) {
      const result = await flushEntry(key, entry)
      if (!result.success && firstFailure === null) firstFailure = result
    }
    return firstFailure ?? ok()
  }

  // Best-effort flush when the page is leaving or being backgrounded: a
  // debounced write must not die with the tab. No await — nothing can be done
  // with the outcome during unload.
  if (typeof window !== 'undefined' && typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'hidden') void flushPendingWrites()
    })
    window.addEventListener('pagehide', () => {
      void flushPendingWrites()
    })
  }

  return {
    readStamped: readRaw,

    async read<T>(key: string): Promise<IpcResult<T>> {
      const result = await readRaw<T>(key)
      return result.success ? { success: true, data: result.data.value } : result
    },

    write: persist,

    async writeDebounced<T>(key: string, data: T): Promise<IpcResult<void>> {
      return new Promise((resolve) => {
        const existing = pendingDebounce.get(key)
        const next = overPending(key, data)
        if (existing) {
          if (existing.timer) clearTimeout(existing.timer)
          existing.write = next
          existing.resolvers.push(resolve)
          existing.timer = setTimeout(() => void flushEntry(key, existing), DEBOUNCE_MS)
          return
        }
        const entry: PendingDebounceEntry = {
          timer: null,
          write: next,
          resolvers: [resolve]
        }
        pendingDebounce.set(key, entry)
        entry.timer = setTimeout(() => void flushEntry(key, entry), DEBOUNCE_MS)
      })
    },

    async delete(key: string): Promise<IpcResult<void>> {
      return flushOrSupersede(key, () => sendDelete(key))
    },

    flushPendingWrites,

    onPersistenceError(listener: PersistenceErrorListener): () => void {
      errorListeners.add(listener)
      return () => {
        errorListeners.delete(listener)
      }
    },

    watchShared(key: string, listener: (change: PersistenceKeyChange) => void): () => void {
      return watchTracker.watch(scopedKey(key, deviceId()), watchStoreKey, (change) => {
        lww.shown(key, change.exists ? change.data : undefined)
        listener(change)
      })
    },

    loadedAs(key: string, data: unknown): void {
      lww.shown(key, data)
    },

    onSharedChange(key: string, listener: SharedChangeListener): () => void {
      const set = listeners.get(key) ?? new Set<SharedChangeListener>()
      set.add(listener)
      listeners.set(key, set)
      return () => {
        set.delete(listener)
        if (set.size === 0 && listeners.get(key) === set) listeners.delete(key)
      }
    }
  }
}

/** What a store key holds, as a watch reports it (the stored envelope is unwrapped). */
export type StoreKeyChange<T = unknown> = PersistenceKeyChange<T>

function changeOf<T>(state: StoreWatchState | null | undefined): StoreKeyChange<T> {
  if (!state?.exists) return { exists: false }
  const stored = state.value as { _version?: unknown; data?: T } | null
  return stored && typeof stored === 'object' && 'data' in stored
    ? { exists: true, data: stored.data }
    : { exists: true, data: state.value as T }
}

/**
 * Watch one store key: `onChange` gets what the key holds now (once the socket
 * is up, and again after a reconnect or a lost delta) and after every write or
 * delete. `key` is a full scoped key: `shared/...` (changes from any device) or
 * `device/<own deviceId>/...`. The host refuses any other key
 * (`STORE_KEY_SCOPE`). Returns the unsubscribe. The desktop's transport watches
 * over the same Channel carrier as every other surface's over its socket.
 */
export function watchStoreKey<T = unknown>(
  key: string,
  onChange: (change: StoreKeyChange<T>) => void
): () => void {
  const watches = getAcpTransport().watches
  if (!watches) return () => undefined
  return watches.subscribe<StoreWatchState, StoreWatchState>(
    'store',
    {
      onState: (state) => onChange(changeOf<T>(state)),
      onDelta: (delta) => onChange(changeOf<T>(delta))
    },
    key
  )
}
