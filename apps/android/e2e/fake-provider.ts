/**
 * A connector that wants a sign-in, and the provider it is signed in at, for the flow
 * `connector-sign-in`. The computer talks to it on http://127.0.0.1:<port>: the MCP server, its
 * metadata, the registration and the token endpoint. The person's page is https, because the
 * computer passes on no other address (`src-tauri/src/acp/safe_url.rs`), and is reached from the
 * emulator on 10.0.2.2 with a certificate made here.
 *
 * A code works once, and only with the PKCE verifier that belongs to it.
 */
import { execFile } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { mkdtemp, readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'

const TOOLS = ['read_page', 'write_page']

const json = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json', ...headers }
  })

const html = (body: string) =>
  new Response(
    `<!doctype html><meta name="viewport" content="width=device-width"><title>Locked</title>
<style>body{font:18px sans-serif;margin:32px}a,button{display:block;margin:24px 0;padding:16px;font:inherit}</style>${body}`,
    { headers: { 'content-type': 'text/html; charset=utf-8' } }
  )

const escapeHtml = (text: string) =>
  text.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;')

export class FakeProvider {
  private readonly codes = new Map<string, { challenge: string; redirectUri: string }>()
  private readonly tokens = new Set<string>()

  private constructor(
    private readonly port: number,
    private readonly pagePort: number
  ) {}

  /** The computer keeps a sign-in by its address, so each flow gets an address of its own. */
  newServer(): string {
    return `${this.base}/mcp/${randomUUID()}`
  }

  static async start(port: number, pagePort: number): Promise<FakeProvider> {
    const provider = new FakeProvider(port, pagePort)
    const dir = await mkdtemp(join(tmpdir(), 'android-e2e-provider-'))
    const [key, cert] = [join(dir, 'key.pem'), join(dir, 'cert.pem')]
    await promisify(execFile)('openssl', [
      ...['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2'],
      ...['-subj', '/CN=10.0.2.2', '-addext', 'subjectAltName=IP:10.0.2.2'],
      ...['-keyout', key, '-out', cert]
    ])
    Bun.serve({ hostname: '127.0.0.1', port, fetch: (request) => provider.serve(request) })
    Bun.serve({
      hostname: '127.0.0.1',
      port: pagePort,
      tls: { key: await readFile(key, 'utf8'), cert: await readFile(cert, 'utf8') },
      fetch: (request) => provider.page(new URL(request.url))
    })
    return provider
  }

  private get base(): string {
    return `http://127.0.0.1:${this.port}`
  }

  /** "Allow" goes back to the phone. The other button only copies where it would have gone. */
  private page(url: URL): Response {
    const redirectUri = url.searchParams.get('redirect_uri') ?? ''
    const state = url.searchParams.get('state') ?? ''
    if (url.pathname !== '/authorize' || !redirectUri || !state)
      return new Response('not found', { status: 404 })
    const code = randomUUID()
    this.codes.set(code, { challenge: url.searchParams.get('code_challenge') ?? '', redirectUri })
    const back = new URL(redirectUri)
    back.searchParams.set('code', code)
    back.searchParams.set('state', state)
    const to = escapeHtml(back.href)
    return html(`<p>Locked asks for your pages.</p><a href="${to}">Allow</a>
<button data-to="${to}" onclick="navigator.clipboard.writeText(this.dataset.to).then(() => { this.textContent = 'Address copied' })">Copy the address</button>`)
  }

  private async serve(request: Request): Promise<Response> {
    const { pathname } = new URL(request.url)
    if (pathname.startsWith('/mcp/')) return this.mcp(request, pathname)
    if (pathname.startsWith('/.well-known/oauth-protected-resource'))
      return json({
        resource: this.base + pathname.slice('/.well-known/oauth-protected-resource'.length),
        authorization_servers: [this.base]
      })
    if (pathname === '/.well-known/oauth-authorization-server')
      return json({
        issuer: this.base,
        authorization_endpoint: `https://10.0.2.2:${this.pagePort}/authorize`,
        token_endpoint: `${this.base}/token`,
        registration_endpoint: `${this.base}/register`,
        response_types_supported: ['code'],
        grant_types_supported: ['authorization_code'],
        code_challenge_methods_supported: ['S256'],
        token_endpoint_auth_methods_supported: ['none']
      })
    if (pathname === '/register' && request.method === 'POST') {
      const asked = (await request.json()) as Record<string, unknown>
      return json({ ...asked, client_id: 'e2e-client' }, 201)
    }
    if (pathname === '/token' && request.method === 'POST')
      return this.token(new URLSearchParams(await request.text()))
    return new Response('not found', { status: 404 })
  }

  private token(form: URLSearchParams): Response {
    const code = form.get('code') ?? ''
    const known = this.codes.get(code)
    this.codes.delete(code)
    const challenge = createHash('sha256')
      .update(form.get('code_verifier') ?? '')
      .digest('base64url')
    if (!known || known.challenge !== challenge || known.redirectUri !== form.get('redirect_uri'))
      return json({ error: 'invalid_grant' }, 400)
    const token = randomUUID()
    this.tokens.add(token)
    return json({ access_token: token, token_type: 'Bearer', expires_in: 3600 })
  }

  private async mcp(request: Request, pathname: string): Promise<Response> {
    const token = request.headers.get('authorization')?.replace(/^Bearer /i, '') ?? ''
    if (!this.tokens.has(token)) {
      const metadata = `${this.base}/.well-known/oauth-protected-resource${pathname}`
      return json({ error: 'unauthorized' }, 401, {
        'www-authenticate': `Bearer resource_metadata="${metadata}"`
      })
    }
    if (request.method === 'DELETE') return new Response(null, { status: 204 })
    if (request.method !== 'POST') return new Response(null, { status: 405 })
    const call = (await request.json()) as {
      id?: number | string
      method: string
      params?: { protocolVersion?: string }
    }
    if (call.id === undefined) return new Response(null, { status: 202 })
    const answer = (result: unknown) => json({ jsonrpc: '2.0', id: call.id, result })
    if (call.method === 'initialize')
      return answer({
        protocolVersion: call.params?.protocolVersion ?? '2025-06-18',
        capabilities: { tools: {} },
        serverInfo: { name: 'locked', version: '1.0.0' }
      })
    if (call.method === 'tools/list')
      return answer({
        tools: TOOLS.map((name) => ({
          name,
          description: `${name.replace('_', ' ')} of the fake provider`,
          inputSchema: { type: 'object', properties: {} }
        }))
      })
    return json({
      jsonrpc: '2.0',
      id: call.id,
      error: { code: -32601, message: 'method not found' }
    })
  }
}
