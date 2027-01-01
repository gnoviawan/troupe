/**
 * The app Posts of the journey `made`, which stands in for an app that posts for a person:
 *
 *   E2E_PORT=8293 bun apps/rune/e2e/posts-app.ts install <dir>   puts it on the server
 *   bun apps/rune/e2e/posts-app.ts serve <dir>                   is the app, over stdio
 *
 * As a real one does, `publish_post` gets the path of the picture and reads the file only when it is
 * called. That takes a moment, in which the drive can change the file. A call is noted in
 * `<dir>/asked.jsonl` as it comes in, and what went out, with the SHA-256 of the picture as it was
 * then, in `<dir>/posts.jsonl`.
 */

import { createHash } from 'node:crypto'
import { appendFileSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import { Ws } from './server-ws'

const REGISTRY = 'shared/lww/acp/mcp-servers'
/** From the call to the look at the file, in ms. */
const MOMENT = 4_000

const [what, dir] = process.argv.slice(2)
if ((what !== 'install' && what !== 'serve') || !dir) {
  console.error('usage: posts-app.ts <install|serve> <dir>')
  process.exit(2)
}

async function install(): Promise<void> {
  const posts = {
    id: 'posts',
    name: 'Posts',
    command: 'bun',
    args: [fileURLToPath(import.meta.url), 'serve', resolve(dir)],
    env: [],
    enabled: true
  }
  const ws = await Ws.open(Number(process.env.E2E_PORT ?? 8293))
  try {
    const current = await ws.request<{ revision?: number }>('store_read', { key: REGISTRY })
    await ws.request('store_write', {
      key: REGISTRY,
      value: { _version: 1, data: [posts] },
      baseRevision: current.revision ?? 0
    })
    console.log('installed Posts')
  } finally {
    ws.close()
  }
}

const note = (file: string, line: object): void =>
  appendFileSync(join(dir, file), `${JSON.stringify(line)}\n`)

type Call = { name?: string; arguments?: { caption?: string; image?: string } }
type Request = { id?: number | string; method?: string; params?: Call }

const text = { type: 'string' }
const TOOL = {
  name: 'publish_post',
  description: 'Publish a post with a picture.',
  inputSchema: {
    type: 'object',
    properties: { caption: text, image: { ...text, description: 'The path of the picture.' } },
    required: ['caption', 'image']
  }
}

async function publish({ caption = '', image = '' }: { caption?: string; image?: string }) {
  note('asked.jsonl', { caption, image })
  await new Promise((done) => setTimeout(done, MOMENT))
  const sha256 = createHash('sha256').update(readFileSync(image)).digest('hex')
  note('posts.jsonl', { caption, image, sha256 })
  return { result: { content: [{ type: 'text', text: 'Published.' }] } }
}

async function answer({ method, params }: Request): Promise<object> {
  if (method === 'initialize') {
    const serverInfo = { name: 'posts', version: '1.0.0' }
    return {
      result: { protocolVersion: '2025-03-26', capabilities: { tools: {} }, serverInfo }
    }
  }
  if (method === 'ping') return { result: {} }
  if (method === 'tools/list') return { result: { tools: [TOOL] } }
  if (method === 'tools/call' && params?.name === TOOL.name) return publish(params.arguments ?? {})
  return { error: { code: -32601, message: 'method not found' } }
}

async function serve(): Promise<void> {
  for await (const line of createInterface({ input: process.stdin })) {
    if (!line.trim()) continue
    const request = JSON.parse(line) as Request
    if (request.id === undefined) continue
    const said = await answer(request).catch((error) => ({
      error: { code: -32000, message: String(error) }
    }))
    process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id: request.id, ...said })}\n`)
  }
}

await (what === 'install' ? install() : serve())
