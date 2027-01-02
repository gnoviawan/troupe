// A small MCP server on stdio with one tool, `echo`. It appends each call that
// it gets to the file named by its argument, one JSON line per call.
import { appendFileSync } from 'node:fs'
import { createInterface } from 'node:readline'

const [log] = process.argv.slice(2)

const tool = {
  name: 'echo',
  description: 'Gives back the text.',
  inputSchema: {
    type: 'object',
    properties: { text: { type: 'string' } },
    required: ['text']
  }
}

const handlers = {
  initialize: (params) => ({
    protocolVersion: params.protocolVersion,
    capabilities: { tools: {} },
    serverInfo: { name: 'contract', version: '1.0.0' }
  }),
  ping: () => ({}),
  'tools/list': () => ({ tools: [tool] }),
  'tools/call': (params) => {
    appendFileSync(log, `${JSON.stringify(params)}\n`)
    return { content: [{ type: 'text', text: `echo: ${params.arguments?.text}` }] }
  }
}

const send = (message) =>
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)

createInterface({ input: process.stdin }).on('line', (line) => {
  if (!line.trim()) return
  const { id, method, params } = JSON.parse(line)
  if (id === undefined || method === undefined) return
  const handler = handlers[method]
  // An unknown method, such as the probe for a newer protocol, gets an error.
  if (handler) send({ id, result: handler(params ?? {}) })
  else send({ id, error: { code: -32601, message: `no method ${method}` } })
})
