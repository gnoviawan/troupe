import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { Toaster, toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { unsavedOnboardingAnswers } from '@/lib/telemetry-api'
import { useSettingsModalStore } from '@/stores/settings-modal-store'
import { STALLED_REQUEST_MS, useTelemetryConsentStore } from '@/stores/telemetry-consent-store'
import { fakeTelemetryHost } from '@/test-utils/fake-telemetry-host'
import { NOTICE_SEEN_AFTER_MS, PrivacyNoticeCard } from './PrivacyNoticeCard'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  set: vi.fn(),
  log: vi.fn(),
  tauri: vi.fn(() => true)
}))

vi.mock('@/lib/telemetry-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/telemetry-api')>()),
  telemetryApi: { get: mocks.get, set: mocks.set }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.log }))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: mocks.tauri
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

function renderWithToaster() {
  return render(
    <>
      <Toaster />
      <PrivacyNoticeCard />
    </>
  )
}

let onScreen: { mockRestore(): void } | null = null

function drawToasts(): void {
  onScreen = vi
    .spyOn(HTMLElement.prototype, 'getClientRects')
    .mockReturnValue([new DOMRect(0, 0, 360, 200)] as unknown as DOMRectList)
}

const STEP_MS = 100
const SETTLE_MS = 200

async function advanceCommittingEachStep(ms = 0): Promise<void> {
  for (let elapsed = 0; elapsed < ms + SETTLE_MS; elapsed += STEP_MS) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(STEP_MS)
    })
  }
}

beforeEach(() => {
  localStorage.clear()
  useTelemetryConsentStore.setState({ view: null, noticePress: null })
  vi.clearAllMocks()
  unsavedOnboardingAnswers.clear()
  mocks.tauri.mockReturnValue(true)
  const host = fakeTelemetryHost(UPGRADED)
  mocks.get.mockImplementation(() => host.get())
  mocks.set.mockImplementation((change: TelemetryConsentChange) => host.set(change))
})

afterEach(() => {
  onScreen?.mockRestore()
  onScreen = null
  vi.useRealTimers()
  toast.dismiss()
})

