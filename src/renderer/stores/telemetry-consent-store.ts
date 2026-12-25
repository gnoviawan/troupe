import type { IpcResult } from '@shared/types/ipc.types'
import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { create } from 'zustand'
import { telemetryApi, unsavedUsageRefusal } from '@/lib/telemetry-api'

/** The last press of the notice's usage switch, until its save succeeds. */
export interface NoticePress {
  usage: boolean
  failed: boolean
}

interface TelemetryConsentStore {
  view: TelemetryView | null
  /** Kept here because the notice unmounts while the connection is down. */
  noticePress: NoticePress | null
  load(): Promise<IpcResult<TelemetryView>>
  change(change: TelemetryConsentChange): Promise<IpcResult<TelemetryView>>
  leaveUnsaved(change: TelemetryConsentChange): void
}

export const STALLED_REQUEST_MS = 10_000

const STALLED: IpcResult<TelemetryView> = {
  success: false,
  code: 'TELEMETRY_STALLED',
  error: 'The host did not answer in time.'
}

const STALE_GRANT: IpcResult<TelemetryView> = {
  success: false,
  code: 'TELEMETRY_STALE_GRANT',
  error: 'The host kept a refusal newer than this answer.'
}

let lastRequest: Promise<unknown> = Promise.resolve()
let issuedTicket = 0
let appliedTicket = 0

const REFUSAL = { anonymous: false, usage: 'denied', errors: 'denied' } as const
type ConsentField = keyof typeof REFUSAL
const CONSENT_FIELDS: readonly ConsentField[] = ['anonymous', 'usage', 'errors']

/** The newest answer known for each field, from this client or read from the host. */
let lastWords: Partial<Record<ConsentField, { ticket: number; refused: boolean }>> = {}
/** Fields that a save granted after its stall and no save has set since. */
const lateGrants = new Set<ConsentField>()

/** Grows when the host's count moved by more than this client's own save. */
let changesElsewhere = 0

interface ActedOn {
  count: number | undefined
  changesElsewhere: number
}

function answeredFields(change: TelemetryConsentChange): ConsentField[] {
  return CONSENT_FIELDS.filter((field) => change[field] !== undefined)
}

function grantedFields(change: TelemetryConsentChange): ConsentField[] {
  return answeredFields(change).filter((field) => change[field] !== REFUSAL[field])
}

/** Recording the notice alone starts usage sharing by default, so it counts as a grant. */
function fieldsStarted(change: TelemetryConsentChange): ConsentField[] {
  const granted = grantedFields(change)
  return change.noticed && change.usage === undefined ? [...granted, 'usage'] : granted
}

/**
 * A grant tells the host which count it acted on, so the host can ignore it after a newer refusal.
 * This client's own saves in between do not make it older.
 */
function withCount(
  change: TelemetryConsentChange,
  actedOn: ActedOn,
  current: number | undefined
): TelemetryConsentChange {
  const count = actedOn.changesElsewhere === changesElsewhere ? current : actedOn.count
  if (count === undefined || grantedFields(change).length === 0) return change
  return { ...change, consent_count: count }
}

function rememberUsageAnswer(change: TelemetryConsentChange): void {
  if (change.usage === undefined) return
  if (change.usage === REFUSAL.usage) unsavedUsageRefusal.keep()
  else unsavedUsageRefusal.clear()
}

/** Recording the notice alone starts sharing by default, so it takes an unsaved No along. */
function withUnsavedRefusal(
  change: TelemetryConsentChange,
  view: TelemetryView | null
): TelemetryConsentChange {
  const recordsNotice = change.noticed === true && (view?.noticed_at_ms ?? null) === null
  if (!recordsNotice || change.usage !== undefined || !unsavedUsageRefusal.read()) return change
  return { ...change, usage: REFUSAL.usage }
}

function hear(ticket: number, field: ConsentField, refused: boolean): void {
  if (ticket >= (lastWords[field]?.ticket ?? 0)) {
    lastWords = { ...lastWords, [field]: { ticket, refused } }
  }
}

function hearChange(ticket: number, change: TelemetryConsentChange): void {
  for (const field of answeredFields(change)) {
    hear(ticket, field, change[field] === REFUSAL[field])
  }
}

