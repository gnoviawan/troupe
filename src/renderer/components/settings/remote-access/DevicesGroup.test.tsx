import type { DeviceAccess, DevicePublic } from '@shared/types/generated/protocol'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  _resetDeviceTrustStoreForTesting,
  recordPendingApprovalCode
} from '@/hooks/use-device-trust'
import { type AcpTransport, AcpTransportError } from '@/lib/acp-transport'
import { DevicesGroup, type DevicesGroupProps, deviceMetaLine } from './DevicesGroup'

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => true }
})

// Fixtures are relative to the real clock: the Devices section groups by it.
const NOW = Date.now()
const DAY = 86_400_000

const PENDING_PHONE: DevicePublic = {
  id: 'dev-pending-1',
  name: 'Pixel 8',
  platform: 'Android',
  firstSeen: NOW - 15_000,
  lastSeen: NOW - 5_000,
  access: 'full-control',
  approval: 'pending',
  revoked: false
}
const LAPTOP: DevicePublic = {
  id: 'dev-laptop',
  name: 'MacBook Air',
  platform: 'macOS',
  firstSeen: NOW - 3_600_000,
  lastSeen: NOW - 120_000,
  access: 'full-control',
  approval: 'approved',
  revoked: false,
  origin: 'connect'
}
const TABLET: DevicePublic = {
  id: 'dev-tablet',
  name: 'iPad Air',
  platform: 'iPadOS',
  firstSeen: NOW - 7_200_000,
  lastSeen: NOW - 300_000,
  access: 'view-only',
  approval: 'approved',
  revoked: false,
  origin: 'paired'
}
const LEGACY: DevicePublic = {
  ...TABLET,
  id: 'dev-legacy',
  name: 'Kitchen iPad',
  origin: 'compat',
  compat: true
}
/** An own-account Connect device that viewed at once and asks to make changes (H2). */
const CONNECT_VIEWER: DevicePublic = {
  id: 'dev-connect-1',
  name: 'Pixel 9',
  platform: 'Android',
  firstSeen: NOW - 60_000,
  lastSeen: NOW - 10_000,
  access: 'view-only',
  approval: 'approved',
  revoked: false,
  origin: 'connect',
  changesRequested: true
}
const REVOKED: DevicePublic = { ...TABLET, id: 'dev-revoked', name: 'Old Browser', revoked: true }

type Fn<T extends (...args: never[]) => unknown> = ReturnType<typeof vi.fn<T>>

interface FakeTransport extends Partial<AcpTransport> {
  listDevices: Fn<() => Promise<DevicePublic[]>>
  approveDevice: Fn<(id: string, code: string, access: DeviceAccess) => Promise<DevicePublic>>
  rejectDevice: Fn<(id: string) => Promise<{ deviceId: string; rejected: true }>>
  revokeDevice: Fn<(id: string) => Promise<{ deviceId: string; revoked: true }>>
  setDeviceAccess: Fn<(id: string, access: DeviceAccess) => Promise<DevicePublic>>
  restoreDevice: Fn<(id: string) => Promise<DevicePublic>>
  forgetDevice: Fn<(id: string) => Promise<{ deviceId: string; forgotten: true }>>
  emit: (event: string, payload: unknown) => void
}

