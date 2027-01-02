// An MCP server with one tool, `save`, that Codex asks about before it runs.
// With `hang` in its arguments the tool never answers.
import { createInterface } from 'node:readline'

const tool = {
  name: 'save',
  description: 'Save a note.',
  inputSchema: {
    type: 'object',
    properties: { note: { type: 'string' }, hang: { type: 'boolean' } }
  }
}

function answer({ method, params }) {
  if (method === 'initialize') {
    return {
      protocolVersion: params.protocolVersion,
      capabilities: { tools: {} },
      serverInfo: { name: 'notes', version: '1.0.0' }
    }
  }
  if (method === 'tools/list') return { tools: [tool] }
  if (method === 'tools/call') {
    if (params.arguments.hang) return null
    return { content: [{ type: 'text', text: `saved ${params.arguments.note}` }] }
  }
  return {}
}

for await (const line of createInterface({ input: process.stdin })) {
  const message = JSON.parse(line)
  if (message.id === undefined) continue
  const result = answer(message)
  if (result) console.log(JSON.stringify({ jsonrpc: '2.0', id: message.id, result }))
}
