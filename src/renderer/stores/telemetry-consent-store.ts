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
}

export const STALLED_REQUEST_MS = 10_000

let lastRequest: Promise<unknown> = Promise.resolve()
let issuedTicket = 0
let appliedTicket = 0

function settledOrStalled(request: Promise<unknown>): Promise<unknown> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const stalled = new Promise((resolve) => {
    timer = setTimeout(resolve, STALLED_REQUEST_MS)
  })
  return Promise.race([request, stalled]).finally(() => clearTimeout(timer))
}

export const useTelemetryConsentStore = create<TelemetryConsentStore>((set) => {
  const oneAtATime = (
    request: () => Promise<IpcResult<TelemetryView>>
  ): Promise<IpcResult<TelemetryView>> => {
    const ticket = ++issuedTicket
    const result = settledOrStalled(lastRequest)
      .then(request)
      .then((reply) => {
        if (reply.success && ticket > appliedTicket) {
          appliedTicket = ticket
          set({ view: reply.data })
        }
        return reply
      })
    lastRequest = result.catch(() => undefined)
    return result
  }
  return {
    view: null,
    noticePress: null,
    load: () => oneAtATime(() => telemetryApi.get()),
    change: (change) => oneAtATime(() => telemetryApi.set(change))
  }
})