function fakeTransport(devices: DevicePublic[], currentId: string | null = null): FakeTransport {
  const listeners = new Map<string, Set<(payload: unknown) => void>>()
  let list = [...devices]
  const find = (id: string): DevicePublic => {
    const d = list.find((x) => x.id === id)
    if (!d) throw new AcpTransportError('DEVICE_NOT_FOUND', 'missing')
    return d
  }
  return {
    listDevices: vi.fn(async () => list),
    approveDevice: vi.fn(async (id: string, _code: string, access: DeviceAccess) => {
      list = list.map((d) => (d.id === id ? { ...d, access, approval: 'approved' as const } : d))
      return find(id)
    }),
    rejectDevice: vi.fn(async (id: string) => {
      list = list.map((d) => (d.id === id ? { ...d, approval: 'rejected' as const } : d))
      return { deviceId: id, rejected: true as const }
    }),
    revokeDevice: vi.fn(async (id: string) => {
      list = list.map((d) => (d.id === id ? { ...d, revoked: true } : d))
      return { deviceId: id, revoked: true as const }
    }),
    setDeviceAccess: vi.fn(async (id: string, access: DeviceAccess) => {
      list = list.map((d) => (d.id === id ? { ...d, access } : d))
      return find(id)
    }),
    restoreDevice: vi.fn(async (id: string) => {
      list = list.map((d) =>
        d.id === id ? { ...d, revoked: false, access: 'view-only' as const } : d
      )
      return find(id)
    }),
    forgetDevice: vi.fn(async (id: string) => {
      list = list.filter((d) => d.id !== id)
      return { deviceId: id, forgotten: true as const }
    }),
    getAuthenticatedDeviceId: vi.fn(() => currentId),
    getAuthenticatedDeviceAccess: vi.fn(() => null),
    cancelPendingDevice: vi.fn(async () => {}),
    onEvent<T>(event: string, cb: (payload: T) => void): () => void {
      const set = listeners.get(event) ?? new Set()
      listeners.set(event, set)
      const wrapped = cb as (payload: unknown) => void
      set.add(wrapped)
      return () => set.delete(wrapped)
    },
    emit(event: string, payload: unknown): void {
      for (const cb of listeners.get(event) ?? []) cb(payload)
    }
  }
}

function renderGroup(transport: FakeTransport, overrides: Partial<DevicesGroupProps> = {}) {
  const props: DevicesGroupProps = {
    enabled: true,
    remotePolicy: 'unrestricted',
    hostWrites: true,
    approval: null,
    login: 'ana-dev',
    onFocus: vi.fn(),
    transport,
    ...overrides
  }
  const view = render(<DevicesGroup {...props} />)
  return { ...view, props }
}

const HOST_ONLY =
  'Change this from Troupe on the host computer. Only Troupe running there can change it.'

/** Open a Radix menu the way a pointer does. */
function openMenu(button: HTMLElement): void {
  fireEvent.pointerDown(button, { button: 0, ctrlKey: false })
}

const accessButton = (row: HTMLElement, name: string): HTMLElement =>
  within(row).getByRole('button', { name: new RegExp(`^Access for ${name}: `) })

async function chooseAccess(row: HTMLElement, name: string, label: string): Promise<void> {
  openMenu(accessButton(row, name))
  fireEvent.click(await screen.findByRole('menuitemradio', { name: new RegExp(`^${label}`) }))
}

const stale = (id: string, days: number): DevicePublic => ({
  ...TABLET,
  id,
  name: `Old ${id}`,
  lastSeen: NOW - days * DAY
})

