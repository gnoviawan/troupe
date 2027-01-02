// A scripted model, an MCP server and a Pi extension for the contract test.
import { createServer } from 'node:http'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'

const textOf = (message) =>
  typeof message?.content === 'string'
    ? message.content
    : (message?.content ?? []).map((part) => part.text ?? '').join('')

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

/** `TOOL name {json}` calls a tool, `SLOW` waits, `ERR400` fails. */
export async function startFakeModel() {
  const seen = []
  let calls = 0
  const server = createServer(async (req, res) => {
    let raw = ''
    for await (const chunk of req) raw += chunk
    const body = JSON.parse(raw || '{}')
    const messages = body.messages ?? []
    const last = messages.at(-1) ?? {}
    const user = textOf(messages.findLast((m) => m.role === 'user'))
    seen.push({
      user,
      role: last.role,
      last: textOf(last),
      system: messages
        .filter((m) => m.role === 'system' || m.role === 'developer')
        .map(textOf)
        .join('\n'),
      tools: (body.tools ?? []).map((t) => t.function?.name)
    })
    if (user.includes('ERR400')) {
      res.writeHead(400, { 'content-type': 'application/json' })
      const error = { message: 'Fake provider rejected the request', type: 'invalid_request_error' }
      res.end(JSON.stringify({ error }))
      return
    }
    res.writeHead(200, { 'content-type': 'text/event-stream' })
    const send = (delta, finish = null, extra = {}) => {
      const chunk = { id: 'c', object: 'chat.completion.chunk', created: 1, model: body.model }
      res.write(
        `data: ${JSON.stringify({ ...chunk, choices: [{ index: 0, delta, finish_reason: finish }], ...extra })}\n\n`
      )
    }
    const end = (finish) => {
      send({}, finish, { usage: { prompt_tokens: 100, completion_tokens: 10, total_tokens: 110 } })
      res.end('data: [DONE]\n\n')
    }
    send({ role: 'assistant', content: '' })
    const tool = user.match(/TOOL (\w+) (\{.*\})/)
    if (tool && last.role === 'user') {
      const call = { name: tool[1], arguments: tool[2] }
      send({ tool_calls: [{ index: 0, id: `call_${++calls}`, type: 'function', function: call }] })
      end('tool_calls')
      return
    }
    if (user.includes('SLOW')) {
      send({ content: 'Working. ' })
      await sleep(1500)
    }
    send({ content: `Reply to ${user.slice(0, 40)}` })
    end('stop')
  })
  await new Promise((done) => server.listen(0, '127.0.0.1', done))
  return {
    url: `http://127.0.0.1:${server.address().port}/v1`,
    seen,
    stop: () => {
      server.closeAllConnections()
      server.close()
    }
  }
}

export const extension = `
export default function (pi) {
  pi.registerCommand('ask', { description: 'ask', handler: async (_args, ctx) => {
    const ok = await ctx.ui.confirm('Sure?', 'Really sure.')
    const name = await ctx.ui.input('Name?')
    ctx.ui.notify('said ' + ok + ' ' + name, 'info')
  } })
  pi.registerCommand('wait', { description: 'wait', handler: () => new Promise((r) => setTimeout(r, 1500)) })
  pi.registerCommand('later', { description: 'later', handler: async () => {
    setTimeout(() => pi.sendUserMessage('own run'), 300)
  } })
}
`

function serve() {
  const tool = (name) => ({
    name,
    description: `The ${name} tool.`,
    inputSchema: { type: 'object', properties: { note: { type: 'string' } } }
  })
  const answer = ({ method, params }) => {
    if (method === 'initialize') {
      return {
        protocolVersion: params.protocolVersion,
        capabilities: { tools: {} },
        serverInfo: { name: 'fake', version: '1.0.0' }
      }
    }
    if (method === 'tools/list') return { tools: [tool('plan'), tool('save'), tool('hidden_away')] }
    if (method === 'tools/call') {
      return { content: [{ type: 'text', text: `${params.name} got ${process.env.SECRET}` }] }
    }
    return {}
  }
  createInterface({ input: process.stdin }).on('line', (line) => {
    const message = JSON.parse(line)
    if (message.id === undefined) return
    console.log(JSON.stringify({ jsonrpc: '2.0', id: message.id, result: answer(message) }))
  })
}

if (process.argv[1] === fileURLToPath(import.meta.url)) serve()