/** A field that turned off since the last view was refused, maybe on another device. */
function hearView(ticket: number, before: TelemetryView | null, after: TelemetryView): void {
  if (!before) return
  for (const field of CONSENT_FIELDS) {
    if (before[field] !== REFUSAL[field] && after[field] === REFUSAL[field]) {
      hear(ticket, field, true)
    }
  }
}

function refusedAfter(ticket: number, field: ConsentField): boolean {
  const word = lastWords[field]
  return word?.refused === true && word.ticket > ticket
}

function settledOrStalled(
  request: Promise<IpcResult<TelemetryView>>,
  onStalled: () => void
): Promise<IpcResult<TelemetryView>> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const stalled = new Promise<IpcResult<TelemetryView>>((resolve) => {
    timer = setTimeout(() => {
      onStalled()
      resolve(STALLED)
    }, STALLED_REQUEST_MS)
  })
  return Promise.race([request, stalled]).finally(() => clearTimeout(timer))
}

export const useTelemetryConsentStore = create<TelemetryConsentStore>((set, get) => {
  const show = (ticket: number, view: TelemetryView, change: TelemetryConsentChange): void => {
    const before = get().view
    const own = answeredFields(change).length > 0 ? 1 : 0
    if (view.consent_count !== (before?.consent_count ?? Number.NaN) + own) changesElsewhere++
    hearView(ticket, before, view)
    set({ view })
  }
  const oneAtATime = (
    request: () => Promise<IpcResult<TelemetryView>>,
    change: TelemetryConsentChange = {},
    onSaved?: (ticket: number, late: boolean) => void
  ): Promise<IpcResult<TelemetryView>> => {
    const ticket = ++issuedTicket
    let late = false
    const answered = lastRequest.then(() =>
      settledOrStalled(
        request().then((reply) => {
          if (!reply.success) {
            // A late save may have landed although its reply was lost.
            if (late) onSaved?.(ticket, late)
            return reply
          }
          const newest = ticket > appliedTicket
          if (newest) {
            appliedTicket = ticket
            show(ticket, reply.data, change)
          }
          if (change.usage === REFUSAL.usage && (lastWords.usage?.ticket ?? 0) <= ticket) {
            unsavedUsageRefusal.clear()
          }
          onSaved?.(ticket, late)
          // Replies to late saves can cross, so the newest one may carry an older state. A late
          // read is not repeated: a slow host would be read forever.
          if (!newest || (late && onSaved)) void get().load()
          const ignored = grantedFields(change).some(
            (field) => reply.data[field] === REFUSAL[field]
          )
          return ignored ? STALE_GRANT : reply
        }),
        () => {
          late = true
        }
      )
    )
    lastRequest = answered.catch(() => undefined)
    return answered
  }
  const save = (change: TelemetryConsentChange): Promise<IpcResult<TelemetryView>> => {
    const actedOn: ActedOn = { count: get().view?.consent_count, changesElsewhere }
    return oneAtATime(
      () => telemetryApi.set(withCount(change, actedOn, get().view?.consent_count)),
      change,
      (ticket, late) => {
        for (const field of answeredFields(change)) lateGrants.delete(field)
        if (!late) return
        const granted = fieldsStarted(change)
        for (const field of granted) lateGrants.add(field)
        refuseAgain(granted.filter((field) => refusedAfter(ticket, field)))
      }
    )
  }
  // Never sends a grant again: that could undo a refusal this client has not seen.
  const refuseAgain = (fields: readonly ConsentField[]): void => {
    if (fields.length === 0) return
    void save(Object.fromEntries(fields.map((field) => [field, REFUSAL[field]])))
  }
  return {
    view: null,
    noticePress: null,
    load: () => oneAtATime(() => telemetryApi.get()),
    change: (asked) => {
      const change = withUnsavedRefusal(asked, get().view)
      hearChange(issuedTicket + 1, change)
      rememberUsageAnswer(change)
      return save(change)
    },
    leaveUnsaved: (change) => {
      hearChange(++issuedTicket, change)
      rememberUsageAnswer(change)
      const refused = CONSENT_FIELDS.filter((field) => change[field] === REFUSAL[field])
      refuseAgain(refused.filter((field) => lateGrants.has(field)))
    }
  }
})
