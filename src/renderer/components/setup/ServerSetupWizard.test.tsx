/**
 * Component tests for the gh-1105 server setup / reconfigure wizard.
 *
 * `webSetupApi` (`@/lib/web-setup-api`) is owned by a parallel slice — it's
 * mocked here per the settled contract in `shared/types/server-setup.types`.
 * Radix Select portals don't render reliably under jsdom, so the
 * `@/components/ui/select` module is shimmed with a native `<select>` (same
 * convention as `AgentLauncher.test.tsx`), forwarding `id`/`disabled`/ARIA
 * props so the Label htmlFor ↔ control id wiring still applies.
 */

import type { ServerSetupAnswers } from '@shared/types/server-setup.types'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { api, logError, remotePolicy, primeServerCapabilityMock } = vi.hoisted(() => ({
  remotePolicy: vi.fn(
    (_policy?: 'unrestricted' | 'view-only' | 'off' | 'unresolved') =>
      'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
  ),
  primeServerCapabilityMock: vi.fn(),
  api: {
    getStatus: vi.fn(),
    validate: vi.fn(),
    apply: vi.fn(),
    getServerConfig: vi.fn(),
    applyServerConfig: vi.fn()
  },
  logError: vi.fn()
}))

vi.mock('@/lib/web-setup-api', () => ({ webSetupApi: api }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: logError }))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/tauri-runtime')>()
  return { ...actual, primeServerCapability: primeServerCapabilityMock }
})
vi.mock('@/hooks/use-server-remote-policy', async () => {
  const { useSyncExternalStore } = await import('react')
  const runtime = await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
  return {
    useServerRemotePolicy: () => {
      const snapshot = useSyncExternalStore(
        runtime.subscribeServerCapability,
        runtime.getServerCapabilitySnapshot()
      )
      return remotePolicy(snapshot.remotePolicy)
    },
    remotePolicyAdminText: (policy: string) =>
      policy === 'off'
        ? 'Turned off by your administrator'
        : policy === 'view-only'
          ? 'Limited to view-only by your administrator'
          : null
  }
})

// The reconfigure form uses SettingsSelect, which renders Radix items
// directly; stand it in with a native select, like the ui/select mock below.
vi.mock('@/components/settings/SettingsSelect', () => ({
  SettingsSelect: ({
    options,
    value,
    onValueChange,
    disabled,
    ...props
  }: {
    options: readonly { value: string; label: string }[]
    value?: string
    onValueChange?: (v: string) => void
    disabled?: boolean
    [k: string]: unknown
  }) => (
    <select
      {...props}
      disabled={disabled}
      value={value ?? ''}
      onChange={(e) => onValueChange?.(e.target.value)}
    >
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  )
}))

vi.mock('@/components/ui/select', async () => {
  const { createContext, useContext, Children, isValidElement } = await import('react')
  type Item = { value: string; label: React.ReactNode }
  const SelectCtx = createContext<{
    value?: string
    disabled?: boolean
    onValueChange?: (v: string) => void
    items: Item[]
  }>({ items: [] })
  const SelectItem = (_props: { value: string; children: React.ReactNode }) => null
  return {
    Select: ({
      value,
      onValueChange,
      disabled,
      children
    }: {
      value?: string
      onValueChange?: (v: string) => void
      disabled?: boolean
      children: React.ReactNode
    }) => {
      const items: Item[] = []
      const walk = (node: React.ReactNode): void => {
        if (!isValidElement(node)) return
        if (node.type === SelectItem) {
          items.push({ value: node.props.value, label: node.props.children })
        }
        Children.forEach(node.props.children, walk)
      }
      Children.forEach(children, walk)
      return (
        <SelectCtx.Provider value={{ value, onValueChange, disabled, items }}>
          {children}
        </SelectCtx.Provider>
      )
    },
    SelectTrigger: ({
      children: _children,
      ...props
    }: {
      children?: React.ReactNode
      [k: string]: unknown
    }) => {
      const ctx = useContext(SelectCtx)
      return (
        <select
          {...props}
          disabled={ctx.disabled}
          value={ctx.value ?? ''}
          onChange={(e) => ctx.onValueChange?.(e.target.value)}
        >
          {ctx.items.map((item) => (
            <option key={item.value} value={item.value}>
              {item.label}
            </option>
          ))}
        </select>
      )
    },
    SelectValue: () => null,
    SelectContent: ({ children }: { children: React.ReactNode }) => <>{children}</>,
    SelectItem,
    SelectGroup: ({ children }: { children: React.ReactNode }) => <>{children}</>,
    SelectLabel: () => null,
    SelectSeparator: () => null,
    SelectScrollUpButton: () => null,
    SelectScrollDownButton: () => null
  }
})