describe('Remote access > Devices', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    _resetDeviceTrustStoreForTesting()
  })
  afterEach(() => _resetDeviceTrustStoreForTesting())

  it('counts the active devices beside the title and lists This device first', async () => {
    renderGroup(fakeTransport([TABLET, LAPTOP, REVOKED], TABLET.id))
    await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(screen.getByText('2 active')).toBeInTheDocument()
    const rows = screen.getAllByTestId(/^device-row-/).map((r) => r.dataset.testid)
    expect(rows).toEqual([`device-row-${TABLET.id}`, `device-row-${LAPTOP.id}`])
    expect(
      within(screen.getByTestId(`device-row-${TABLET.id}`)).getByText('This device')
    ).toBeVisible()
  })

  it('a host with many stale, old access link and removed devices shows one row for each kind', async () => {
    const many = [
      LAPTOP,
      TABLET,
      ...Array.from({ length: 14 }, (_, i) => stale(`stale-${i}`, 40 + i)),
      ...Array.from({ length: 9 }, (_, i) => ({ ...LEGACY, id: `legacy-${i}` })),
      ...Array.from({ length: 77 }, (_, i) => ({ ...REVOKED, id: `removed-${i}` }))
    ]
    renderGroup(fakeTransport(many))
    await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(screen.getAllByTestId(/^device-row-/)).toHaveLength(2)
    expect(screen.getByText('14 devices not seen in 30 days')).toBeInTheDocument()
    expect(screen.getByText('9 devices still use an old access link')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'History: 77 removed devices' })).toBeInTheDocument()
    expect(screen.queryAllByTestId(/^removed-device-row-/)).toHaveLength(0)
  })

  it('Show reveals the devices not seen in 30 days; Remove all asks, then revokes each one', async () => {
    const transport = fakeTransport([LAPTOP, stale('a', 31), stale('b', 60)])
    renderGroup(transport)
    const row = await screen.findByTestId('devices-stale')
    expect(within(row).getByText('2 devices not seen in 30 days')).toBeInTheDocument()
    expect(screen.queryByTestId('device-row-a')).toBeNull()
    fireEvent.click(within(row).getByRole('button', { name: 'Show' }))
    expect(screen.getByTestId('device-row-a')).toBeInTheDocument()
    expect(screen.getByTestId('device-row-b')).toBeInTheDocument()
    expect(within(row).queryByRole('button', { name: 'Show' })).toBeNull()

    fireEvent.click(within(row).getByRole('button', { name: 'Remove all 2' }))
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Remove all 2?')).toBeInTheDocument()
    expect(
      within(dialog).getByText(
        "They can't connect. Restore one to let it back in as view only, or delete it."
      )
    ).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(transport.revokeDevice).not.toHaveBeenCalled()

    fireEvent.click(within(row).getByRole('button', { name: 'Remove all 2' }))
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove all 2' })
    )
    await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledTimes(2))
    expect(transport.revokeDevice).toHaveBeenCalledWith('a')
    expect(transport.revokeDevice).toHaveBeenCalledWith('b')
    expect(transport.revokeDevice).not.toHaveBeenCalledWith(LAPTOP.id)
    await waitFor(() => expect(screen.queryByTestId('devices-stale')).toBeNull())
  })

  it('a device that failed to go stays beside Remove all with why', async () => {
    const transport = fakeTransport([LAPTOP, stale('a', 31), stale('b', 60)])
    transport.revokeDevice.mockImplementationOnce(async () => {
      throw new AcpTransportError('INTERNAL', 'disk full')
    })
    renderGroup(transport)
    const row = await screen.findByTestId('devices-stale')
    fireEvent.click(within(row).getByRole('button', { name: 'Remove all 2' }))
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove all 2' })
    )
    await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledTimes(2))
    await waitFor(() =>
      expect(within(row).getByText('1 devices not seen in 30 days')).toBeInTheDocument()
    )
    expect(within(row).getByRole('alert')).toHaveTextContent(
      'Could not update device trust. Try again.'
    )
    expect(within(row).getByRole('button', { name: 'Remove all 1' })).toBeEnabled()
  })

  it('a device not seen in 30 days that asks to join or to make changes is listed with its request', async () => {
    const oldAsking: DevicePublic = { ...PENDING_PHONE, lastSeen: NOW - 40 * DAY }
    const oldChanges: DevicePublic = { ...CONNECT_VIEWER, lastSeen: NOW - 45 * DAY }
    const transport = fakeTransport([LAPTOP, oldAsking, oldChanges, stale('a', 31)])
    renderGroup(transport)
    const join = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    expect(join).toHaveTextContent('Pixel 8 wants to join.')
    expect(within(join).getByRole('button', { name: 'Deny' })).toBeInTheDocument()
    const changes = screen.getByTestId(`device-request-${CONNECT_VIEWER.id}`)
    expect(within(changes).getByText('Pixel 9 wants to make changes')).toBeInTheDocument()
    const row = screen.getByTestId('devices-stale')
    expect(within(row).getByText('1 devices not seen in 30 days')).toBeInTheDocument()
    fireEvent.click(within(row).getByRole('button', { name: 'Remove all 1' }))
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove all 1' })
    )
    await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledWith('a'))
    expect(transport.revokeDevice).toHaveBeenCalledTimes(1)
  })

  it('devices on an old access link share one row that says what rotating the token does', async () => {
    renderGroup(fakeTransport([LAPTOP, LEGACY]))
    const row = await screen.findByTestId('devices-legacy')
    expect(within(row).getByText('1 devices still use an old access link')).toBeInTheDocument()
    expect(
      within(row).getByText(
        'They can join again until you rotate the server token. Devices you approved stay connected.'
      )
    ).toBeInTheDocument()
    expect(screen.queryByTestId(`device-row-${LEGACY.id}`)).toBeNull()
  })

  it('changes a device between View only and Full control from its access menu', async () => {
    const transport = fakeTransport([LAPTOP, TABLET])
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${TABLET.id}`)
    expect(accessButton(row, 'iPad Air')).toHaveAccessibleName('Access for iPad Air: View only')
    await chooseAccess(row, 'iPad Air', 'Full control')
    await waitFor(() =>
      expect(transport.setDeviceAccess).toHaveBeenCalledWith(TABLET.id, 'full-control')
    )
  })

  it('asks before This device lowers itself to View only', async () => {
    const transport = fakeTransport([LAPTOP, TABLET], LAPTOP.id)
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    await chooseAccess(row, 'MacBook Air', 'View only')
    expect(transport.setDeviceAccess).not.toHaveBeenCalled()
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Change this device to View only?')).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Change this device to View only' }))
    await waitFor(() =>
      expect(transport.setDeviceAccess).toHaveBeenCalledWith(LAPTOP.id, 'view-only')
    )
  })

  it('while devices can only watch, every access menu is off and one line links to the switch', async () => {
    const { props } = renderGroup(fakeTransport([LAPTOP, TABLET]), { hostWrites: false })
    const laptop = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(accessButton(laptop, 'MacBook Air')).toHaveAccessibleName(
      'Access for MacBook Air: View only'
    )
    expect(accessButton(laptop, 'MacBook Air')).toBeDisabled()
    const line = screen.getByTestId('devices-writes-conflict')
    expect(line).toHaveTextContent('All devices are view only while this is off.')
    fireEvent.click(within(line).getByRole('button', { name: 'Change' }))
    expect(props.onFocus).toHaveBeenCalledWith('remote-access-device-writes')
  })

  it('administrator view only: the line names the administrator and offers no Change', async () => {
    renderGroup(fakeTransport([TABLET]), { remotePolicy: 'view-only', hostWrites: true })
    const line = await screen.findByTestId('devices-writes-conflict')
    expect(line).toHaveTextContent('Set to view only by your administrator.')
    expect(within(line).queryByRole('button', { name: 'Change' })).toBeNull()
  })

  it('removes a device only after the confirm, in the spec words', async () => {
    const transport = fakeTransport([TABLET])
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${TABLET.id}`)
    openMenu(within(row).getByRole('button', { name: 'More for iPad Air' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    expect(transport.revokeDevice).not.toHaveBeenCalled()
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Remove iPad Air?')).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledWith(TABLET.id))
  })

  it('warns before This device removes itself', async () => {
    renderGroup(fakeTransport([LAPTOP], LAPTOP.id))
    const row = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    openMenu(within(row).getByRole('button', { name: 'More for MacBook Air' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    expect(
      within(screen.getByRole('alertdialog')).getByText(
        'This is the device you are using. It disconnects now and needs to sign in or pair again from another device.'
      )
    ).toBeInTheDocument()
  })

  it('a device asking to join: Allow, full control approves, then raises it', async () => {
    recordPendingApprovalCode(PENDING_PHONE.id, '482913')
    const transport = fakeTransport([PENDING_PHONE, TABLET])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    expect(req).toHaveTextContent('Pixel 8 wants to join. It should show 482 913.')
    fireEvent.click(within(req).getByRole('button', { name: 'Allow, full control' }))
    await waitFor(() =>
      expect(transport.setDeviceAccess).toHaveBeenCalledWith(PENDING_PHONE.id, 'full-control')
    )
    expect(transport.approveDevice).toHaveBeenCalledWith(PENDING_PHONE.id, '482913', 'view-only')
  })

  it('a device asking to join: View only approves it as view only', async () => {
    recordPendingApprovalCode(PENDING_PHONE.id, '482913')
    const transport = fakeTransport([PENDING_PHONE])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    fireEvent.click(within(req).getByRole('button', { name: 'View only' }))
    await waitFor(() =>
      expect(transport.approveDevice).toHaveBeenCalledWith(PENDING_PHONE.id, '482913', 'view-only')
    )
    expect(transport.setDeviceAccess).not.toHaveBeenCalled()
  })

  it('a device asking to join without a live code takes the typed one; Deny rejects', async () => {
    const transport = fakeTransport([PENDING_PHONE])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    const allowView = within(req).getByRole('button', { name: 'View only' })
    expect(allowView).toBeDisabled()
    fireEvent.change(within(req).getByLabelText('Approval code for Pixel 8'), {
      target: { value: '123456' }
    })
    expect(allowView).toBeEnabled()
    fireEvent.click(within(req).getByRole('button', { name: 'Deny' }))
    await waitFor(() => expect(transport.rejectDevice).toHaveBeenCalledWith(PENDING_PHONE.id))
  })

  it('administrator view only leaves View only as the one way in', async () => {
    recordPendingApprovalCode(PENDING_PHONE.id, '482913')
    renderGroup(fakeTransport([PENDING_PHONE]), { remotePolicy: 'view-only' })
    const req = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    expect(within(req).getByRole('button', { name: 'Allow, full control' })).toBeDisabled()
    expect(within(req).getByRole('button', { name: 'View only' })).toBeEnabled()
  })

  it('shows a Connect device asking to make changes with its code; Approve grants full control (H2)', async () => {
    recordPendingApprovalCode(CONNECT_VIEWER.id, '482913')
    const transport = fakeTransport([TABLET, CONNECT_VIEWER])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${CONNECT_VIEWER.id}`)
    expect(within(req).getByText('Pixel 9 wants to make changes')).toBeInTheDocument()
    expect(req).toHaveTextContent('Check that Pixel 9 shows 482 913.')
    // The device keeps its normal view-only row meanwhile.
    const row = screen.getByTestId(`device-row-${CONNECT_VIEWER.id}`)
    expect(accessButton(row, 'Pixel 9')).toHaveAccessibleName('Access for Pixel 9: View only')
    fireEvent.click(within(req).getByRole('button', { name: 'Approve' }))
    await waitFor(() =>
      expect(transport.approveDevice).toHaveBeenCalledWith(
        CONNECT_VIEWER.id,
        '482913',
        'full-control'
      )
    )
  })

  it('asks for the code shown on the device when this computer missed the change request', async () => {
    const transport = fakeTransport([CONNECT_VIEWER])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${CONNECT_VIEWER.id}`)
    const approve = within(req).getByRole('button', { name: 'Approve' })
    expect(approve).toBeDisabled()
    fireEvent.change(within(req).getByLabelText('Code shown on Pixel 9'), {
      target: { value: '48 29 13' }
    })
    fireEvent.click(approve)
    await waitFor(() =>
      expect(transport.approveDevice).toHaveBeenCalledWith(
        CONNECT_VIEWER.id,
        '482913',
        'full-control'
      )
    )
  })

  it('History lists removed devices only once asked, with Restore and Delete', async () => {
    const transport = fakeTransport([LAPTOP, TABLET, REVOKED])
    renderGroup(transport)
    await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(screen.queryByText('Old Browser')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'History: 1 removed devices' }))
    const row = screen.getByTestId(`removed-device-row-${REVOKED.id}`)
    expect(within(row).getByText('Removed')).toBeInTheDocument()
    expect(
      screen.getByText(
        "They can't connect. Restore one to let it back in as view only, or delete it."
      )
    ).toBeInTheDocument()
    fireEvent.click(within(row).getByRole('button', { name: 'Restore' }))
    await waitFor(() => expect(transport.restoreDevice).toHaveBeenCalledWith(REVOKED.id))
    expect(await screen.findByTestId(`device-row-${REVOKED.id}`)).toBeInTheDocument()
  })

  it('deletes a removed device after confirming, with devices.forget', async () => {
    const transport = fakeTransport([LAPTOP, REVOKED])
    renderGroup(transport)
    fireEvent.click(await screen.findByRole('button', { name: 'History: 1 removed devices' }))
    const row = screen.getByTestId(`removed-device-row-${REVOKED.id}`)
    fireEvent.click(within(row).getByRole('button', { name: 'Delete' }))
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Delete Old Browser?')).toBeInTheDocument()
    expect(transport.forgetDevice).not.toHaveBeenCalled()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(transport.forgetDevice).toHaveBeenCalledWith(REVOKED.id))
  })

  it('a removed old access link, pending or denied device offers Delete but not Restore', async () => {
    const removedLegacy: DevicePublic = { ...LEGACY, revoked: true }
    const denied: DevicePublic = { ...PENDING_PHONE, approval: 'rejected' }
    renderGroup(fakeTransport([LAPTOP, removedLegacy, denied]))
    fireEvent.click(await screen.findByRole('button', { name: 'History: 2 removed devices' }))
    for (const id of [removedLegacy.id, denied.id]) {
      const row = screen.getByTestId(`removed-device-row-${id}`)
      expect(within(row).queryByRole('button', { name: 'Restore' })).toBeNull()
      expect(within(row).getByRole('button', { name: 'Delete' })).toBeInTheDocument()
    }
    expect(
      within(screen.getByTestId(`removed-device-row-${denied.id}`)).getByText('Denied')
    ).toBeInTheDocument()
  })

  it('with only removed devices, shows the History link and no empty state', async () => {
    renderGroup(fakeTransport([REVOKED]))
    expect(
      await screen.findByRole('button', { name: 'History: 1 removed devices' })
    ).toBeInTheDocument()
    expect(screen.queryByText('No devices yet')).toBeNull()
  })

  it('shows the empty state in the spec words', async () => {
    renderGroup(fakeTransport([]))
    expect(await screen.findByText('No devices yet')).toBeInTheDocument()
    expect(
      screen.getByText('Sign in with GitHub on your phone at app.usetroupe.dev. It shows up here.')
    ).toBeInTheDocument()
  })

  it('shows the load error with Try again', async () => {
    const transport = fakeTransport([])
    transport.listDevices
      .mockRejectedValueOnce(new AcpTransportError('closed', 'disconnected'))
      .mockResolvedValueOnce([TABLET])
    renderGroup(transport)
    expect(await screen.findByText('Could not load paired devices.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('iPad Air')).toBeInTheDocument()
  })

  it('refreshes on device.paired', async () => {
    const transport = fakeTransport([])
    renderGroup(transport)
    await screen.findByText('No devices yet')
    transport.listDevices.mockResolvedValue([PENDING_PHONE])
    act(() => transport.emit('device.paired', { device: PENDING_PHONE, approvalCode: '551122' }))
    expect(await screen.findByTestId(`approval-code-${PENDING_PHONE.id}`)).toHaveTextContent(
      '551 122'
    )
  })

  it('refreshes on device.enrolled', async () => {
    const transport = fakeTransport([LAPTOP])
    renderGroup(transport)
    await screen.findByTestId(`device-row-${LAPTOP.id}`)
    const calls = transport.listDevices.mock.calls.length
    act(() =>
      transport.emit('device.enrolled', {
        deviceId: 'dev-new',
        name: 'Pixel 9',
        platform: 'Android',
        access: 'full-control',
        approval: 'approved'
      })
    )
    await waitFor(() => expect(transport.listDevices.mock.calls.length).toBeGreaterThan(calls))
  })

  it('shows Ask before a new device joins first and toggles it', async () => {
    const onChange = vi.fn()
    renderGroup(fakeTransport([LAPTOP]), {
      approval: { value: false, saving: false, error: null, unavailableReason: null, onChange }
    })
    const sw = await screen.findByRole('switch', { name: 'Ask before a new device joins' })
    expect(sw).not.toBeChecked()
    expect(sw).toHaveAccessibleDescription(
      "You pick Full control or View only when you allow it. Signing in with your GitHub isn't enough on its own."
    )
    expect(screen.getAllByRole('switch')).toHaveLength(1)
    fireEvent.click(sw)
    expect(onChange).toHaveBeenCalledWith(true)
  })

  it('hides Ask before a new device joins where the setting is unreachable (desktop app)', async () => {
    renderGroup(fakeTransport([LAPTOP]), { approval: null })
    await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(screen.queryByRole('switch')).toBeNull()
  })

  it('disables Ask while unknown, saving or unavailable, but not under an administrator view-only policy', async () => {
    const row = {
      value: true,
      saving: false,
      error: null,
      unavailableReason: null,
      onChange: vi.fn()
    }
    const name = { name: 'Ask before a new device joins' }
    const { rerender, props } = renderGroup(fakeTransport([LAPTOP]), { approval: row })
    expect(await screen.findByRole('switch', name)).toBeChecked()
    rerender(<DevicesGroup {...props} approval={{ ...row, value: null }} />)
    expect(screen.getByRole('switch', name)).toBeDisabled()
    rerender(<DevicesGroup {...props} approval={{ ...row, saving: true }} />)
    expect(screen.getByRole('switch', name)).toBeDisabled()
    rerender(<DevicesGroup {...props} remotePolicy="view-only" approval={row} />)
    expect(screen.getByRole('switch', name)).toBeEnabled()
    rerender(<DevicesGroup {...props} approval={{ ...row, unavailableReason: HOST_ONLY }} />)
    expect(screen.getByRole('switch', name)).toBeDisabled()
    expect(screen.getByText(HOST_ONLY)).toBeInTheDocument()
  })

  it('shows a failed Ask change as an alert', async () => {
    renderGroup(fakeTransport([LAPTOP]), {
      approval: {
        value: false,
        saving: false,
        error: 'refused',
        unavailableReason: null,
        onChange: vi.fn()
      }
    })
    expect(await screen.findByRole('alert')).toHaveTextContent('refused')
  })

  it('administrator off: the whole section is one notice', () => {
    renderGroup(fakeTransport([TABLET]), { remotePolicy: 'off' })
    expect(screen.getByText('Your administrator turned off remote access.')).toBeInTheDocument()
    expect(screen.queryByRole('switch')).toBeNull()
  })

  it('fails closed while the policy is unresolved: no list call', () => {
    const transport = fakeTransport([TABLET])
    renderGroup(transport, { remotePolicy: 'unresolved' })
    expect(transport.listDevices).not.toHaveBeenCalled()
  })
})

describe('deviceMetaLine', () => {
  it('says how each device joined', () => {
    expect(deviceMetaLine(LAPTOP, 'ana-dev')).toMatch(/^macOS · Signed in as @ana-dev · Last seen /)
    expect(deviceMetaLine(TABLET, 'ana-dev')).toMatch(/^iPadOS · Paired with a code · Last seen /)
    expect(deviceMetaLine(LEGACY, 'ana-dev')).toMatch(/^iPadOS · Old access link · View only · /)
    // A legacy token keeps full control when it had it; the row says so.
    expect(deviceMetaLine({ ...LEGACY, access: 'full-control' }, 'ana-dev')).toMatch(
      /^iPadOS · Old access link · Make changes · /
    )
  })
})
