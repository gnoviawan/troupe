/**
 * Troupe MCP facade tests. One in-memory fake host answers both transports:
 * the desktop path through `invoke`, the web path through `fetch`. The same
 * operation sequence must produce the same results either way.
 */

import type { IpcResult } from '@shared/types/ipc.types'
import type { TroupeMcpSettingsChange, TroupeMcpStatus } from '@shared/types/troupe-mcp.types'
import { afterEach, describe, expect, it, vi } from 'vitest'

const { mockFetch, mockIsTauriContext, mockInvoke, mockLog } = vi.hoisted(() => ({
  mockFetch: vi.fn(),
  mockIsTauriContext: vi.fn(),
  mockInvoke: vi.fn(),
  mockLog: vi.fn(() => Promise.resolve())
}))

vi.mock('../tauri-runtime', () => ({ isTauriContext: mockIsTauriContext }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mockInvoke }))
vi.mock('../log-api', () => ({ logFrontendError: mockLog }))

import { troupeMcpApi } from '../troupe-mcp-api'

class FakeHost {
  status: TroupeMcpStatus = {
    enabled: false,
    allowApprovals: false,
    port: 47821,
    path: '/mcp',
    local: {
      port: null,
      fellBack: false,
      error: null,
      helperCommand: '/home/u/.troupe/bin/troupe mcp'
    },
    clients: [
      {
        id: 'client-1',
        name: 'claude-code',
        version: '2.4.1',
        transport: 'local',
        address: null,
        firstSeenMs: 1,
        lastSeenMs: 2,
        active: true,
        toolCalls: 3,
        lastTool: 'list_threads'
      }
    ],
    activity: [],
    canChange: true,
    sameComputer: true,
    notSaved: null
  }

  dispatch(op: string, args: Record<string, unknown>): IpcResult<TroupeMcpStatus> {
    if (op === 'status') return { success: true, data: structuredClone(this.status) }
    if (op === 'update') {
      const change = args as TroupeMcpSettingsChange
      if (change.port !== undefined && (change.port < 1024 || change.port > 65526)) {
        return { success: false, error: 'Port can not be used.', code: 'INVALID_PORT' }
      }
      Object.assign(this.status, change)
      if (this.status.local) {
        this.status.local.port = this.status.enabled ? this.status.port : null
      }
      return { success: true, data: structuredClone(this.status) }
    }
    if (op === 'forget') {
      this.status.clients = this.status.clients.filter((client) => client.id !== args.clientId)
      return { success: true, data: structuredClone(this.status) }
    }
    throw new Error(`unknown op ${op}`)
  }
}

const DESKTOP: Record<string, string> = {
  troupe_mcp_get_status: 'status',
  troupe_mcp_update_settings: 'update',
  troupe_mcp_forget_client: 'forget'
}

function wire(host: FakeHost): void {
  mockInvoke.mockImplementation(async (command: string, args: Record<string, unknown> = {}) =>
    host.dispatch(
      DESKTOP[command],
      command === 'troupe_mcp_update_settings' ? (args.change as Record<string, unknown>) : args
    )
  )
  mockFetch.mockImplementation(async (url: string, init?: RequestInit) => {
    const path = url.replace(/^https?:\/\/[^/]+/, '')
    const body = init?.body ? JSON.parse(String(init.body)) : {}
    const op =
      init?.method === 'POST'
        ? path === '/host/troupe-mcp/settings'
          ? 'update'
          : path === '/host/troupe-mcp/clients/forget'
            ? 'forget'
            : 'unknown'
        : path === '/host/troupe-mcp'
          ? 'status'
          : 'unknown'
    const reply = host.dispatch(op, body)
    return {
      ok: true,
      status: 200,
      statusText: 'OK',
      json: () => Promise.resolve(reply)
    } as Response
  })
  vi.stubGlobal('fetch', mockFetch)
}

async function run(): Promise<unknown[]> {
  const results: unknown[] = []
  results.push(await troupeMcpApi.getStatus())
  results.push(await troupeMcpApi.updateSettings({ enabled: true }))
  results.push(await troupeMcpApi.updateSettings({ port: 80 }))
  results.push(await troupeMcpApi.updateSettings({ allowApprovals: true, port: 50000 }))
  results.push(await troupeMcpApi.forgetClient('client-1'))
  return results
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

describe('troupe MCP facade', () => {
  it('returns the same results on desktop and web', async () => {
    mockIsTauriContext.mockReturnValue(true)
    wire(new FakeHost())
    const desktop = await run()
    expect(mockFetch).not.toHaveBeenCalled()

    mockIsTauriContext.mockReturnValue(false)
    mockInvoke.mockReset()
    wire(new FakeHost())
    const web = await run()
    expect(mockInvoke).not.toHaveBeenCalled()

    expect(web).toEqual(desktop)
    const last = desktop[4] as IpcResult<TroupeMcpStatus>
    expect(last.success && last.data.clients).toEqual([])
    const on = desktop[3] as IpcResult<TroupeMcpStatus>
    expect(on.success && on.data.local?.port).toBe(50000)
  })

  it('logs a refused change without its values', async () => {
    mockIsTauriContext.mockReturnValue(true)
    wire(new FakeHost())
    const refused = await troupeMcpApi.updateSettings({ port: 80 })
    expect(refused).toMatchObject({ success: false, code: 'INVALID_PORT' })
    expect(mockLog).toHaveBeenCalledWith(
      expect.objectContaining({ message: 'change settings (port) failed: code=INVALID_PORT' })
    )
  })
})