import { __resetServerCapabilityCache } from '@/lib/tauri-runtime'
import { ServerSetupWizard } from './ServerSetupWizard'

const DEFAULT_ANSWERS: ServerSetupAnswers = {
  host: '127.0.0.1',
  port: 8080,
  sessionsDir: '/home/u/.local/state/termul/sessions',
  projectsFile: '/home/u/.local/state/termul/projects.json',
  allowRemoteWrites: false,
  updateChannel: null,
  updateIntervalSecs: 21600
}

const ok = <T,>(data: T) => ({ success: true as const, data })
const fail = (error: string, code = 'TEST_ERROR') => ({
  success: false as const,
  error,
  code
})

function statusResponse(defaults: ServerSetupAnswers = DEFAULT_ANSWERS, configError?: string) {
  return ok({ setupRequired: true, configError, defaults })
}

describe('ServerSetupWizard (setup mode)', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  beforeEach(() => {
    vi.clearAllMocks()
    remotePolicy.mockReset()
    remotePolicy.mockReturnValue('unrestricted')
    primeServerCapabilityMock.mockReset()
    __resetServerCapabilityCache()
    // The restarting screen's /health poll must never reach a real socket.
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('no server')))
    api.getStatus.mockResolvedValue(statusResponse())
    api.validate.mockResolvedValue(ok({ ok: true, fieldErrors: {} }))
    api.apply.mockResolvedValue(ok({ ok: true, host: '127.0.0.1', port: 8080 }))
    api.getServerConfig.mockResolvedValue(ok({ config: DEFAULT_ANSWERS }))
    api.applyServerConfig.mockResolvedValue(ok({ ok: true, host: '127.0.0.1', port: 8080 }))
  })

  it('prefills the form from getStatus() defaults', async () => {
    render(<ServerSetupWizard mode="setup" />)

    await waitFor(() => expect(screen.getByText('Set up Troupe')).toBeInTheDocument())
    expect(api.getStatus).toHaveBeenCalledTimes(1)
    expect(screen.getByLabelText('Port')).toHaveValue(8080)
    expect(screen.getByLabelText('Where can Troupe be reached?')).toHaveValue('127.0.0.1')
  })

  it('explains when a saved config could not be used', async () => {
    api.getStatus.mockResolvedValue(
      statusResponse(DEFAULT_ANSWERS, "invalid host 'bogus', port must not be 0")
    )
    render(<ServerSetupWizard mode="setup" />)

    const notice = await screen.findByText(/couldn't be used/)
    expect(notice).toHaveTextContent("invalid host 'bogus'")
    // The form still pre-fills so the operator can correct the values.
    expect(screen.getByLabelText('Port')).toHaveValue(8080)
  })

  it('does not fetch when initial answers are provided', () => {
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    expect(api.getStatus).not.toHaveBeenCalled()
    expect(screen.getByLabelText('Port')).toHaveValue(8080)
  })

  it('first run has no writes switch on any bind; the last card decides it (#2840)', () => {
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    const writesSwitch = { name: 'Let other devices make changes' }
    expect(screen.queryByRole('switch', writesSwitch)).not.toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('Where can Troupe be reached?'), {
      target: { value: '0.0.0.0' }
    })
    expect(screen.queryByRole('switch', writesSwitch)).not.toBeInTheDocument()
    expect(screen.queryByText('Let other devices make changes')).not.toBeInTheDocument()
  })

  it('disables the network host choice under turned-off administrator policy', async () => {
    remotePolicy.mockReturnValue('off')
    render(<ServerSetupWizard mode="setup" initial={{ ...DEFAULT_ANSWERS, host: '0.0.0.0' }} />)

    const hostSelect = screen.getByLabelText('Where can Troupe be reached?')
    expect(screen.getByText('Turned off by your administrator')).toBeInTheDocument()
    expect(hostSelect).toBeDisabled()
    expect(hostSelect).toHaveValue('127.0.0.1')

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))
    await waitFor(() => expect(api.apply).toHaveBeenCalled())
    expect(api.apply).toHaveBeenCalledWith(expect.objectContaining({ host: '127.0.0.1' }))
    // Remote access is off: first run skips Open Troupe from your phone.
    expect(screen.queryByTestId('first-run-phone-card')).not.toBeInTheDocument()
  })

  it('asks both privacy questions, usage on and error reports off', async () => {
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    expect(screen.getByRole('heading', { name: 'Privacy' })).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Share usage stats' })).toBeChecked()
    expect(screen.getByRole('switch', { name: 'Send error reports' })).not.toBeChecked()
    fireEvent.click(screen.getByRole('switch', { name: 'Send error reports' }))

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Not now' }))
    await waitFor(() => expect(api.apply).toHaveBeenCalled())
    expect(api.apply).toHaveBeenCalledWith(
      expect.objectContaining({ privacy: { usageStats: true, errorReports: true } })
    )
    expect(api.validate).toHaveBeenCalledWith(
      expect.not.objectContaining({ privacy: expect.anything() })
    )
  })

  it('reveals the advanced fields behind Advanced options', () => {
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    expect(screen.queryByLabelText('Folder for terminal data')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Advanced options' }))
    expect(screen.getByLabelText('Folder for terminal data')).toHaveValue(
      DEFAULT_ANSWERS.sessionsDir
    )
    expect(screen.getByLabelText('Projects list file')).toHaveValue(DEFAULT_ANSWERS.projectsFile)
  })

  it('asks the update interval only when an update channel is picked', () => {
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    fireEvent.click(screen.getByRole('button', { name: 'Advanced options' }))
    expect(screen.queryByLabelText('How often to check for updates')).not.toBeInTheDocument()

    fireEvent.change(screen.getByLabelText('Updates'), { target: { value: 'stable' } })
    expect(screen.getByLabelText('How often to check for updates')).toHaveValue(21600)
  })

  it('shows per-field errors from validate inline and does not apply', async () => {
    api.validate.mockResolvedValueOnce(
      ok({
        ok: false,
        fieldErrors: { port: 'That port is already in use.' }
      })
    )
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))

    await waitFor(() =>
      expect(screen.getByText('That port is already in use.')).toBeInTheDocument()
    )
    expect(api.apply).not.toHaveBeenCalled()
  })

  it('shows a form-level error when the server cannot be reached', async () => {
    api.validate.mockResolvedValueOnce(fail('connection refused', 'NETWORK_ERROR'))
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))

    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent('Could not reach the server')
    )
    expect(api.apply).not.toHaveBeenCalled()
  })

  it('validates with devices view only, then ends on Open Troupe from your phone', async () => {
    render(
      <ServerSetupWizard
        mode="setup"
        initial={{ ...DEFAULT_ANSWERS, host: '0.0.0.0', allowRemoteWrites: true }}
      />
    )

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))

    const card = await screen.findByTestId('first-run-phone-card')
    expect(api.validate.mock.calls[0][0].allowRemoteWrites).toBe(false)
    expect(api.apply).not.toHaveBeenCalled()
    expect(card).toHaveTextContent('Open Troupe from your phone')
    expect(card).toHaveTextContent(
      'Sign in with GitHub, scan a code on your phone, and allow it. Takes about a minute, or do it later in Settings.'
    )
    expect(screen.getByRole('button', { name: 'Set up' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Not now' })).toBeInTheDocument()
  })

  it('Not now applies with devices view only and restarts', async () => {
    api.apply.mockResolvedValueOnce(
      ok({ ok: true, host: '0.0.0.0', port: 9090, webAuthToken: 'tok-1' })
    )
    render(<ServerSetupWizard mode="setup" initial={{ ...DEFAULT_ANSWERS, host: '0.0.0.0' }} />)

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Not now' }))

    await waitFor(() => expect(screen.getByText('Restarting Troupe')).toBeInTheDocument())
    expect(api.apply).toHaveBeenCalledWith(
      expect.objectContaining({ host: '0.0.0.0', allowRemoteWrites: false })
    )
    expect(logError).toHaveBeenCalledWith(
      expect.objectContaining({ message: 'first run: Open Troupe from your phone -> Not now' })
    )
  })

  it('Set up lets approved devices make changes on a network bind', async () => {
    api.apply.mockResolvedValueOnce(ok({ ok: true, host: '0.0.0.0', port: 9090 }))
    render(<ServerSetupWizard mode="setup" initial={{ ...DEFAULT_ANSWERS, host: '0.0.0.0' }} />)

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Set up' }))

    await waitFor(() => expect(screen.getByText('Restarting Troupe')).toBeInTheDocument())
    expect(api.apply).toHaveBeenCalledWith(
      expect.objectContaining({ host: '0.0.0.0', allowRemoteWrites: true })
    )
  })

  it('Set up on a loopback bind keeps writes off (CLI parity)', async () => {
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Set up' }))

    await waitFor(() => expect(api.apply).toHaveBeenCalled())
    expect(api.apply).toHaveBeenCalledWith(
      expect.objectContaining({ host: '127.0.0.1', allowRemoteWrites: false })
    )
  })

  it('a refused apply goes back to the form with the error', async () => {
    api.apply.mockResolvedValueOnce(ok({ ok: false, fieldErrors: { port: 'Port taken.' } }))
    render(<ServerSetupWizard mode="setup" initial={DEFAULT_ANSWERS} />)

    fireEvent.submit(screen.getByRole('form', { name: 'Set up Troupe' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Not now' }))

    expect(await screen.findByText('Port taken.')).toBeInTheDocument()
    expect(screen.queryByTestId('first-run-phone-card')).not.toBeInTheDocument()
  })

  it('shows the load error with a retry path', async () => {
    api.getStatus.mockReset()
    api.getStatus.mockRejectedValueOnce(new Error('down')).mockResolvedValueOnce(statusResponse())
    render(<ServerSetupWizard mode="setup" />)

    await waitFor(() =>
      expect(screen.getByText(/Could not load the server settings/)).toBeInTheDocument()
    )
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(screen.getByText('Set up Troupe')).toBeInTheDocument())
    expect(api.getStatus).toHaveBeenCalledTimes(2)
  })
})

describe('ServerSetupWizard (reconfigure mode)', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  beforeEach(() => {
    vi.clearAllMocks()
    remotePolicy.mockReset()
    remotePolicy.mockReturnValue('unrestricted')
    primeServerCapabilityMock.mockReset()
    __resetServerCapabilityCache()
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('no server')))
    api.getStatus.mockResolvedValue(statusResponse())
    api.validate.mockResolvedValue(ok({ ok: true, fieldErrors: {} }))
    api.apply.mockResolvedValue(ok({ ok: true, host: '127.0.0.1', port: 8080 }))
    api.getServerConfig.mockResolvedValue(ok({ config: DEFAULT_ANSWERS }))
    api.applyServerConfig.mockResolvedValue(ok({ ok: true, host: '127.0.0.1', port: 8080 }))
  })

  it('prefills from getServerConfig() and submits through applyServerConfig', async () => {
    api.getServerConfig.mockResolvedValueOnce(
      ok({ config: { ...DEFAULT_ANSWERS, host: '0.0.0.0', allowRemoteWrites: true } })
    )
    render(<ServerSetupWizard mode="reconfigure" />)

    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Save and restart' })).toBeInTheDocument()
    )
    expect(api.getServerConfig).toHaveBeenCalledTimes(1)
    // A public-bind config surfaces the remote-writes question, answered on.
    expect(screen.getByRole('switch', { name: 'Let other devices make changes' })).toBeChecked()

    fireEvent.submit(screen.getByRole('form', { name: 'Server settings' }))
    await waitFor(() =>
      expect(api.applyServerConfig).toHaveBeenCalledWith(
        expect.objectContaining({ host: '0.0.0.0', allowRemoteWrites: true })
      )
    )
    expect(api.apply).not.toHaveBeenCalled()
  })

  it('disables the host selector in reconfigure mode under turned-off administrator policy', () => {
    remotePolicy.mockReturnValue('off')
    render(
      <ServerSetupWizard mode="reconfigure" initial={{ ...DEFAULT_ANSWERS, host: '0.0.0.0' }} />
    )

    expect(screen.getByLabelText('Where can Troupe be reached?')).toBeDisabled()
    expect(screen.getByText('Turned off by your administrator')).toBeInTheDocument()
  })

  it('does not fetch when initial answers are provided', () => {
    render(<ServerSetupWizard mode="reconfigure" initial={DEFAULT_ANSWERS} />)

    expect(api.getServerConfig).not.toHaveBeenCalled()
    expect(screen.getByLabelText('Port')).toHaveValue(8080)
  })

  it('preserves host and writes answers while a delayed /health probe is unresolved', async () => {
    __resetServerCapabilityCache()
    remotePolicy.mockImplementation((policy) => policy ?? 'unresolved')
    const runtime =
      await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
    primeServerCapabilityMock.mockImplementation(runtime.primeServerCapability)
    let resolveHealth: ((response: Response) => void) | undefined
    vi.stubGlobal(
      'fetch',
      vi.fn(
        () =>
          new Promise<Response>((resolve) => {
            resolveHealth = resolve
          })
      )
    )

    render(
      <ServerSetupWizard
        mode="reconfigure"
        initial={{ ...DEFAULT_ANSWERS, host: '0.0.0.0', allowRemoteWrites: true }}
      />
    )

    const hostSelect = screen.getByLabelText('Where can Troupe be reached?')
    const writesSwitch = screen.getByRole('switch', { name: 'Let other devices make changes' })
    expect(hostSelect).toBeDisabled()
    expect(hostSelect).toHaveValue('0.0.0.0')
    expect(writesSwitch).toBeDisabled()
    expect(writesSwitch).toBeChecked()

    resolveHealth?.({
      ok: true,
      status: 200,
      json: async () => ({
        status: 'ok',
        allowRemoteWrites: true,
        remotePolicy: 'unrestricted'
      })
    } as Response)

    await waitFor(() => expect(hostSelect).not.toBeDisabled())
    expect(hostSelect).toHaveValue('0.0.0.0')
    expect(writesSwitch).not.toBeDisabled()
    expect(writesSwitch).toBeChecked()

    fireEvent.submit(screen.getByRole('form', { name: 'Server settings' }))
    await waitFor(() =>
      expect(api.validate).toHaveBeenCalledWith(
        expect.objectContaining({ host: '0.0.0.0', allowRemoteWrites: true })
      )
    )
    primeServerCapabilityMock.mockReset()
    __resetServerCapabilityCache()
  })
})
