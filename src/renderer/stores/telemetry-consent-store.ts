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

let lastChoice: Omit<TelemetryConsentChange, 'reset_install_id'> = {}
let lateSaveLanded = false

function rememberChoice({ reset_install_id: _once, ...choice }: TelemetryConsentChange): void {
  lastChoice = { ...lastChoice, ...choice }
}

function holdsLastChoice(view: TelemetryView): boolean {
  return (['anonymous', 'usage', 'errors'] as const).every(
    (key) => lastChoice[key] === undefined || lastChoice[key] === view[key]
  )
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
    onSaved?: (view: TelemetryView, late: boolean) => void
  ): Promise<IpcResult<TelemetryView>> => {
    const ticket = ++issuedTicket
    let late = false
    const answered = lastRequest.then(() =>
      settledOrStalled(
        request().then((reply) => {
          if (!reply.success) return reply
          if (ticket > appliedTicket) {
            appliedTicket = ticket
            set({ view: reply.data })
          } else {
            void get().load()
          }
          onSaved?.(reply.data, late)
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
      (view, late) => {
        lateSaveLanded = late
        if (late) sendLastChoiceIfUndone(view)
      }
    )
  const sendLastChoiceIfUndone = (view: TelemetryView): void => {
    if (!holdsLastChoice(view)) void save(lastChoice)
  }
  return {
    view: null,
    noticePress: null,
    load: () => oneAtATime(() => telemetryApi.get()),
    change: (change) => {
      rememberChoice(change)
      return save(change)
    },
    leaveUnsaved: (change) => {
      rememberChoice(change)
      const { view } = get()
      if (lateSaveLanded && view) sendLastChoiceIfUndone(view)
    }
  }
})
