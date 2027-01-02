// A scripted model on localhost that speaks the OpenAI Responses API.
import { createServer } from 'node:http'

let made = 0

function stream(events) {
  const id = `resp_${++made}`
  const usage = {
    input_tokens: 10,
    input_tokens_details: null,
    output_tokens: 5,
    output_tokens_details: null,
    total_tokens: 15
  }
  return [
    { type: 'response.created', response: { id } },
    ...events,
    { type: 'response.completed', response: { id, usage } }
  ]
    .map((event) => `event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`)
    .join('')
}

const done = (item) => ({ type: 'response.output_item.done', output_index: 0, item })

export function say(text) {
  const id = `msg_${++made}`
  const message = { type: 'message', role: 'assistant', id }
  return stream([
    { type: 'response.output_item.added', output_index: 0, item: { ...message, content: [] } },
    {
      type: 'response.output_text.delta',
      item_id: id,
      output_index: 0,
      content_index: 0,
      delta: text
    },
    done({ ...message, content: [{ type: 'output_text', text }] })
  ])
}

export function call(id, name, args, extra = {}) {
  return stream([
    done({
      type: 'function_call',
      id: `fc_${id}`,
      call_id: id,
      name,
      arguments: JSON.stringify(args),
      ...extra
    })
  ])
}

export function addFile(id, name) {
  const input = `*** Begin Patch\n*** Add File: ${name}\n+written\n*** End Patch\n`
  return stream([
    done({ type: 'custom_tool_call', id: `ctc_${id}`, call_id: id, name: 'apply_patch', input })
  ])
}

/** The refusal of a used-up plan. */
export function usedUp() {
  const resetsAt = Math.floor(Date.now() / 1000) + 3600
  return {
    status: 429,
    headers: {
      'x-codex-primary-used-percent': '100',
      'x-codex-primary-window-minutes': '300',
      'x-codex-primary-reset-at': String(resetsAt)
    },
    body: {
      error: {
        type: 'usage_limit_reached',
        message: 'limit',
        plan_type: 'plus',
        resets_at: resetsAt
      }
    }
  }
}

export async function startFakeModel() {
  const model = {
    /** Replies for the next requests of the conversation. */
    queue: [],
    /** Answers every request of the conversation while set. */
    handler: null,
    requests: [],
    reviews: 0
  }
  const server = createServer((request, response) => {
    let body = ''
    request.on('data', (chunk) => {
      body += chunk
    })
    request.on('end', async () => {
      if (request.method !== 'POST' || !request.url.split('?')[0].endsWith('/responses')) {
        response.writeHead(404).end()
        return
      }
      const parsed = JSON.parse(body)
      const wants = parsed.text?.format?.schema?.properties ?? {}
      let reply
      if (wants.title) reply = say('{"title":"Contract"}')
      else if (wants.outcome || wants.risk_level) {
        model.reviews++
        reply = say('{"outcome":"allow"}')
      } else {
        model.requests.push(parsed)
        reply = (model.handler ? await model.handler(parsed) : model.queue.shift()) ?? say('ok')
      }
      if (typeof reply === 'string') {
        response.writeHead(200, { 'content-type': 'text/event-stream' }).end(reply)
      } else {
        response
          .writeHead(reply.status, { 'content-type': 'application/json', ...reply.headers })
          .end(JSON.stringify(reply.body))
      }
    })
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  model.url = `http://127.0.0.1:${server.address().port}/v1`
  model.close = () => {
    server.closeAllConnections()
    server.close()
  }
  return model
}
