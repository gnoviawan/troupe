import { describe, expect, it } from 'vitest'
import type { StoredMcpServer } from '@/lib/acp-mcp-persistence'
import { iconQuery, normalizeServerName, serverInfoOf, uriForServer } from './mcp-server-icons'

const linear: StoredMcpServer = {
  id: 'lin',
  type: 'http',
  name: 'Linear',
  url: 'https://mcp.linear.app/mcp',
  headers: [{ name: 'Authorization', value: 'Bearer secret' }],
  catalog: {
    source: 'mcp-registry',
    name: 'io.linear/mcp',
    version: '1',
    kind: 'remote',
    index: 0,
    repositoryId: null,
    launchDigest: 'abc'
  }
}

describe('mcp server icon requests', () => {
  it('normalizes names the way agents mangle them', () => {
    expect(normalizeServerName('Wonder')).toBe('wonder')
    expect(normalizeServerName('HeliPod Local')).toBe('helipod_local')
  })

  it('sends no headers or env, and echoes server info', () => {
    const info = serverInfoOf({ websiteUrl: 'https://linear.app', title: 'Linear' })
    const query = iconQuery(linear, info ?? undefined)
    const text = JSON.stringify(query)
    expect(text).not.toContain('secret')
    expect(text).not.toContain('Authorization')
    expect(text).not.toContain('headers')
    expect(query).toMatchObject({
      id: 'lin',
      type: 'http',
      url: 'https://mcp.linear.app/mcp',
      catalogName: 'io.linear/mcp',
      serverInfo: { websiteUrl: 'https://linear.app' }
    })
  })

  it('matches one server and gives two that normalize the same no icon', () => {
    const icons = { w: 'data:image/png;base64,QQ', h: null }
    const servers = [
      { id: 'w', name: 'Wonder' },
      { id: 'h', name: 'Helipod' }
    ]
    expect(uriForServer(servers, icons, 'wonder')).toBe('data:image/png;base64,QQ')
    expect(uriForServer(servers, icons, 'Helipod')).toBeUndefined()
    expect(
      uriForServer(
        [
          { id: 'a', name: 'Heli Pod' },
          { id: 'b', name: 'heli_pod' }
        ],
        { a: 'data:image/png;base64,QQ', b: 'data:image/png;base64,Qg' },
        'heli_pod'
      )
    ).toBeUndefined()
  })
})
