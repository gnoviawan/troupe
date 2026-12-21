import type { DeviceAccess, DevicePublic } from '@shared/types/generated/protocol'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { type AcpTransport, AcpTransportError } from '@/lib/acp-transport'
import {
  _resetDeviceTrustStoreForTesting,
  type AllowAccess,
  recordPendingApprovalCode,
  useDeviceList
} from './use-device-trust'

const log = vi.hoisted(() =>
  vi.fn((_entry: { level: string; message: string }) => Promise.resolve())
)
vi.mock('@/lib/log-api', () => ({ logFrontendError: log }))

const PENDING: DevicePublic = {
  id: 'dev-phone',
  name: 'Safari on iPhone',
  platform: 'iOS',
  firstSeen: 1_700_000_000_000,
  lastSeen: 1_700_000_000_000,
  access: 'view-only',
  approval: 'pending',
  revoked: false
}

/** A host with one pending device; `failSetAccess` makes `devices.set_access` fail. */
function host(failSetAccess = false) {
  let devices: DevicePublic[] = [PENDING]
  const update = (patch: Partial<DevicePublic>): DevicePublic => {
    devices = devices.map((d) => (d.id === PENDING.id ? { ...d, ...patch } : d))
    return devices[0]
  }
  const transport = {
    listDevices: vi.fn(async () => devices),
    approveDevice: vi.fn(async (_id: string, _code: string, access: DeviceAccess) =>
      update({ approval: 'approved', access })
    ),
    setDeviceAccess: vi.fn(async (_id: string, access: DeviceAccess) => {
      if (failSetAccess) throw new AcpTransportError('INTERNAL', 'set_access failed')
      return update({ access })
    }),
    getAuthenticatedDeviceId: () => null,
    onEvent: () => () => {}
  } satisfies Partial<AcpTransport>
  return transport
}

/** The device rows as a user reads them, and the three allow choices. */
function Harness(props: { transport: Partial<AcpTransport> }): React.JSX.Element {
  const list = useDeviceList({ remotePolicy: 'unrestricted', transport: props.transport })
  const allow = (access: AllowAccess) => () => void list.allowDevice(PENDING.id, access)
  return (
    <div>
      {list.devices.map((d) => (
        <p key={d.id}>{`${d.name}: ${d.approval}, ${d.access}`}</p>
      ))}
      {list.actionError && <p role="alert">{list.actionError.message}</p>}
      <button type="button" onClick={allow('full')}>
        Allow, full control
      </button>
      <button type="button" onClick={allow('view')}>
        View only
      </button>
    </div>
  )
}

async function renderHost(transport: Partial<AcpTransport>): Promise<void> {
  render(<Harness transport={transport} />)
  await screen.findByText('Safari on iPhone: pending, view-only')
}

describe('useDeviceList().allowDevice', () => {
  afterEach(() => {
    _resetDeviceTrustStoreForTesting()
    log.mockClear()
  })

  it('Allow, full control approves the device, then gives it full control', async () => {
    const transport = host()
    await renderHost(transport)
    recordPendingApprovalCode(PENDING.id, '482913')

    fireEvent.click(screen.getByRole('button', { name: 'Allow, full control' }))

    await screen.findByText('Safari on iPhone: approved, full-control')
    expect(transport.approveDevice).toHaveBeenCalledWith(PENDING.id, '482913', 'view-only')
    expect(transport.setDeviceAccess).toHaveBeenCalledWith(PENDING.id, 'full-control')
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('View only approves the device and changes nothing else', async () => {
    const transport = host()
    await renderHost(transport)
    recordPendingApprovalCode(PENDING.id, '482913')

    fireEvent.click(screen.getByRole('button', { name: 'View only' }))

    await screen.findByText('Safari on iPhone: approved, view-only')
    expect(transport.setDeviceAccess).not.toHaveBeenCalled()
  })

  it('when full control fails, the device stays approved as View only and the error shows', async () => {
    const transport = host(true)
    await renderHost(transport)
    recordPendingApprovalCode(PENDING.id, '482913')

    fireEvent.click(screen.getByRole('button', { name: 'Allow, full control' }))

    await screen.findByText('Safari on iPhone: approved, view-only')
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not update device trust. Try again.'
    )
    await waitFor(() =>
      expect(log.mock.calls.map(([entry]) => entry.message)).toContain(
        'devices.allow left the device approved as view-only'
      )
    )
    // The boundary log names the step and the outcome, never the approval code.
    for (const [entry] of log.mock.calls) expect(entry.message).not.toContain('482913')
  })
})
