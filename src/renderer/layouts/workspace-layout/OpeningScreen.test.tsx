import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  _resetWebAuthGateForTesting,
  flagDeviceWaiting,
  satisfyWebAuthWithConnect
} from '@/lib/web-auth-gate'
import { useShownConnectionStore } from '@/stores/connection-status-store'
import { OpeningScreen } from './OpeningScreen'

const mocks = vi.hoisted(() => ({
  switchHost: vi.fn(),
  getHost: vi.fn(async () => ({ id: 'host-1', displayName: 'contabo' })),
  loadOfflineHostChats: vi.fn(async () => [] as unknown[])
}))

vi.mock('@/lib/host-context', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host-context')>()),
  switchHost: mocks.switchHost
}))
vi.mock('@/lib/saved-hosts', () => ({
  savedHostsStore: () => ({ getHost: mocks.getHost })
}))
vi.mock('@/lib/host-management', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host-management')>()),
  loadOfflineHostChats: mocks.loadOfflineHostChats
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const REACHED = 'Reached contabo through your Troupe account'
const ALLOWED = 'This device is allowed'
const LOADING = 'Loading projects and chats'

function stepState(label: string): string | undefined {
  return screen.getByText(label).closest('li')?.dataset.state
}

beforeEach(() => {
  vi.clearAllMocks()
  _resetWebAuthGateForTesting()
  // A browser signed in to Troupe Connect opens the gate at once.
  satisfyWebAuthWithConnect()
  useShownConnectionStore.setState({ controlChannel: 'connecting' })
})

afterEach(() => {
  _resetWebAuthGateForTesting()
  vi.restoreAllMocks()
})

describe('Opening a computer from Your computers', () => {
  it('names the computer and waits to reach it', async () => {
    render(<OpeningScreen hostId="host-1" />)

    expect(await screen.findByRole('heading', { name: 'Opening contabo' })).toBeTruthy()
    expect(stepState(REACHED)).toBe('active')
    expect(stepState(ALLOWED)).toBe('todo')
    expect(stepState(LOADING)).toBe('todo')
    expect(screen.getByText(REACHED).closest('li')).toHaveAttribute('aria-current', 'step')
  })

  it('once the computer lets this device in, the projects and chats load', async () => {
    render(<OpeningScreen hostId="host-1" />)
    await screen.findByRole('heading', { name: 'Opening contabo' })

    act(() => useShownConnectionStore.setState({ controlChannel: 'connected' }))
    expect(stepState(REACHED)).toBe('done')
    expect(stepState(ALLOWED)).toBe('done')
    expect(stepState(LOADING)).toBe('active')
  })

  it('a device the computer has not allowed yet sees the code to check there', async () => {
    // The approval box on the computer names this device as it enrolled.
    vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36'
    )
    render(<OpeningScreen hostId="host-1" />)
    await screen.findByRole('heading', { name: 'Opening contabo' })

    act(() => flagDeviceWaiting('482193'))
    expect(screen.getByRole('heading', { name: 'contabo needs to allow this device' })).toBeTruthy()
    expect(
      screen.getByText(
        'On contabo, a box asks to allow Chrome on Windows. Check it shows this code, then choose Allow.'
      )
    ).toBeTruthy()
    expect(screen.getByTestId('opening-approval-code').textContent).toBe('482193')
    expect(screen.getByRole('status').textContent).toBe('Waiting for contabo…')
    expect(screen.queryByText(REACHED)).toBeNull()
  })

  it('shows the chats this browser already has while the computer loads', async () => {
    mocks.loadOfflineHostChats.mockResolvedValueOnce([
      {
        chatId: 'a',
        title: 'Sync dev and deploy',
        updatedAt: Date.now() - 3 * 3_600_000,
        messageCount: 2,
        preview: '',
        messages: []
      },
      {
        chatId: 'b',
        title: 'Relay connection test',
        updatedAt: Date.now() - 60_000 * 5,
        messageCount: 1,
        preview: '',
        messages: []
      }
    ])
    render(<OpeningScreen hostId="host-1" />)

    const list = await screen.findByTestId('opening-cached-chats')
    const titles = within(list)
      .getAllByRole('listitem')
      .map((item) => item.firstChild?.textContent)
    expect(titles).toEqual(['Relay connection test', 'Sync dev and deploy'])
    expect(within(list).getByText('3h')).toBeTruthy()
  })

  it('Back to your computers leaves the computer for the list', async () => {
    render(<OpeningScreen hostId="host-1" />)

    fireEvent.click(await screen.findByRole('button', { name: 'Back to your computers' }))
    expect(mocks.switchHost).toHaveBeenCalledWith('local')
  })

  it('names the computer by its id when no record has its name', async () => {
    mocks.getHost.mockResolvedValueOnce(null as never)
    render(<OpeningScreen hostId="host-1" />)

    expect(await screen.findByRole('heading', { name: 'Opening host-1' })).toBeTruthy()
  })
})
