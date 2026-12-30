/**
 * A stdio MCP server for the parity world: it answers `initialize` and `tools/list` with one
 * tool, so the host's probe reads it as connected and the automation picker has a tool to list.
 * It calls nothing and holds no state.
 */

import { createInterface } from 'node:readline'

export const TOOL = {
  name: 'search_docs',
  description: 'Search the matrix docs.',
  inputSchema: {
    type: 'object',
    properties: { query: { type: 'string', description: 'What to look for.' } },
    required: ['query']
  }
}

const send = (frame: object) =>
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...frame })}\n`)

if (import.meta.main) {
  for await (const line of createInterface({ input: process.stdin })) {
    if (!line.trim()) continue
    const frame = JSON.parse(line) as { id?: number | string; method?: string }
    if (frame.id === undefined) continue
    if (frame.method === 'initialize') {
      send({
        id: frame.id,
        result: {
          protocolVersion: '2025-03-26',
          capabilities: { tools: {} },
          serverInfo: { name: 'matrix-docs', version: '1.0.0' }
        }
      })
    } else if (frame.method === 'tools/list') {
      send({ id: frame.id, result: { tools: [TOOL] } })
    } else {
      send({ id: frame.id, error: { code: -32601, message: 'method not found' } })
    }
  }
}