describe('PrivacyNoticeCard', () => {
  it('shows for a host without a notice and records nothing just for showing', async () => {
    renderWithToaster()
    expect(
      await screen.findByRole('heading', { name: 'Troupe now shares usage stats' })
    ).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Share usage stats' })).toBeChecked()
    expect(screen.queryByRole('switch', { name: 'Send error reports' })).not.toBeInTheDocument()
    expect(mocks.set).not.toHaveBeenCalled()
  })

  it('records the notice once it has been the front toast of a visible window for a few seconds', async () => {
    vi.useFakeTimers()
    drawToasts()
    renderWithToaster()
    await advanceCommittingEachStep()
    expect(screen.getByTestId('privacy-notice')).toBeInTheDocument()
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS - 1000)
    expect(mocks.set).not.toHaveBeenCalled()
    await advanceCommittingEachStep(1500)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true }]])
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS * 2)
    expect(mocks.set).toHaveBeenCalledTimes(1)
  })

  it('seen without a press, saves the refusals onboarding could not save and no grant', async () => {
    unsavedOnboardingAnswers.keep({ usage: false, errors: true })
    vi.useFakeTimers()
    drawToasts()
    renderWithToaster()
    await advanceCommittingEachStep()
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS + 1000)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
  })

  it('does not count time while the window is hidden', async () => {
    vi.useFakeTimers()
    drawToasts()
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    renderWithToaster()
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS * 3)
    expect(screen.getByTestId('privacy-notice')).toBeInTheDocument()
    expect(mocks.set).not.toHaveBeenCalled()
    visibility.mockRestore()
  })

  it('does not count time while a newer toast covers it', async () => {
    vi.useFakeTimers()
    drawToasts()
    renderWithToaster()
    await advanceCommittingEachStep()
    act(() => {
      toast('Update available', { id: 'update', duration: Number.POSITIVE_INFINITY })
    })
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS * 3)
    expect(mocks.set).not.toHaveBeenCalled()
    act(() => {
      toast.dismiss('update')
    })
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS + 1000)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true }]])
  })

  it('comes back after an unmount that happened before it was seen', async () => {
    const first = renderWithToaster()
    await screen.findByTestId('privacy-notice')
    first.unmount()
    renderWithToaster()
    expect(await screen.findByTestId('privacy-notice')).toBeInTheDocument()
    expect(mocks.set).not.toHaveBeenCalled()
  })

  it('writes the usage switch with the notice at once and closes on Got it', async () => {
    renderWithToaster()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    await waitFor(() => expect(mocks.set).toHaveBeenCalledTimes(1))
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
    expect(screen.getByRole('switch', { name: 'Share usage stats' })).not.toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }))
    await waitFor(() => expect(screen.queryByTestId('privacy-notice')).not.toBeInTheDocument())
    expect(mocks.set).toHaveBeenCalledTimes(1)
  })

  it('Privacy settings records the notice, closes it and opens Settings on Privacy', async () => {
    useSettingsModalStore.getState().close()
    renderWithToaster()
    fireEvent.click(await screen.findByRole('button', { name: 'Privacy settings' }))
    await waitFor(() => expect(screen.queryByTestId('privacy-notice')).not.toBeInTheDocument())
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true }]])
    expect(useSettingsModalStore.getState()).toMatchObject({ view: 'app', appPage: 'privacy' })
  })

  it('Got it on an untouched notice records it', async () => {
    renderWithToaster()
    fireEvent.click(await screen.findByRole('button', { name: 'Got it' }))
    await waitFor(() => expect(screen.queryByTestId('privacy-notice')).not.toBeInTheDocument())
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true }]])
  })

  it('asks with the answers onboarding could not save and records them on Got it', async () => {
    unsavedOnboardingAnswers.keep({ usage: false, errors: true })
    renderWithToaster()
    expect(await screen.findByRole('switch', { name: 'Share usage stats' })).not.toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }))
    await waitFor(() =>
      expect(mocks.set).toHaveBeenCalledWith({ noticed: true, usage: 'denied', errors: 'granted' })
    )
    expect(unsavedOnboardingAnswers.read()).toBeNull()
  })

  it('a failed switch save turns the switch back and says so', async () => {
    mocks.set.mockResolvedValueOnce({ success: false, error: 'no', code: 'TELEMETRY_SAVE_FAILED' })
    renderWithToaster()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save the change.')
    expect(screen.getByRole('switch', { name: 'Share usage stats' })).toBeChecked()
    expect(screen.getByTestId('privacy-notice')).toBeInTheDocument()
  })

  const FAILED = { success: false, error: 'no', code: 'TELEMETRY_SAVE_FAILED' }

  async function switchOff(): Promise<void> {
    fireEvent.click(screen.getByRole('switch', { name: 'Share usage stats' }))
    await advanceCommittingEachStep()
  }

  it('never records itself after a switch-off that failed', async () => {
    vi.useFakeTimers()
    drawToasts()
    mocks.set.mockResolvedValueOnce(FAILED)
    renderWithToaster()
    await advanceCommittingEachStep()
    await switchOff()
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS * 3)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save the change.')
  })

  it('never records itself while a switch-off hangs', async () => {
    vi.useFakeTimers()
    drawToasts()
    let settle: (result: unknown) => void = () => {}
    mocks.set.mockReturnValueOnce(
      new Promise((resolve) => {
        settle = resolve
      })
    )
    renderWithToaster()
    await advanceCommittingEachStep()
    await switchOff()
    await advanceCommittingEachStep(STALLED_REQUEST_MS + NOTICE_SEEN_AFTER_MS * 3)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
    expect(screen.getByTestId('privacy-notice')).toBeInTheDocument()
    settle(FAILED)
    await advanceCommittingEachStep()
  })

  it('still does not record itself when it comes back after a failed switch-off', async () => {
    vi.useFakeTimers()
    drawToasts()
    mocks.set.mockResolvedValueOnce(FAILED)
    const first = renderWithToaster()
    await advanceCommittingEachStep()
    await switchOff()
    first.unmount()
    renderWithToaster()
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS * 3)
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save the change.')
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
  })

  it.each(['Got it', 'Privacy settings'])('%s saves a switch-off that failed', async (button) => {
    mocks.set.mockResolvedValueOnce(FAILED)
    renderWithToaster()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    await screen.findByRole('alert')
    fireEvent.click(screen.getByRole('button', { name: button }))
    await waitFor(() => expect(mocks.set).toHaveBeenCalledTimes(2))
    expect(mocks.set).toHaveBeenLastCalledWith({ noticed: true, usage: 'denied' })
  })

  it.each([
    'Got it',
    'Privacy settings'
  ])('%s does not send a switch-on that failed again', async (button) => {
    unsavedOnboardingAnswers.keep({ usage: false, errors: false })
    mocks.set.mockResolvedValueOnce(FAILED)
    renderWithToaster()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    await screen.findByRole('alert')
    expect(screen.getByRole('switch', { name: 'Share usage stats' })).not.toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: button }))
    await waitFor(() => expect(mocks.set).toHaveBeenCalledTimes(2))
    expect(mocks.set.mock.calls).toEqual([
      [{ noticed: true, usage: 'granted' }],
      [{ noticed: true, usage: 'denied', errors: 'denied' }]
    ])
  })

  /** Everything the page holds in memory is gone. */
  async function reloadPage(page: { unmount(): void }) {
    page.unmount()
    useTelemetryConsentStore.setState({ view: null, noticePress: null })
    unsavedOnboardingAnswers.clear()
    const reloaded = renderWithToaster()
    await advanceCommittingEachStep()
    return reloaded
  }

  it('does not record itself after a reload that follows a failed switch-off', async () => {
    vi.useFakeTimers()
    drawToasts()
    mocks.set.mockResolvedValueOnce(FAILED)
    const page = renderWithToaster()
    await advanceCommittingEachStep()
    await switchOff()
    const reloaded = await reloadPage(page)
    await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS * 3)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save the change.')

    mocks.set.mockResolvedValueOnce(FAILED)
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }))
    await advanceCommittingEachStep()
    expect(mocks.set).toHaveBeenCalledTimes(2)
    expect(mocks.set).toHaveBeenLastCalledWith({ noticed: true, usage: 'denied' })
    await reloadPage(reloaded)
    expect(screen.getByRole('alert')).toBeInTheDocument()
  })

  it('does not record itself after a reload while the switch-off hangs', async () => {
    vi.useFakeTimers()
    drawToasts()
    mocks.set.mockReturnValueOnce(new Promise(() => {}))
    const page = renderWithToaster()
    await advanceCommittingEachStep()
    await switchOff()
    await reloadPage(page)
    await advanceCommittingEachStep(STALLED_REQUEST_MS + NOTICE_SEEN_AFTER_MS * 3)
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: 'denied' }]])
  })

  it('takes a switch-off that failed in Settings along when storage is blocked', async () => {
    vi.useFakeTimers()
    drawToasts()
    const blocked = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage is blocked')
    })
    try {
      mocks.set.mockResolvedValueOnce(FAILED)
      renderWithToaster()
      await advanceCommittingEachStep()
      await act(() =>
        useTelemetryConsentStore.getState().change({ usage: 'denied', noticed: true })
      )
      await advanceCommittingEachStep(NOTICE_SEEN_AFTER_MS + 1000)
      expect(mocks.set.mock.calls).toEqual([
        [{ usage: 'denied', noticed: true }],
        [{ usage: 'denied', noticed: true }]
      ])
    } finally {
      blocked.mockRestore()
    }
  })

  it('opens untouched after a reload once the host took the switch-off', async () => {
    vi.useFakeTimers()
    drawToasts()
    mocks.set.mockResolvedValueOnce(FAILED)
    const page = renderWithToaster()
    await advanceCommittingEachStep()
    await switchOff()
    await switchOff()
    const wiped = fakeTelemetryHost(UPGRADED)
    mocks.get.mockImplementation(() => wiped.get())
    await reloadPage(page)
    expect(screen.getByTestId('privacy-notice')).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it.each([
    [true, 'denied'],
    [false, 'granted']
  ])('a switch press from usage %s saves no error reports answer from onboarding', async (usage, saved) => {
    unsavedOnboardingAnswers.keep({ usage, errors: true })
    renderWithToaster()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    await waitFor(() => expect(mocks.set).toHaveBeenCalledTimes(1))
    expect(mocks.set.mock.calls).toEqual([[{ noticed: true, usage: saved }]])
  })

  it('stays hidden when the host already showed its notice', async () => {
    mocks.get.mockResolvedValue({ success: true, data: { ...UPGRADED, noticed_at_ms: 5 } })
    renderWithToaster()
    await act(async () => {
      await Promise.resolve()
    })
    expect(mocks.get).toHaveBeenCalledTimes(1)
    expect(screen.queryByTestId('privacy-notice')).not.toBeInTheDocument()
    expect(mocks.set).not.toHaveBeenCalled()
  })

  it('stays hidden when an off switch is set', async () => {
    mocks.get.mockResolvedValue({
      success: true,
      data: { ...UPGRADED, disabled_by: 'env', disabled_by_var: 'DO_NOT_TRACK' }
    })
    renderWithToaster()
    await act(async () => {
      await Promise.resolve()
    })
    expect(screen.queryByTestId('privacy-notice')).not.toBeInTheDocument()
    expect(mocks.set).not.toHaveBeenCalled()
  })

  it('does not ask a browser that may not change the host', async () => {
    mocks.tauri.mockReturnValue(false)
    renderWithToaster()
    await act(async () => {
      await Promise.resolve()
    })
    expect(mocks.get).not.toHaveBeenCalled()
    expect(screen.queryByTestId('privacy-notice')).not.toBeInTheDocument()
  })
})
