/**
 * A stdio MCP server that stands in for one of a member's apps. `list_messages` answers a list, so
 * an event routine can check it; `list_nothing` answers no list, so its checks fail.
 * `search_orders` answers the orders in the file its first argument names, one JSON object a line,
 * and notes every call in `<file>.calls`, so a test can add one and see when it was looked for. All
 * only read, which the host requires of a routine's check.
 */

import { appendFileSync, existsSync, readFileSync } from 'node:fs'
import { createInterface } from 'node:readline'

const ORDERS = process.argv[2]
const READS = { readOnlyHint: true }
const NO_INPUT = { type: 'object', properties: {} }
const TOOLS = [
  {
    name: 'list_messages',
    description: 'The newest messages.',
    inputSchema: NO_INPUT,
    annotations: READS
  },
  {
    name: 'list_nothing',
    description: 'No list at all.',
    inputSchema: NO_INPUT,
    annotations: READS
  },
  {
    name: 'search_orders',
    description: 'Orders with a status, newest first.',
    inputSchema: {
      type: 'object',
      properties: {
        limit: { type: 'integer', description: 'The most orders to answer with.' },
        status: { enum: ['open', 'closed'], description: 'Which orders to look for.' }
      },
      required: ['status']
    },
    annotations: READS
  }
]
const ANSWERS: Record<string, object> = {
  list_messages: { messages: [{ id: 'm1', from: 'Sari', text: 'Is the Gayo back in stock?' }] },
  list_nothing: { note: 'nothing here' }
}

type Order = { id: string; title: string; status: string; created_at: string }
type Asked = { status?: string; limit?: number }
type Request = {
  id?: number | string
  method?: string
  params?: { name?: string; arguments?: Asked }
}

function searchOrders({ status, limit }: Asked): object {
  if (!ORDERS) return { orders: [] }
  appendFileSync(`${ORDERS}.calls`, `${JSON.stringify({ status, limit })}\n`)
  const lines = existsSync(ORDERS) ? readFileSync(ORDERS, 'utf8').split('\n').filter(Boolean) : []
  const orders = lines.map((line) => JSON.parse(line) as Order).filter((o) => o.status === status)
  return { orders: orders.reverse().slice(0, limit) }
}

const send = (frame: object) =>
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...frame })}\n`)

function answer({ method, params }: Request): object {
  if (method === 'initialize') {
    return {
      result: {
        protocolVersion: '2025-03-26',
        capabilities: { tools: {} },
        serverInfo: { name: 'fake-shop', version: '1.0.0' }
      }
    }
  }
  if (method === 'ping') return { result: {} }
  if (method === 'tools/list') return { result: { tools: TOOLS } }
  const search = params?.name === 'search_orders'
  const answered = search ? searchOrders(params?.arguments ?? {}) : ANSWERS[params?.name ?? '']
  const data = method === 'tools/call' ? answered : undefined
  if (data) return { result: { content: [{ type: 'text', text: JSON.stringify(data) }] } }
  return { error: { code: -32601, message: 'method not found' } }
}

for await (const line of createInterface({ input: process.stdin })) {
  if (!line.trim()) continue
  const request = JSON.parse(line) as Request
  if (request.id !== undefined) send({ id: request.id, ...answer(request) })
}
