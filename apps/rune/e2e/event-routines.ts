/**
 * Gives a crew member the fake app and two event routines on it: one whose checks work, and one
 * whose tool answers no list, so its first check fails. The app has no way to make an event
 * routine yet, so this asks the host directly.
 *
 *   E2E_PORT=8288 bun apps/rune/e2e/event-routines.ts <member-id>
 *
 * Prints the two routines' ids as JSON: `{"counting": "...", "failing": "..."}`.
 */

import { fileURLToPath } from 'node:url'
import { Ws } from './server-ws'

const APP = { id: 'fake-shop', name: 'Fake shop' }
const REGISTRY = 'shared/lww/acp/mcp-servers'

type Member = { id: string; mcpServers?: string[] }

const memberId = process.argv[2]
if (!memberId) throw new Error('usage: event-routines.ts <member-id>')

const ws = await Ws.open(Number(process.env.E2E_PORT ?? 8288))
try {
  const current = await ws.request<{ revision?: number }>('store_read', { key: REGISTRY })
  const command = { command: 'bun', args: [fileURLToPath(new URL('fake-app.ts', import.meta.url))] }
  await ws.request('store_write', {
    key: REGISTRY,
    value: { _version: 1, data: [{ ...APP, ...command, env: [], enabled: true }] },
    baseRevision: current.revision ?? 0
  })
  const { members } = await ws.request<{ members: Member[] }>('crew_list', {})
  const member = members.find((m) => m.id === memberId)
  if (!member) throw new Error(`no member ${memberId}`)
  await ws.request('crew_member_upsert', { member: { ...member, mcpServers: [APP.id] } })

  const save = async (name: string, tool: string) => {
    const { routine } = await ws.command<{ routine: { id: string } }>('crew_routine_save', {
      memberId,
      name,
      message: 'Tell me what the customer wants.',
      when: {
        kind: 'app_items',
        server_id: APP.id,
        tool,
        arguments: [],
        items: '{{result.messages}}',
        key: '{{item.id}}',
        every_ms: 300_000
      },
      enabled: true
    })
    return routine.id
  }
  const counting = await save('When a customer writes', 'list_messages')
  const failing = await save('When an order comes in', 'list_nothing')
  console.log(JSON.stringify({ counting, failing }))
} finally {
  ws.close()
}
