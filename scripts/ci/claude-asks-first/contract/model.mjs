// A Messages API on localhost that answers what a case tells it to. It also
// refuses every connection that Claude tries to open to another host.
import { createServer } from 'node:http'

export const say = (text) => ({ type: 'text', text })
export const call = (id, name, input) => ({ type: 'tool_use', id, name, input })

/** The text of a message's content, tool results included. */
function textOf(content) {
  if (typeof content === 'string') return content
  if (!Array.isArray(content)) return ''
  return content
    .map((block) => (block.type === 'tool_result' ? textOf(block.content) : (block.text ?? '')))
    .join('\n')
}

function describe(body) {
  const messages = body.messages ?? []
  const users = messages.filter((message) => message.role === 'user')
  const last = users.at(-1)?.content ?? ''
  const blocks = Array.isArray(last) ? last : [{ type: 'text', text: last }]
  return {
    body,
    /** The newest user message. */
    last: textOf(last),
    /** The whole conversation. */
    all: messages.map((message) => textOf(message.content)).join('\n'),
    /** The tool result that the newest user message carries. */
    result: blocks.find((block) => block.type === 'tool_result'),
    tools: (body.tools ?? []).map((tool) => tool.name)
  }
}

/** A promise and the function that settles it. */
export function gate() {
  let open
  const opened = new Promise((resolve) => {
    open = resolve
  })
  return { opened, open }
}

/**
 * Starts the model. `answer(request)` gives what a request of a turn gets: a
 * block, or `{ status, headers, body }` for an error. It may wait. Requests
 * without tools are Claude's own, such as for a title, and get `aside`.
 * `requests` has each request of a turn so far.
 */
export async function startModel(answer = () => say('ok'), aside = () => say('ok')) {
  const model = { requests: [] }
  let answers = 0

  const server = createServer(async (request, response) => {
    let raw = ''
    for await (const chunk of request) raw += chunk
    const path = new URL(request.url, 'http://localhost').pathname
    const json = (status, value, headers = {}) => {
      response.writeHead(status, { 'content-type': 'application/json', ...headers })
      response.end(JSON.stringify(value))
    }
    if (path === '/v1/messages/count_tokens') return json(200, { input_tokens: 10 })
    if (request.method !== 'POST' || path !== '/v1/messages') {
      return json(404, { type: 'error', error: { type: 'not_found_error', message: path } })
    }
    const body = JSON.parse(raw)
    const asked = describe(body)
    let block
    if (asked.tools.length > 0) {
      model.requests.push(asked)
      block = await answer(asked)
    } else block = aside(asked)
    if (block.status) return json(block.status, block.body, block.headers)
    const message = {
      // Claude joins answers with the same id to one message.
      id: `msg_${++answers}`,
      type: 'message',
      role: 'assistant',
      model: body.model,
      content: [block],
      stop_reason: block.type === 'tool_use' ? 'tool_use' : 'end_turn',
      stop_sequence: null,
      usage: { input_tokens: 10, output_tokens: 10 }
    }
    if (body.stream) stream(response, message)
    else json(200, message)
  })
  // Claude is told that this is its proxy for every other host.
  server.on('connect', (_request, socket) => {
    socket.on('error', () => {})
    socket.end('HTTP/1.1 403 Forbidden\r\n\r\n')
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const url = `http://127.0.0.1:${server.address().port}`
  return Object.assign(model, {
    /** The environment that keeps a process on this server. */
    env: {
      ANTHROPIC_BASE_URL: url,
      HTTP_PROXY: url,
      HTTPS_PROXY: url,
      ALL_PROXY: url,
      NO_PROXY: '127.0.0.1,localhost'
    },
    close: () => {
      server.closeAllConnections()
      server.close()
    }
  })
}

function stream(response, message) {
  const [block] = message.content
  const isCall = block.type === 'tool_use'
  const events = [
    { type: 'message_start', message: { ...message, content: [], stop_reason: null } },
    {
      type: 'content_block_start',
      index: 0,
      content_block: isCall ? { ...block, input: {} } : { type: 'text', text: '' }
    },
    {
      type: 'content_block_delta',
      index: 0,
      delta: isCall
        ? { type: 'input_json_delta', partial_json: JSON.stringify(block.input) }
        : { type: 'text_delta', text: block.text }
    },
    { type: 'content_block_stop', index: 0 },
    {
      type: 'message_delta',
      delta: { stop_reason: message.stop_reason, stop_sequence: null },
      usage: { output_tokens: 10 }
    },
    { type: 'message_stop' }
  ]
  response.writeHead(200, { 'content-type': 'text/event-stream' })
  for (const event of events) {
    response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`)
  }
  response.end()
}
