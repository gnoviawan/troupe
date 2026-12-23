import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useTelemetryConsentStore } from '@/stores/telemetry-consent-store'
import {
  type FakeTelemetryHost,
  fakeTelemetryHost,
  RESET_INSTALL_ID
} from '@/test-utils/fake-telemetry-host'
import { PrivacyPage } from './PrivacyPage'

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

const HOST: TelemetryView = {
  install_id: '3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b',
  anonymous: true,
  usage: 'granted',
  errors: 'undecided',
  noticed_at_ms: 1_700_000_000_000,
  disabled_by: null,
  disabled_by_var: null
}

let host: FakeTelemetryHost

beforeEach(() => {
  useTelemetryConsentStore.setState({ view: null })
  vi.clearAllMocks()
  host = fakeTelemetryHost(HOST)
  mocks.get.mockImplementation(() => host.get())
  mocks.set.mockImplementation((change: TelemetryConsentChange) => host.set(change))
})

describe('PrivacyPage', () => {
  it('shows the three switches from the host and the install id', async () => {
    render(<PrivacyPage />)
    expect(await screen.findByRole('switch', { name: 'Anonymous daily ping' })).toBeChecked()
    expect(screen.getByRole('switch', { name: 'Usage stats' })).toBeChecked()
    expect(screen.getByRole('switch', { name: 'Error reports' })).not.toBeChecked()
    expect(screen.getByText('3f9c2e71-8a4d-4b0e-9d6a-1c5f7e0ba21b')).toBeInTheDocument()
  })

  it('shows usage off while nothing is sent before the notice, and turning it on records the notice', async () => {
    host.view = { ...HOST, usage: 'undecided', noticed_at_ms: null }
    render(<PrivacyPage />)
    const usage = await screen.findByRole('switch', { name: 'Usage stats' })
    expect(usage).not.toBeChecked()
    fireEvent.click(usage)
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Usage stats' })).toBeChecked())
    expect(mocks.set).toHaveBeenCalledWith({ usage: 'granted', noticed: true })
  })

  it('turns each tier on or off on the host', async () => {
    render(<PrivacyPage />)
    fireEvent.click(await screen.findByRole('switch', { name: 'Error reports' }))
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Error reports' })).toBeChecked())
    fireEvent.click(screen.getByRole('switch', { name: 'Usage stats' }))
    await waitFor(() =>
      expect(screen.getByRole('switch', { name: 'Usage stats' })).not.toBeChecked()
    )
    fireEvent.click(screen.getByRole('switch', { name: 'Anonymous daily ping' }))
    await waitFor(() =>
      expect(screen.getByRole('switch', { name: 'Anonymous daily ping' })).not.toBeChecked()
    )
    expect(mocks.set.mock.calls.map(([change]) => change)).toEqual([
      { errors: 'granted', noticed: true },
      { usage: 'denied', noticed: true },
      { anonymous: false }
    ])
  })

  it('keeps a switch focused and enabled while its change is saving', async () => {
    let finish: () => void = () => {}
    mocks.set.mockReturnValue(
      new Promise((resolve) => {
        finish = () => resolve({ success: true, data: { ...HOST, errors: 'granted' } })
      })
    )
    render(<PrivacyPage />)
    const errors = await screen.findByRole('switch', { name: 'Error reports' })
    errors.focus()
    fireEvent.click(errors)
    await waitFor(() => expect(mocks.set).toHaveBeenCalledTimes(1))
    expect(errors).toBeEnabled()
    expect(errors).toHaveFocus()
    await act(async () => finish())
  })

  it('Reset ID shows the new id', async () => {
    render(<PrivacyPage />)
    fireEvent.click(await screen.findByRole('button', { name: 'Reset ID' }))
    expect(await screen.findByText(RESET_INSTALL_ID)).toBeInTheDocument()
    expect(mocks.set).toHaveBeenCalledWith({ reset_install_id: true })
  })

  it('names DO_NOT_TRACK and disables every switch when it is set', async () => {
    host.view = { ...HOST, disabled_by: 'env', disabled_by_var: 'DO_NOT_TRACK' }
    render(<PrivacyPage />)
    expect(await screen.findByTestId('telemetry-off')).toHaveTextContent(
      'Off Nothing is sent. DO_NOT_TRACK is set where this host runs. Remove it to use the switches below.'
    )
    for (const name of ['Anonymous daily ping', 'Usage stats', 'Error reports']) {
      expect(screen.getByRole('switch', { name })).toBeDisabled()
      expect(screen.getByRole('switch', { name })).not.toBeChecked()
    }
    expect(screen.queryByRole('button', { name: 'Reset ID' })).not.toBeInTheDocument()
  })

  it('names TROUPE_TELEMETRY=off and a CI marker', async () => {
    host.view = { ...HOST, disabled_by: 'env', disabled_by_var: 'TROUPE_TELEMETRY' }
    const { unmount } = render(<PrivacyPage />)
    expect(await screen.findByTestId('telemetry-off')).toHaveTextContent('TROUPE_TELEMETRY=off')
    unmount()
    host.view = { ...HOST, disabled_by: 'ci', disabled_by_var: 'GITHUB_ACTIONS' }
    render(<PrivacyPage />)
    expect(await screen.findByTestId('telemetry-off')).toHaveTextContent(
      'GITHUB_ACTIONS is set, so this host counts as a CI run.'
    )
  })

  it('says view only when the host refuses a change from this device', async () => {
    mocks.set.mockResolvedValue({ success: false, error: 'remote', code: 'FORBIDDEN' })
    render(<PrivacyPage />)
    fireEvent.click(await screen.findByRole('switch', { name: 'Error reports' }))
    expect(
      await screen.findByText(
        'View only on this device. The host owner changes what this host shares.'
      )
    ).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Error reports' })).toBeDisabled()
  })
})
