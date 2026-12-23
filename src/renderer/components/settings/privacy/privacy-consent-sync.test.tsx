import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { Toaster, toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PrivacyPage } from '@/pages/app-preferences/privacy/PrivacyPage'
import { useTelemetryConsentStore } from '@/stores/telemetry-consent-store'
import { type FakeTelemetryHost, fakeTelemetryHost } from '@/test-utils/fake-telemetry-host'
import { NOTICE_SEEN_AFTER_MS, PrivacyNoticeCard } from './PrivacyNoticeCard'

const mocks = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn(), log: vi.fn() }))

vi.mock('@/lib/telemetry-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/telemetry-api')>()),
  telemetryApi: { get: mocks.get, set: mocks.set }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.log }))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => true
}))

const UPGRADED: TelemetryView = {
  install_id: '3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b',
  anonymous: true,
  usage: 'granted',
  errors: 'undecided',
  noticed_at_ms: null,
  disabled_by: null,
  disabled_by_var: null
}

let host: FakeTelemetryHost

beforeEach(() => {
  localStorage.clear()
  useTelemetryConsentStore.setState({ view: null })
  vi.clearAllMocks()
  host = fakeTelemetryHost(UPGRADED)
  mocks.get.mockImplementation(() => host.get())
  mocks.set.mockImplementation((change: TelemetryConsentChange) => host.set(change))
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
  toast.dismiss()
})

function renderCardBesidePage() {
  render(
    <>
      <Toaster />
      <PrivacyNoticeCard />
      <main>
        <PrivacyPage />
      </main>
    </>
  )
  return {
    pageUsage: () => within(screen.getByRole('main')).getByRole('switch', { name: 'Usage stats' }),
    cardUsage: () =>
      within(screen.getByTestId('privacy-notice')).getByRole('switch', {
        name: 'Share usage stats'
      })
  }
}

async function advanceCommittingEachStep(ms: number): Promise<void> {
  for (let elapsed = 0; elapsed < ms; elapsed += 100) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100)
    })
  }
}

describe('privacy consent across the notice card and the Privacy page', () => {
  it('the page shows usage on once the open card records the notice', async () => {
    vi.useFakeTimers()
    vi.spyOn(HTMLElement.prototype, 'getClientRects').mockReturnValue([
      new DOMRect(0, 0, 360, 200)
    ] as unknown as DOMRectList)
    const { pageUsage, cardUsage } = renderCardBesidePage()
    await advanceCommittingEachStep(300)
    expect(cardUsage()).toBeChecked()
    expect(pageUsage()).not.toBeChecked()

    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS + 500)

    expect(mocks.set.mock.calls).toEqual([[{ noticed: true }]])
    expect(host.view.noticed_at_ms).not.toBeNull()
    expect(screen.getByTestId('privacy-notice')).toBeInTheDocument()
    expect(pageUsage()).toBeChecked()
    expect(cardUsage()).toBeChecked()
  })

  it('the open card shows usage off once the page turns it off', async () => {
    const { pageUsage, cardUsage } = renderCardBesidePage()
    await waitFor(() => expect(cardUsage()).toBeChecked())
    fireEvent.click(pageUsage())
    await waitFor(() => expect(pageUsage()).toBeChecked())

    fireEvent.click(pageUsage())

    await waitFor(() => expect(cardUsage()).not.toBeChecked())
    expect(pageUsage()).not.toBeChecked()
    expect(host.view.usage).toBe('denied')
    expect(mocks.set.mock.calls.map(([change]) => change)).toEqual([
      { usage: 'granted', noticed: true },
      { usage: 'denied', noticed: true }
    ])
  })
})
