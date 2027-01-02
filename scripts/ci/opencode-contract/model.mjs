// An OpenAI-compatible chat API on localhost that answers what a case tells it
// to. It also refuses every connection that OpenCode tries to open to another
// host.
import { createServer } from 'node:http'

/** The model that OpenCode asks for a title. Its requests reach no case. */
export const TITLE_MODEL = 'namer'

export const say = (text) => ({ text })
export const call = (name, input) => ({ name, input })
export const fail = (status, error) => ({ status, body: { error } })

/** The text of a message's content. */
function textOf(content) {
  if (typeof content === 'string') return content
  if (!Array.isArray(content)) return ''
  return content.map((part) => part.text ?? '').join('\n')
}

function describe(body) {
  const messages = (body.messages ?? []).map((message) => ({
    role: message.role,
    text: textOf(message.content)
  }))
  const talk = messages.filter((message) => message.role !== 'system')
  const newest = talk.at(-1)
  return {
    body,
    messages: talk,
    /** The newest user message. */
    last: talk.findLast((message) => message.role === 'user')?.text ?? '',
    /** The whole conversation, without the system prompt. */
    all: talk.map((message) => message.text).join('\n'),
    /** The tool result that this request brings back, if it brings one. */
    result: newest?.role === 'tool' ? newest.text : undefined,
    tools: (body.tools ?? []).map((tool) => tool.function?.name)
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
 * Answers the requests of one conversation in order. A step is an answer or a
 * function that gives one. After the last step the answer is `then`.
 */
export function script(steps, then = say('done')) {
  const left = [...steps]
  return (request) => {
    const step = left.shift() ?? then
    return typeof step === 'function' ? step(request) : step
  }
}

/** Answers with the script of the first marker that the conversation holds. */
export function byMarker(scripts) {
  const entries = Object.entries(scripts)
  return (request) => {
    const found = entries.find(([marker]) => request.all.includes(marker))
    return found ? found[1](request) : say('done')
  }
}

/**
 * Starts the model. `answer(request)` gives what a request gets: `say`, `call`
 * or `fail`. It may wait. `requests` has each request so far. `aborted` is true
 * on a request that OpenCode gave up before its answer.
 */
export async function startModel(answer = () => say('ok')) {
  const model = { requests: [] }
  let answers = 0

  const server = createServer(async (request, response) => {
    let raw = ''
    for await (const chunk of request) raw += chunk
    const json = (status, value) => {
      response.writeHead(status, { 'content-type': 'application/json' })
      response.end(JSON.stringify(value))
    }
    if (request.method !== 'POST' || !request.url.endsWith('/chat/completions')) {
      return json(404, { error: { message: `no ${request.url}` } })
    }
    const body = JSON.parse(raw)
    const asked = describe(body)
    let reply = say('Contract test')
    if (body.model !== TITLE_MODEL) {
      model.requests.push(asked)
      response.on('close', () => {
        if (!response.writableFinished) asked.aborted = true
      })
      reply = await answer(asked)
    }
    if (response.destroyed) return
    if (reply.status) return json(reply.status, reply.body)
    const id = `c${++answers}`
    if (body.stream) stream(response, id, body.model, reply)
    else {
      json(200, {
        id,
        object: 'chat.completion',
        choices: [
          {
            index: 0,
            message: { role: 'assistant', content: reply.text ?? '' },
            finish_reason: 'stop'
          }
        ],
        usage: USAGE
      })
    }
  })
  // OpenCode is told that this is its proxy for every other host.
  server.on('connect', (_request, socket) => {
    socket.on('error', () => {})
    socket.end('HTTP/1.1 403 Forbidden\r\n\r\n')
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const url = `http://127.0.0.1:${server.address().port}`
  return Object.assign(model, {
    baseURL: `${url}/v1`,
    /** The environment that keeps a process on this server. */
    env: {
      HTTP_PROXY: url,
      HTTPS_PROXY: url,
      NO_PROXY: '127.0.0.1,localhost'
    },
    close: () => {
      server.closeAllConnections()
      server.close()
    }
  })
}

const USAGE = { prompt_tokens: 100, completion_tokens: 10, total_tokens: 110 }

function stream(response, id, model, reply) {
  response.writeHead(200, { 'content-type': 'text/event-stream' })
  const send = (chunk) =>
    response.write(
      `data: ${JSON.stringify({ id, object: 'chat.completion.chunk', created: 1, model, ...chunk })}\n\n`
    )
  const delta = (value, finish = null) =>
    send({ choices: [{ index: 0, delta: value, finish_reason: finish }] })
  delta({ role: 'assistant', content: '' })
  if (reply.name) {
    delta({
      tool_calls: [
        {
          index: 0,
          id: `call_${id}`,
          type: 'function',
          function: { name: reply.name, arguments: JSON.stringify(reply.input) }
        }
      ]
    })
  } else delta({ content: reply.text })
  delta({}, reply.name ? 'tool_calls' : 'stop')
  send({ choices: [], usage: USAGE })
  response.end('data: [DONE]\n\n')
}
