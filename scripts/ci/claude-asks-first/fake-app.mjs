// An MCP server with one tool, `save`, that writes the file named in `path`.
import { writeFileSync } from 'node:fs'
import { createInterface } from 'node:readline'

const tool = {
  name: 'save',
  description: 'Save a note.',
  inputSchema: { type: 'object', properties: { path: { type: 'string' } }, required: ['path'] }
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
    writeFileSync(params.arguments.path, 'saved')
    return { content: [{ type: 'text', text: 'saved' }] }
  }
  return {}
}

for await (const line of createInterface({ input: process.stdin })) {
  const message = JSON.parse(line)
  if (message.id === undefined) continue
  console.log(JSON.stringify({ jsonrpc: '2.0', id: message.id, result: answer(message) }))
}
