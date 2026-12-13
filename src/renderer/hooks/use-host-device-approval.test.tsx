import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DevicesGroup } from '@/components/settings/remote-access/DevicesGroup'
import type { AcpTransport } from '@/lib/acp-transport'
import {
  HOST_DEVICE_APPROVAL_PATH,
  useHostDeviceApproval,
  useSetHostDeviceApproval
} from './use-host-device-approval'
import { HOST_REMOTE_WRITES_HOST_ONLY } from './use-host-remote-writes'

const runtime = vi.hoisted(() => ({ tauri: false }))
vi.mock('@/lib/tauri-runtime', async () => {
  const actual = await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
  return { ...actual, isTauriContext: () => runtime.tauri }
})
vi.mock('@/lib/ipc/http', async () => {
  const actual = await vi.importActual<typeof import('@/lib/ipc/http')>('@/lib/ipc/http')
  return { ...actual, serverBase: () => 'http://host.test' }
})
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const transport: Partial<AcpTransport> = {
  listDevices: vi.fn(async () => []),
  getAuthenticatedDeviceId: () => null,
  onEvent: () => () => {}
}

/** The Devices section wired to the real hooks, as RemoteAccessSettings wires it. */
function Harness(): React.JSX.Element {
  const value = useHostDeviceApproval(true)
  const control = useSetHostDeviceApproval()
  return (
    <DevicesGroup
      enabled
      remotePolicy="unrestricted"
      hostWrites
      writesSaving={false}
      writesError={null}
      onWritesChange={() => {}}
      approval={
        control.supported
          ? {
              value,
              saving: control.saving,
              error: control.error,
              unavailableReason: control.unavailableReason,
              onChange: (next) => void control.setRequireApproval(next)
            }
          : null
      }
      login="ana-dev"
      onAddDevice={() => {}}
      transport={transport}
    />
  )
}

interface Sent {
  url: string
  method: string
  headers: Record<string, string>
  body: unknown
}

/** A host that answers `GET /server/config` and `POST /server/device-approval`. */
function fakeHost(initial: boolean, refuse?: string): Sent[] {
  let requireApproval = initial
  const sent: Sent[] = []
  vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
    const url = String(input)
    const method = init?.method ?? 'GET'
    const body = init?.body ? JSON.parse(String(init.body)) : undefined
    sent.push({ url, method, headers: (init?.headers ?? {}) as Record<string, string>, body })
    const json = (data: unknown) =>
      new Response(JSON.stringify(data), { headers: { 'content-type': 'application/json' } })
    if (url.endsWith(HOST_DEVICE_APPROVAL_PATH)) {
      if (refuse) return json({ success: false, error: refuse, code: 'FORBIDDEN' })
      requireApproval = (body as { requireApproval: boolean }).requireApproval
      return json({ success: true, data: { requireApproval } })
    }
    if (url.endsWith('/server/config')) {
      return json({ success: true, data: { config: {}, requireDeviceApproval: requireApproval } })
    }
    return json({ success: false, error: 'not found', code: 'NOT_FOUND' })
  })
  return sent
}

const SWITCH = { name: 'Require approval for new devices' }

describe('Require approval for new devices (web)', () => {
  beforeEach(() => {
    runtime.tauri = false
  })
  afterEach(() => {
    window.sessionStorage.removeItem('troupe.hostLocalToken')
    vi.restoreAllMocks()
  })

  it('reads requireDeviceApproval from /server/config', async () => {
    fakeHost(true)
    render(<Harness />)
    await waitFor(() => expect(screen.getByRole('switch', SWITCH)).toBeChecked())
  })

  it('writes POST /server/device-approval with the host-local credential and shows the new value', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    const sent = fakeHost(false)
    render(<Harness />)
    const sw = await screen.findByRole('switch', SWITCH)
    await waitFor(() => expect(sw).toBeEnabled())
    expect(sw).not.toBeChecked()
    await act(async () => {
      fireEvent.click(sw)
    })
    await waitFor(() => expect(sw).toBeChecked())
    const post = sent.find((s) => s.method === 'POST')
    expect(post?.url).toBe(`http://host.test${HOST_DEVICE_APPROVAL_PATH}`)
    expect(post?.body).toEqual({ requireApproval: true })
    expect(post?.headers['x-troupe-host-local']).toBe('host-local-proof')
  })

  it('shows the host refusal and keeps the old value', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    fakeHost(false, 'Only an owner can change this')
    render(<Harness />)
    const sw = await screen.findByRole('switch', SWITCH)
    await waitFor(() => expect(sw).toBeEnabled())
    await act(async () => {
      fireEvent.click(sw)
    })
    expect(await screen.findByRole('alert')).toHaveTextContent('Only an owner can change this')
    expect(sw).not.toBeChecked()
  })

  it('a browser without the host-local credential sees it disabled with the reason and sends nothing', async () => {
    const sent = fakeHost(false)
    render(<Harness />)
    const sw = await screen.findByRole('switch', SWITCH)
    await waitFor(() => expect(sent.some((s) => s.url.endsWith('/server/config'))).toBe(true))
    expect(sw).toBeDisabled()
    expect(screen.getByText(HOST_REMOTE_WRITES_HOST_ONLY)).toBeInTheDocument()
    expect(sent.some((s) => s.method === 'POST')).toBe(false)
  })

  it('stays disabled when the host does not report the setting', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    vi.spyOn(globalThis, 'fetch').mockImplementation(
      async () =>
        new Response(JSON.stringify({ success: true, data: { config: {} } }), {
          headers: { 'content-type': 'application/json' }
        })
    )
    render(<Harness />)
    const sw = await screen.findByRole('switch', SWITCH)
    await waitFor(() => expect(globalThis.fetch).toHaveBeenCalled())
    expect(sw).toBeDisabled()
  })
})

describe('Require approval for new devices (desktop app)', () => {
  afterEach(() => {
    runtime.tauri = false
    vi.restoreAllMocks()
  })

  it('hides the row and makes no HTTP call: the desktop host has no /server routes', async () => {
    runtime.tauri = true
    const fetchSpy = vi.spyOn(globalThis, 'fetch')
    render(<Harness />)
    await screen.findByRole('switch', { name: 'Let my devices make changes' })
    expect(screen.queryByRole('switch', SWITCH)).toBeNull()
    expect(fetchSpy).not.toHaveBeenCalled()
  })
})
