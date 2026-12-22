import type { IpcResult } from '@shared/types/ipc.types'
import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { create } from 'zustand'
import { telemetryApi } from '@/lib/telemetry-api'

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

function hear(ticket: number, field: ConsentField, refused: boolean): void {
  if (ticket >= (lastWords[field]?.ticket ?? 0)) {
    lastWords = { ...lastWords, [field]: { ticket, refused } }
  }
}

function hearChange(ticket: number, change: TelemetryConsentChange): void {
  for (const field of CONSENT_FIELDS) {
    if (change[field] !== undefined) hear(ticket, field, change[field] === REFUSAL[field])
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
  const oneAtATime = (
    request: () => Promise<IpcResult<TelemetryView>>,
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
          if (ticket > appliedTicket) {
            appliedTicket = ticket
            hearView(ticket, get().view, reply.data)
            set({ view: reply.data })
          } else {
            void get().load()
          }
          onSaved?.(ticket, late)
          return reply
        }),
        () => {
          late = true
        }
      )
    )
    lastRequest = answered.catch(() => undefined)
    return answered
  }
  const save = (change: TelemetryConsentChange): Promise<IpcResult<TelemetryView>> =>
    oneAtATime(
      () => telemetryApi.set(change),
      (ticket, late) => {
        const answered = CONSENT_FIELDS.filter((field) => change[field] !== undefined)
        for (const field of answered) lateGrants.delete(field)
        if (!late) return
        const granted = answered.filter((field) => change[field] !== REFUSAL[field])
        for (const field of granted) lateGrants.add(field)
        refuseAgain(granted.filter((field) => refusedAfter(ticket, field)))
      }
    )
  // Never sends a grant again: that could undo a refusal this client has not seen.
  const refuseAgain = (fields: readonly ConsentField[]): void => {
    if (fields.length === 0) return
    void save(Object.fromEntries(fields.map((field) => [field, REFUSAL[field]])))
  }
  return {
    view: null,
    noticePress: null,
    load: () => oneAtATime(() => telemetryApi.get()),
    change: (change) => {
      hearChange(issuedTicket + 1, change)
      return save(change)
    },
    leaveUnsaved: (change) => {
      hearChange(++issuedTicket, change)
      const refused = CONSENT_FIELDS.filter((field) => change[field] === REFUSAL[field])
      refuseAgain(refused.filter((field) => lateGrants.has(field)))
    }
  }
})
