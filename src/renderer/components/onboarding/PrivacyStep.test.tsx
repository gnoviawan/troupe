import type { TelemetryView } from '@shared/types/telemetry.types'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { unsavedOnboardingAnswers } from '@/lib/telemetry-api'
import { STALLED_REQUEST_MS, useTelemetryConsentStore } from '@/stores/telemetry-consent-store'
import { PrivacyStep } from './PrivacyStep'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  set: vi.fn(),
  log: vi.fn()
}))

vi.mock('@/lib/telemetry-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/telemetry-api')>()),
  telemetryApi: { get: mocks.get, set: mocks.set }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.log }))

const FRESH: TelemetryView = {
  install_id: '3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b',
  anonymous: true,
  usage: 'granted',
  errors: 'undecided',
  noticed_at_ms: null,
  disabled_by: null,
  disabled_by_var: null
}

beforeEach(() => {
  useTelemetryConsentStore.setState({ view: null })
  vi.clearAllMocks()
  unsavedOnboardingAnswers.clear()
  mocks.get.mockResolvedValue({ success: true, data: FRESH })
  mocks.set.mockResolvedValue({ success: true, data: { ...FRESH, noticed_at_ms: 1 } })
})

async function renderLoaded(onNext = vi.fn()) {
  render(<PrivacyStep onBack={vi.fn()} onNext={onNext} />)
  await waitFor(() => expect(screen.getByRole('button', { name: /^Continue/ })).toBeEnabled())
  return onNext
}

function pickSource(name: string): void {
  fireEvent.click(screen.getByRole('combobox', { name: 'How did you hear about Troupe?' }))
  fireEvent.click(screen.getByRole('option', { name }))
}

