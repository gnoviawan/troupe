// A Messages API on localhost that does what the prompt says. A prompt is
// `RUN:{"id","tool","input"}`: the model calls that tool once and then ends the
// turn. It judges nothing, so only the settings decide whether a call runs.
import { createServer } from 'node:http'

export const PROMPT = 'RUN:'
/** Claude may put words of its own around the prompt of a timer. */
const CALL = new RegExp(`${PROMPT}({.*})`)

/** What the model does next, from the newest block that says anything. */
function nextStep(body) {
  for (const message of [...(body.messages ?? [])].reverse()) {
    const blocks = Array.isArray(message.content)
      ? message.content
      : [{ type: 'text', text: message.content }]
    for (const block of [...blocks].reverse()) {
      if (block.type === 'tool_result') return { result: block }
      const call = block.type === 'text' && CALL.exec(block.text ?? '')
      if (call) return { call: JSON.parse(call[1]) }
    }
  }
  return {}
}

export function promptFor(call) {
  return PROMPT + JSON.stringify(call)
}

/**
 * Starts the model. `calls` maps the id of each call to what became of it, with
 * the request that led to it. `tools` has the name of each tool that was
 * offered, and `last` is the newest request with the result of a call.
 */
export async function startFakeModel() {
  const calls = new Map()
  const tools = new Set()
  const model = { calls, tools, last: undefined }
  let answers = 0
  const answer = (body) => {
    const { result, call } = nextStep(body)
    for (const tool of body.tools ?? []) tools.add(tool.name)
    if (result) {
      const known = calls.get(result.tool_use_id)
      // A later request with the same result is one of the client's own.
      if (!known?.result) model.last = body
      calls.set(result.tool_use_id, { ...known, offered: true, result })
      return { type: 'text', text: 'done' }
    }
    // A request without tools is one of the client's own, such as for a title.
    if (!call || !body.tools?.length) return { type: 'text', text: 'ok' }
    const offered = body.tools.some((tool) => tool.name === call.tool)
    calls.set(call.id, { offered, body })
    if (!offered) return { type: 'text', text: 'no such tool' }
    return { type: 'tool_use', id: call.id, name: call.tool, input: call.input }
  }

  const server = createServer((request, response) => {
    let raw = ''
    request.on('data', (chunk) => {
      raw += chunk
    })
    request.on('end', () => {
      const path = new URL(request.url, 'http://localhost').pathname
      const json = (status, value) => {
        response.writeHead(status, { 'content-type': 'application/json' })
        response.end(JSON.stringify(value))
      }
      if (path === '/v1/messages/count_tokens') return json(200, { input_tokens: 10 })
      if (request.method !== 'POST' || path !== '/v1/messages') {
        return json(404, { type: 'error', error: { type: 'not_found_error', message: path } })
      }
      const body = JSON.parse(raw)
      const block = answer(body)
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
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  return Object.assign(model, {
    url: `http://127.0.0.1:${server.address().port}`,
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
