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

const NOW = 1_700_000_600_000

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
    writesSaving: false,
    writesError: null,
    onWritesChange: vi.fn(),
    approval: null,
    login: 'ana-dev',
    onAddDevice: vi.fn(),
    transport,
    ...overrides
  }
  const view = render(<DevicesGroup {...props} />)
  return { ...view, props }
}

const accessGroup = (row: HTMLElement, name: string): HTMLElement =>
  within(row).getByRole('radiogroup', { name: `Access for ${name}` })

describe('Remote access > Devices', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    _resetDeviceTrustStoreForTesting()
  })
  afterEach(() => _resetDeviceTrustStoreForTesting())

  it('puts "Let my devices make changes" first and calls the host switch', async () => {
    const { props } = renderGroup(fakeTransport([LAPTOP]), { hostWrites: false })
    const sw = await screen.findByRole('switch', { name: 'Let my devices make changes' })
    expect(sw).not.toBeChecked()
    expect(screen.getByText('All devices are view only while this is off.')).toBeInTheDocument()
    fireEvent.click(sw)
    expect(props.onWritesChange).toHaveBeenCalledWith(true)
  })

  it('disables every per-device control while the host switch is off, with one caption', async () => {
    renderGroup(fakeTransport([LAPTOP, TABLET]), { hostWrites: false })
    const row = await screen.findByTestId(`device-row-${TABLET.id}`)
    const radios = within(accessGroup(row, 'iPad Air')).getAllByRole('radio')
    for (const radio of radios) expect(radio).toBeDisabled()
    expect(screen.getAllByText('All devices are view only while this is off.')).toHaveLength(1)
  })

  it('changes a device between View only and Make changes with devices.set_access', async () => {
    const transport = fakeTransport([LAPTOP, TABLET])
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${TABLET.id}`)
    const group = accessGroup(row, 'iPad Air')
    expect(within(group).getByRole('radio', { name: 'View only' })).toHaveAttribute(
      'aria-checked',
      'true'
    )
    fireEvent.click(within(group).getByRole('radio', { name: 'Make changes' }))
    await waitFor(() =>
      expect(transport.setDeviceAccess).toHaveBeenCalledWith(TABLET.id, 'full-control')
    )
  })

  it('asks before This device lowers itself to View only', async () => {
    const transport = fakeTransport([LAPTOP, TABLET], LAPTOP.id)
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(within(row).getByText('This device')).toBeInTheDocument()
    fireEvent.click(
      within(accessGroup(row, 'MacBook Air')).getByRole('radio', { name: 'View only' })
    )
    expect(transport.setDeviceAccess).not.toHaveBeenCalled()
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Change this device to View only?')).toBeInTheDocument()
    expect(
      within(dialog).getByText(
        "You'll lose full control here, including managing devices. Only another device that can make changes can undo this."
      )
    ).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Change this device to View only' }))
    await waitFor(() =>
      expect(transport.setDeviceAccess).toHaveBeenCalledWith(LAPTOP.id, 'view-only')
    )
  })

  it('shows a legacy device with "Pair again" instead of a disabled control', async () => {
    const { props } = renderGroup(fakeTransport([LEGACY]))
    const row = await screen.findByTestId(`device-row-${LEGACY.id}`)
    expect(within(row).getByText(/iPadOS · Old access link · View only · Last seen/)).toBeVisible()
    expect(within(row).queryByRole('radiogroup')).toBeNull()
    fireEvent.click(within(row).getByRole('button', { name: 'Pair again' }))
    expect(props.onAddDevice).toHaveBeenCalled()
  })

  it('warns that a legacy device can join again until the server token is rotated', async () => {
    renderGroup(fakeTransport([LEGACY]))
    const row = await screen.findByTestId(`device-row-${LEGACY.id}`)
    expect(
      within(row).getByText(
        'Uses the server token. Rotate it to stop this device from joining again.'
      )
    ).toBeInTheDocument()
    fireEvent.pointerDown(within(row).getByRole('button', { name: 'More for Kitchen iPad' }), {
      button: 0,
      ctrlKey: false
    })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    const dialog = screen.getByRole('alertdialog')
    expect(
      within(dialog).getByText(
        'It uses the server token, so it can join again until you rotate that token.'
      )
    ).toBeInTheDocument()
  })

  it('removes a device only after the confirm, in the spec words', async () => {
    const transport = fakeTransport([TABLET])
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${TABLET.id}`)
    fireEvent.pointerDown(within(row).getByRole('button', { name: 'More for iPad Air' }), {
      button: 0,
      ctrlKey: false
    })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    expect(transport.revokeDevice).not.toHaveBeenCalled()
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Remove iPad Air?')).toBeInTheDocument()
    expect(within(dialog).getByText('It will need to sign in or pair again.')).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledWith(TABLET.id))
  })

  it('shows an approval request with its code, and approves or denies it', async () => {
    recordPendingApprovalCode(PENDING_PHONE.id, '482913')
    const transport = fakeTransport([PENDING_PHONE, TABLET])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    expect(within(req).getByText('Pixel 8 wants to make changes')).toBeInTheDocument()
    expect(within(req).getByTestId(`approval-code-${PENDING_PHONE.id}`)).toHaveTextContent(
      '482 913'
    )
    fireEvent.click(within(req).getByRole('button', { name: 'Approve' }))
    await waitFor(() =>
      expect(transport.approveDevice).toHaveBeenCalledWith(
        PENDING_PHONE.id,
        '482913',
        'full-control'
      )
    )
  })

  it('accepts a typed code when no live code arrived, and Deny rejects', async () => {
    const transport = fakeTransport([PENDING_PHONE])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${PENDING_PHONE.id}`)
    const approve = within(req).getByRole('button', { name: 'Approve' })
    expect(approve).toBeDisabled()
    fireEvent.change(within(req).getByLabelText('Approval code for Pixel 8'), {
      target: { value: '123456' }
    })
    expect(approve).toBeEnabled()
    fireEvent.click(within(req).getByRole('button', { name: 'Deny' }))
    await waitFor(() => expect(transport.rejectDevice).toHaveBeenCalledWith(PENDING_PHONE.id))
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
    expect(
      within(accessGroup(row, 'Pixel 9')).getByRole('radio', { name: 'View only' })
    ).toBeChecked()
    fireEvent.click(within(req).getByRole('button', { name: 'Approve' }))
    await waitFor(() =>
      expect(transport.approveDevice).toHaveBeenCalledWith(
        CONNECT_VIEWER.id,
        '482913',
        'full-control'
      )
    )
  })

  it('asks for the code shown on the device when this computer missed the request', async () => {
    const transport = fakeTransport([CONNECT_VIEWER])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${CONNECT_VIEWER.id}`)
    const approve = within(req).getByRole('button', { name: 'Approve' })
    expect(approve).toBeDisabled()
    fireEvent.change(within(req).getByLabelText('Code shown on Pixel 9'), {
      target: { value: '48 29 13' }
    })
    expect(approve).toBeEnabled()
    fireEvent.click(approve)
    await waitFor(() =>
      expect(transport.approveDevice).toHaveBeenCalledWith(
        CONNECT_VIEWER.id,
        '482913',
        'full-control'
      )
    )
  })

  it('Deny declines a request to make changes through devices.reject', async () => {
    recordPendingApprovalCode(CONNECT_VIEWER.id, '482913')
    const transport = fakeTransport([CONNECT_VIEWER])
    renderGroup(transport)
    const req = await screen.findByTestId(`device-request-${CONNECT_VIEWER.id}`)
    fireEvent.click(within(req).getByRole('button', { name: 'Deny' }))
    await waitFor(() => expect(transport.rejectDevice).toHaveBeenCalledWith(CONNECT_VIEWER.id))
    expect(transport.approveDevice).not.toHaveBeenCalled()
  })

  it('shows no request row for a view-only device that is not asking', async () => {
    renderGroup(fakeTransport([TABLET]))
    await screen.findByTestId(`device-row-${TABLET.id}`)
    expect(screen.queryByTestId(`device-request-${TABLET.id}`)).toBeNull()
  })

  it('warns before This device removes itself', async () => {
    const transport = fakeTransport([LAPTOP], LAPTOP.id)
    renderGroup(transport)
    const row = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    fireEvent.pointerDown(within(row).getByRole('button', { name: 'More for MacBook Air' }), {
      button: 0,
      ctrlKey: false
    })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    const dialog = screen.getByRole('alertdialog')
    expect(
      within(dialog).getByText(
        'This is the device you are using. It disconnects now and needs to sign in or pair again from another device.'
      )
    ).toBeInTheDocument()
  })

  it('lists removed devices apart, collapsed, and counts only active ones in the meta', async () => {
    renderGroup(fakeTransport([LAPTOP, TABLET, REVOKED]))
    await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(screen.getByText('2')).toBeInTheDocument()
    expect(screen.queryByText('Old Browser')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Removed devices (1)' }))
    const row = screen.getByTestId(`removed-device-row-${REVOKED.id}`)
    expect(within(row).getByText('Old Browser')).toBeInTheDocument()
    expect(within(row).getByText('Removed')).toBeInTheDocument()
    expect(
      screen.getByText(
        "They can't connect. Restore one to let it back in as view only, or delete it."
      )
    ).toBeInTheDocument()
  })

  it('restores a removed device with devices.restore; it comes back as an active row', async () => {
    const transport = fakeTransport([LAPTOP, REVOKED])
    renderGroup(transport)
    fireEvent.click(await screen.findByRole('button', { name: 'Removed devices (1)' }))
    const row = screen.getByTestId(`removed-device-row-${REVOKED.id}`)
    fireEvent.click(within(row).getByRole('button', { name: 'Restore' }))
    await waitFor(() => expect(transport.restoreDevice).toHaveBeenCalledWith(REVOKED.id))
    expect(await screen.findByTestId(`device-row-${REVOKED.id}`)).toBeInTheDocument()
    expect(screen.queryByTestId('removed-devices')).toBeNull()
  })

  it('deletes a removed device after confirming, with devices.forget', async () => {
    const transport = fakeTransport([LAPTOP, REVOKED])
    renderGroup(transport)
    fireEvent.click(await screen.findByRole('button', { name: 'Removed devices (1)' }))
    const row = screen.getByTestId(`removed-device-row-${REVOKED.id}`)
    fireEvent.click(within(row).getByRole('button', { name: 'Delete' }))
    const dialog = screen.getByRole('alertdialog')
    expect(within(dialog).getByText('Delete Old Browser?')).toBeInTheDocument()
    expect(
      within(dialog).getByText(
        'It disappears from this list and stays blocked. To let it back in, pair it again with a new code.'
      )
    ).toBeInTheDocument()
    expect(transport.forgetDevice).not.toHaveBeenCalled()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(transport.forgetDevice).toHaveBeenCalledWith(REVOKED.id))
    await waitFor(() => expect(screen.queryByTestId('removed-devices')).toBeNull())
  })

  it('an old access link that was removed offers Delete but not Restore', async () => {
    const removedLegacy: DevicePublic = { ...LEGACY, revoked: true }
    renderGroup(fakeTransport([LAPTOP, removedLegacy]))
    fireEvent.click(await screen.findByRole('button', { name: 'Removed devices (1)' }))
    const row = screen.getByTestId(`removed-device-row-${removedLegacy.id}`)
    expect(within(row).queryByRole('button', { name: 'Restore' })).toBeNull()
    expect(within(row).getByRole('button', { name: 'Delete' })).toBeInTheDocument()
  })

  it('a removed device that was still pending or denied offers Delete but not Restore', async () => {
    const removedPending: DevicePublic = { ...PENDING_PHONE, id: 'removed-pending', revoked: true }
    const removedDenied: DevicePublic = {
      ...PENDING_PHONE,
      id: 'removed-denied',
      approval: 'rejected',
      revoked: true
    }
    renderGroup(fakeTransport([LAPTOP, removedPending, removedDenied]))
    fireEvent.click(await screen.findByRole('button', { name: 'Removed devices (2)' }))
    for (const id of [removedPending.id, removedDenied.id]) {
      const row = screen.getByTestId(`removed-device-row-${id}`)
      expect(within(row).queryByRole('button', { name: 'Restore' })).toBeNull()
      expect(within(row).getByRole('button', { name: 'Delete' })).toBeInTheDocument()
    }
  })

  it('with only removed devices, shows the removed card and no empty state', async () => {
    renderGroup(fakeTransport([REVOKED]))
    expect(await screen.findByRole('button', { name: 'Removed devices (1)' })).toBeInTheDocument()
    expect(screen.queryByText('No devices yet')).toBeNull()
  })

  it('a denied device is listed with Denied and Delete only', async () => {
    const denied: DevicePublic = { ...PENDING_PHONE, approval: 'rejected' }
    renderGroup(fakeTransport([LAPTOP, denied]))
    fireEvent.click(await screen.findByRole('button', { name: 'Removed devices (1)' }))
    const row = screen.getByTestId(`removed-device-row-${denied.id}`)
    expect(within(row).getByText('Denied')).toBeInTheDocument()
    expect(within(row).queryByRole('button', { name: 'Restore' })).toBeNull()
  })

  it('rows never show Make changes while the host does not allow changes', async () => {
    renderGroup(fakeTransport([LAPTOP]), { hostWrites: false })
    const row = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    const group = accessGroup(row, 'MacBook Air')
    expect(within(group).getByRole('radio', { name: 'View only' })).toHaveAttribute(
      'aria-checked',
      'true'
    )
    expect(within(group).getByRole('radio', { name: 'Make changes' })).toHaveAttribute(
      'aria-checked',
      'false'
    )
  })

  it('while the policy is unresolved, the switch is off even if the host allows changes', async () => {
    renderGroup(fakeTransport([LAPTOP]), { remotePolicy: 'unresolved', hostWrites: true })
    const sw = await screen.findByRole('switch', { name: 'Let my devices make changes' })
    expect(sw).not.toBeChecked()
    expect(sw).toBeDisabled()
  })

  it('with the host allowing changes, the switch is on and a full-control row shows Make changes', async () => {
    renderGroup(fakeTransport([LAPTOP]), { hostWrites: true })
    const sw = await screen.findByRole('switch', { name: 'Let my devices make changes' })
    expect(sw).toBeChecked()
    const row = await screen.findByTestId(`device-row-${LAPTOP.id}`)
    expect(
      within(accessGroup(row, 'MacBook Air')).getByRole('radio', { name: 'Make changes' })
    ).toHaveAttribute('aria-checked', 'true')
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

  it('administrator view only: switch off and disabled with the admin caption; Make changes disabled', async () => {
    renderGroup(fakeTransport([TABLET]), { remotePolicy: 'view-only', hostWrites: true })
    const sw = await screen.findByRole('switch', { name: 'Let my devices make changes' })
    expect(sw).toBeDisabled()
    expect(sw).not.toBeChecked()
    expect(screen.getByText('Set to view only by your administrator.')).toBeInTheDocument()
    const row = await screen.findByTestId(`device-row-${TABLET.id}`)
    expect(
      within(accessGroup(row, 'iPad Air')).getByRole('radio', { name: 'Make changes' })
    ).toBeDisabled()
  })

  it('a browser without host proof sees the switch disabled with the reason (#2842)', async () => {
    renderGroup(fakeTransport([TABLET]), {
      writesUnavailable:
        'Change this from Troupe on the host computer. Only Troupe running there can change it.'
    })
    expect(
      await screen.findByRole('switch', { name: 'Let my devices make changes' })
    ).toBeDisabled()
    expect(
      screen.getByText(
        'Change this from Troupe on the host computer. Only Troupe running there can change it.'
      )
    ).toBeInTheDocument()
  })

  it('shows Require approval for new devices under the writes switch and toggles it', async () => {
    const onChange = vi.fn()
    renderGroup(fakeTransport([LAPTOP]), {
      approval: { value: false, saving: false, error: null, unavailableReason: null, onChange }
    })
    const sw = await screen.findByRole('switch', { name: 'Require approval for new devices' })
    expect(sw).not.toBeChecked()
    expect(sw).toBeEnabled()
    expect(sw).toHaveAccessibleDescription(
      'Off: any device signed in to your Troupe Connect account gets full access. On: new devices wait until you approve them here or with troupe-server devices approve --code.'
    )
    const switches = screen.getAllByRole('switch').map((s) => s.getAttribute('id'))
    expect(switches).toEqual([
      'remote-access-device-writes-switch',
      'remote-access-device-approval-switch'
    ])
    fireEvent.click(sw)
    expect(onChange).toHaveBeenCalledWith(true)
  })

  it('hides the approval row where the setting is unreachable (desktop app)', async () => {
    renderGroup(fakeTransport([LAPTOP]), { approval: null })
    await screen.findByRole('switch', { name: 'Let my devices make changes' })
    expect(screen.queryByRole('switch', { name: 'Require approval for new devices' })).toBeNull()
  })

  it('disables the approval switch while unknown, saving or unavailable, but not under an administrator view-only policy', async () => {
    const row = {
      value: true,
      saving: false,
      error: null,
      unavailableReason: null,
      onChange: vi.fn()
    }
    const name = { name: 'Require approval for new devices' }
    const { rerender, props } = renderGroup(fakeTransport([LAPTOP]), { approval: row })
    expect(await screen.findByRole('switch', name)).toBeChecked()
    rerender(<DevicesGroup {...props} approval={{ ...row, value: null }} />)
    expect(screen.getByRole('switch', name)).toBeDisabled()
    rerender(<DevicesGroup {...props} approval={{ ...row, saving: true }} />)
    expect(screen.getByRole('switch', name)).toBeDisabled()
    rerender(<DevicesGroup {...props} remotePolicy="view-only" approval={row} />)
    expect(screen.getByRole('switch', name)).toBeEnabled()
    const reason =
      'Change this from Troupe on the host computer. Only Troupe running there can change it.'
    rerender(<DevicesGroup {...props} approval={{ ...row, unavailableReason: reason }} />)
    expect(screen.getByRole('switch', name)).toBeDisabled()
    expect(screen.getByText(reason)).toBeInTheDocument()
  })

  it('shows a failed approval change as an alert', async () => {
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

  it('administrator off: the whole section is one notice', () => {
    renderGroup(fakeTransport([TABLET]), { remotePolicy: 'off' })
    expect(screen.getByText('Your administrator turned off remote access.')).toBeInTheDocument()
    expect(screen.queryByRole('switch')).toBeNull()
  })

  it('fails closed while the policy is unresolved: no list call, Add a device disabled', () => {
    const transport = fakeTransport([TABLET])
    renderGroup(transport, { remotePolicy: 'unresolved' })
    expect(transport.listDevices).not.toHaveBeenCalled()
    expect(screen.getByRole('button', { name: 'Add a device' })).toBeDisabled()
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
