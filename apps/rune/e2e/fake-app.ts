/**
 * A stdio MCP server that stands in for one of a member's apps. `list_messages` answers a list, so
 * an event routine can check it; `list_nothing` answers no list, so its checks fail. Both only
 * read, which the host requires of a routine's check.
 */

import { createInterface } from 'node:readline'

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
  }
]
const ANSWERS: Record<string, object> = {
  list_messages: { messages: [{ id: 'm1', from: 'Sari', text: 'Is the Gayo back in stock?' }] },
  list_nothing: { note: 'nothing here' }
}

type Request = { id?: number | string; method?: string; params?: { name?: string } }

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
  const data = method === 'tools/call' ? ANSWERS[params?.name ?? ''] : undefined
  if (data) return { result: { content: [{ type: 'text', text: JSON.stringify(data) }] } }
  return { error: { code: -32601, message: 'method not found' } }
}

for await (const line of createInterface({ input: process.stdin })) {
  if (!line.trim()) continue
  const request = JSON.parse(line) as Request
  if (request.id !== undefined) send({ id: request.id, ...answer(request) })
}