describe('PrivacyStep', () => {
  it('sends the picked source with the usage grant', async () => {
    const onNext = await renderLoaded()
    pickSource('YouTube')
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledTimes(1))
    expect(mocks.set).toHaveBeenCalledWith({
      noticed: true,
      usage: 'granted',
      errors: 'denied',
      heard_from: 'youtube'
    })
  })

  it('sends no source after the answer is cleared', async () => {
    const onNext = await renderLoaded()
    pickSource('YouTube')
    pickSource('Prefer not to say')
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledTimes(1))
    expect(mocks.set).toHaveBeenCalledWith({ noticed: true, usage: 'granted', errors: 'denied' })
  })

  it('sends no source when usage is denied after picking one', async () => {
    const onNext = await renderLoaded()
    pickSource('YouTube')
    fireEvent.click(screen.getByRole('switch', { name: 'Share usage stats' }))
    expect(screen.queryByRole('combobox', { name: 'How did you hear about Troupe?' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledTimes(1))
    expect(mocks.set).toHaveBeenCalledWith({ noticed: true, usage: 'denied', errors: 'denied' })
  })

  it('does not ask for a source while an off switch is set', async () => {
    mocks.get.mockResolvedValue({
      success: true,
      data: { ...FRESH, disabled_by: 'env', disabled_by_var: 'DO_NOT_TRACK' }
    })
    await renderLoaded()
    expect(screen.queryByRole('combobox', { name: 'How did you hear about Troupe?' })).toBeNull()
  })

  it('shows usage on and error reports off', async () => {
    await renderLoaded()
    expect(await screen.findByRole('switch', { name: 'Share usage stats' })).toBeChecked()
    expect(screen.getByRole('switch', { name: 'Send error reports' })).not.toBeChecked()
  })

  it('Continue untouched records the notice, keeps usage allowed and errors off', async () => {
    const onNext = await renderLoaded()
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledWith('completed'))
    expect(mocks.set).toHaveBeenCalledWith({ noticed: true, usage: 'granted', errors: 'denied' })
  })

  it('Continue with error reports on grants them', async () => {
    const onNext = await renderLoaded()
    fireEvent.click(await screen.findByRole('switch', { name: 'Send error reports' }))
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledTimes(1))
    expect(mocks.set).toHaveBeenCalledWith({ noticed: true, usage: 'granted', errors: 'granted' })
  })

  it('Continue with usage off denies it', async () => {
    const onNext = await renderLoaded()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledTimes(1))
    expect(mocks.set).toHaveBeenCalledWith({ noticed: true, usage: 'denied', errors: 'denied' })
  })

  it('stays on the step with a retry when the save fails and keeps the answers for the notice', async () => {
    mocks.set.mockResolvedValueOnce({ success: false, error: 'no', code: 'TELEMETRY_UNAVAILABLE' })
    const onNext = await renderLoaded()
    fireEvent.click(await screen.findByRole('switch', { name: 'Share usage stats' }))
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not save the change. Try again.'
    )
    expect(onNext).not.toHaveBeenCalled()
    expect(unsavedOnboardingAnswers.read()).toEqual({ usage: false, errors: false })
    expect(screen.getByRole('button', { name: 'Continue without saving' })).toBeEnabled()

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledTimes(1))
    expect(mocks.set).toHaveBeenLastCalledWith({ noticed: true, usage: 'denied', errors: 'denied' })
    expect(unsavedOnboardingAnswers.read()).toBeNull()
  })

  it('stays when the host ignores a grant, and Try again sends it with the source again', async () => {
    const counted = { ...FRESH, usage: 'undecided', consent_count: 0 }
    const denied = { ...FRESH, usage: 'denied', errors: 'denied', noticed_at_ms: 1 }
    mocks.get.mockResolvedValue({ success: true, data: counted })
    // The host took this refusal, but its reply was lost.
    mocks.set.mockResolvedValueOnce({ success: false, error: 'lost', code: 'NETWORK' })
    mocks.set.mockResolvedValueOnce({ success: true, data: { ...denied, consent_count: 2 } })
    mocks.set.mockResolvedValueOnce({
      success: true,
      data: { ...denied, usage: 'granted', consent_count: 3 }
    })
    const onNext = await renderLoaded()
    const usage = screen.getByRole('switch', { name: 'Share usage stats' })
    fireEvent.click(usage)
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    await screen.findByRole('alert')

    fireEvent.click(usage)
    pickSource('YouTube')
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Try again' })).toBeEnabled())
    expect(mocks.set).toHaveBeenCalledTimes(2)
    expect(onNext).not.toHaveBeenCalled()
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save the change. Try again.')

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(onNext).toHaveBeenCalledWith('completed'))
    const grant = { noticed: true, usage: 'granted', errors: 'denied', heard_from: 'youtube' }
    expect(mocks.set.mock.calls.slice(1)).toEqual([
      [{ ...grant, consent_count: 0 }],
      [{ ...grant, consent_count: 2 }]
    ])
  })

  it('Continue without saving moves on and leaves the latest answers for the notice', async () => {
    mocks.set.mockResolvedValue({ success: false, error: 'no', code: 'TELEMETRY_UNAVAILABLE' })
    const onNext = await renderLoaded()
    fireEvent.click(await screen.findByRole('button', { name: 'Continue' }))
    const leave = await screen.findByRole('button', { name: 'Continue without saving' })
    fireEvent.click(screen.getByRole('switch', { name: 'Send error reports' }))
    fireEvent.click(leave)
    expect(onNext).toHaveBeenCalledTimes(1)
    expect(mocks.set).toHaveBeenCalledTimes(1)
    expect(unsavedOnboardingAnswers.read()).toEqual({ usage: true, errors: true })
  })

  it.each([
    ['after', 'the user left'],
    ['before', 'the user leaves']
  ])('turning usage off wins when the stalled save lands %s %s without saving', async (when) => {
    const onNext = await renderLoaded()
    vi.useFakeTimers()
    try {
      let land: (value: unknown) => void = () => {}
      mocks.set.mockReturnValueOnce(
        new Promise((resolve) => {
          land = resolve
        })
      )
      const landLate = () =>
        act(async () => {
          land({ success: true, data: { ...FRESH, errors: 'denied', noticed_at_ms: 1 } })
          await vi.advanceTimersByTimeAsync(0)
        })
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      await act(async () => {
        await vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS)
      })
      fireEvent.click(screen.getByRole('switch', { name: 'Share usage stats' }))
      if (when === 'before') await landLate()
      expect(mocks.set).toHaveBeenCalledTimes(1)
      fireEvent.click(screen.getByRole('button', { name: 'Continue without saving' }))
      expect(onNext).toHaveBeenCalledWith('skipped')
      if (when === 'after') await landLate()
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0)
      })

      expect(mocks.set).toHaveBeenCalledTimes(2)
      expect(mocks.set).toHaveBeenLastCalledWith({ usage: 'denied' })
    } finally {
      vi.useRealTimers()
    }
  })

  it('a device the host refuses sees view only, disabled switches, and moves on without a grant', async () => {
    mocks.set.mockResolvedValue({ success: false, error: 'no', code: 'FORBIDDEN' })
    const onNext = await renderLoaded()
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(
      await screen.findByText(
        'View only on this device. The host owner changes what this host shares.'
      )
    ).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Share usage stats' })).toBeDisabled()
    expect(screen.getByRole('switch', { name: 'Send error reports' })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(onNext).toHaveBeenCalledTimes(1)
    expect(mocks.set).toHaveBeenCalledTimes(1)
    expect(unsavedOnboardingAnswers.read()).toBeNull()
  })

  it('keeps Continue and both switches disabled and off until the host answers', async () => {
    let answer: (value: unknown) => void = () => {}
    mocks.get.mockReturnValue(
      new Promise((resolve) => {
        answer = resolve
      })
    )
    const onNext = vi.fn()
    render(<PrivacyStep onBack={vi.fn()} onNext={onNext} />)

    expect(screen.getByRole('status')).toHaveTextContent('Loading privacy settings…')
    for (const name of ['Share usage stats', 'Send error reports']) {
      expect(screen.getByRole('switch', { name })).toBeDisabled()
      expect(screen.getByRole('switch', { name })).not.toBeChecked()
    }
    const proceed = screen.getByRole('button', { name: 'Continue' })
    expect(proceed).toBeDisabled()
    fireEvent.click(proceed)

    answer({
      success: true,
      data: { ...FRESH, disabled_by: 'env', disabled_by_var: 'DO_NOT_TRACK' }
    })
    await screen.findByTestId('telemetry-off')
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(onNext).toHaveBeenCalledTimes(1)
    expect(mocks.set).not.toHaveBeenCalled()
  })

  it('a failed read shows the error with a retry, and Continue records nothing', async () => {
    mocks.get.mockResolvedValue({ success: false, error: 'gone', code: 'NETWORK' })
    const onNext = await renderLoaded()

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not read the privacy settings of this host.'
    )
    for (const name of ['Share usage stats', 'Send error reports']) {
      expect(screen.getByRole('switch', { name })).toBeDisabled()
      expect(screen.getByRole('switch', { name })).not.toBeChecked()
    }
    fireEvent.click(screen.getByRole('button', { name: 'Continue without saving' }))
    expect(onNext).toHaveBeenCalledWith('skipped')
    expect(mocks.set).not.toHaveBeenCalled()
    expect(unsavedOnboardingAnswers.read()).toBeNull()
  })

  it('a read that never answers turns into the load error, so the user can move on', async () => {
    vi.useFakeTimers()
    try {
      mocks.get.mockReturnValue(new Promise(() => {}))
      const onNext = vi.fn()
      render(<PrivacyStep onBack={vi.fn()} onNext={onNext} />)
      expect(screen.getByRole('button', { name: 'Continue' })).toBeDisabled()

      await act(() => vi.advanceTimersByTimeAsync(STALLED_REQUEST_MS))

      expect(screen.getByRole('alert')).toHaveTextContent(
        'Could not read the privacy settings of this host.'
      )
      fireEvent.click(screen.getByRole('button', { name: 'Continue without saving' }))
      expect(onNext).toHaveBeenCalledTimes(1)
      expect(mocks.set).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })

  it('Try again after a failed read shows the host answers', async () => {
    mocks.get.mockResolvedValueOnce({ success: false, error: 'gone', code: 'NETWORK' })
    await renderLoaded()
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }))

    const usage = await screen.findByRole('switch', { name: 'Share usage stats' })
    await waitFor(() => expect(usage).toBeEnabled())
    expect(usage).toBeChecked()
    expect(screen.queryByRole('alert')).toBeNull()
    expect(screen.getByRole('button', { name: 'Continue' })).toBeEnabled()
  })

  it('disables both switches and names the variable when DO_NOT_TRACK is set', async () => {
    mocks.get.mockResolvedValue({
      success: true,
      data: { ...FRESH, disabled_by: 'env', disabled_by_var: 'DO_NOT_TRACK' }
    })
    await renderLoaded()
    expect(await screen.findByTestId('telemetry-off')).toHaveTextContent(
      'Nothing is sent. DO_NOT_TRACK is set where this host runs.'
    )
    const usage = screen.getByRole('switch', { name: 'Share usage stats' })
    expect(usage).toBeDisabled()
    expect(usage).not.toBeChecked()
    expect(screen.getByRole('switch', { name: 'Send error reports' })).toBeDisabled()
  })

  it('Continue records nothing while an off switch is set', async () => {
    mocks.get.mockResolvedValue({
      success: true,
      data: { ...FRESH, disabled_by: 'ci', disabled_by_var: 'CI' }
    })
    const onNext = await renderLoaded()
    await screen.findByTestId('telemetry-off')
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(onNext).toHaveBeenCalledTimes(1)
    expect(mocks.set).not.toHaveBeenCalled()
  })
})
