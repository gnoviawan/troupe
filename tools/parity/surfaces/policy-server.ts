#!/usr/bin/env bun
/** Health-response fixture: seed with writes admitted, exercise both clients' policy UI. */
import { createServer, request } from 'node:http'
import { connect } from 'node:net'

const args = process.argv.slice(2)
const at = args.indexOf('--port')
if (at < 0 || !process.env.TROUPE_POLICY_SERVER_BIN)
  throw new Error('server binary and port required')
const port = Number(args[at + 1])
args[args.indexOf('--host') + 1] = '0.0.0.0'
args[at + 1] = String(port + 100)
const child = Bun.spawn([process.env.TROUPE_POLICY_SERVER_BIN, ...args], {
  env: { ...process.env, TROUPE_REMOTE_POLICY: 'unrestricted' },
  stdout: 'inherit',
  stderr: 'inherit'
})
const server = createServer((req, res) => {
  const upstream = request(
    {
      hostname: '127.0.0.1',
      port: port + 100,
      path: req.url,
      method: req.method,
      headers: { ...req.headers, 'accept-encoding': 'identity' }
    },
    (reply) => {
      if (req.url === '/health') {
        let body = ''
        reply.on('data', (chunk) => {
          body += chunk
        })
        reply.on('end', () => {
          res.writeHead(reply.statusCode ?? 200, { 'content-type': 'application/json' })
          res.end(
            JSON.stringify({
              ...JSON.parse(body),
              remotePolicy: process.env.TROUPE_REMOTE_POLICY,
              allowRemoteWrites: process.env.TROUPE_REMOTE_POLICY === 'unrestricted'
            })
          )
        })
      } else {
        res.writeHead(reply.statusCode ?? 502, reply.headers)
        reply.pipe(res)
      }
    }
  )
  upstream.on('error', () => res.writeHead(503).end())
  req.pipe(upstream)
})
server.on('upgrade', (req, socket, head) => {
  const upstream = connect(port + 100, '127.0.0.1', () => {
    const headers = [`${req.method} ${req.url} HTTP/${req.httpVersion}`]
    for (let i = 0; i < req.rawHeaders.length; i += 2)
      headers.push(`${req.rawHeaders[i]}: ${req.rawHeaders[i + 1]}`)
    upstream.write(`${headers.join('\r\n')}\r\n\r\n`)
    if (head.length) upstream.write(head)
    upstream.pipe(socket)
    socket.pipe(upstream)
  })
  upstream.on('error', () => socket.destroy())
  socket.on('error', () => upstream.destroy())
  socket.on('close', () => upstream.destroy())
})
server.listen(port, '127.0.0.1')
process.on('SIGTERM', () => {
  child.kill()
  server.close()
  process.exit(0)
})
