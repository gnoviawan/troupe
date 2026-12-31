#!/usr/bin/env node
// Checks FigCraft and the live driver on a real window (apps/rune/crates/canvas/examples/canvas-live.rs):
// the sample document's colours reach the window, a node created through the driver appears, and
// an OS click from xdotool reaches the app. `node scripts/rune/drive-canvas.mjs <socket> <out dir>`

import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { inflateSync } from 'node:zlib'
import { connect, session } from './drive.mjs'

const SAMPLE_COLOURS = {
  accent: [0xe4, 0xf2, 0x22],
  info: [0x5e, 0x6a, 0xd2],
  dot: [0x27, 0xa6, 0x44]
}
const CREATED_COLOUR = { created: [0xff, 0x55, 0x00] }
const MIN_PIXELS = 200
const TEXT_LEVEL = 0x60
const TOLERANCE = 3

function readPng(path) {
  const b = readFileSync(path)
  const idat = []
  let head
  for (let at = 8; at < b.length; ) {
    const len = b.readUInt32BE(at)
    const type = b.toString('latin1', at + 4, at + 8)
    const data = b.subarray(at + 8, at + 8 + len)
    if (type === 'IHDR')
      head = { w: data.readUInt32BE(0), h: data.readUInt32BE(4), depth: data[8], kind: data[9] }
    if (type === 'IDAT') idat.push(data)
    at += len + 12
  }
  const bpp = { 2: 3, 6: 4 }[head.kind]
  if (head.depth !== 8 || !bpp) throw new Error(`unsupported PNG ${JSON.stringify(head)}`)
  const raw = inflateSync(Buffer.concat(idat))
  const stride = head.w * bpp
  const px = Buffer.alloc(stride * head.h)
  for (let y = 0; y < head.h; y++) {
    const filter = raw[y * (stride + 1)]
    for (let x = 0; x < stride; x++) {
      const i = y * stride + x
      const a = x >= bpp ? px[i - bpp] : 0
      const up = y ? px[i - stride] : 0
      const c = x >= bpp && y ? px[i - stride - bpp] : 0
      const p = a + up - c
      const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - up), Math.abs(p - c)]
      const paeth = pa <= pb && pa <= pc ? a : pb <= pc ? up : c
      px[i] = raw[y * (stride + 1) + 1 + x] + [0, a, up, (a + up) >> 1, paeth][filter]
    }
  }
  return { ...head, bpp, px }
}

function count(png, colours) {
  const found = Object.fromEntries(Object.keys(colours).map((k) => [k, 0]))
  for (let i = 0; i < png.px.length; i += png.bpp)
    for (const [name, rgb] of Object.entries(colours))
      if (rgb.every((v, c) => Math.abs(v - png.px[i + c]) <= TOLERANCE)) found[name]++
  return found
}

// The sample's two text lines sit above its accent box, on a near-black frame.
function countText(png) {
  const box = { left: png.w, top: png.h, right: 0, bottom: 0 }
  for (let y = 0; y < png.h; y++)
    for (let x = 0; x < png.w; x++) {
      const i = (y * png.w + x) * png.bpp
      if (!SAMPLE_COLOURS.accent.every((v, c) => Math.abs(v - png.px[i + c]) <= TOLERANCE)) continue
      box.left = Math.min(box.left, x)
      box.right = Math.max(box.right, x)
      box.top = Math.min(box.top, y)
      box.bottom = Math.max(box.bottom, y)
    }
  const reach = Math.round((box.bottom - box.top) * 1.25)
  let found = 0
  for (let y = box.top - reach; y < box.top - 4; y++)
    for (let x = box.left; x < box.right; x++) {
      const i = (y * png.w + x) * png.bpp
      if ([0, 1, 2].every((c) => png.px[i + c] >= TEXT_LEVEL)) found++
    }
  return found
}

const [sock, out] = [process.argv[2], resolve(process.argv[3])]
mkdirSync(out, { recursive: true })
const socket = await connect(sock)
const drive = session(socket)
const send = async (cmd) => {
  const reply = await drive.send(cmd)
  if (!reply.ok) throw new Error(`${JSON.stringify(cmd)} -> ${JSON.stringify(reply)}`)
  return reply
}
const status = async () => (await send({ cmd: 'find', key: 'status' })).element.text

async function waitText(text) {
  try {
    await send({ cmd: 'wait', text, timeout_ms: 20000 })
  } catch (error) {
    throw new Error(`${error.message}; status is "${await status()}"`)
  }
}

const windowId = () =>
  execFileSync('xdotool', ['search', '--name', 'Canvas live']).toString().trim().split('\n').at(-1)

// Reads the window from the X server: the driver's `snap` draws the frame again off screen, so it
// passes even when the window shows nothing. It is saved beside the capture for comparison.
async function waitColours(name, colours) {
  const path = join(out, `${name}.png`)
  await send({ cmd: 'snap', path: join(out, `${name}-snap.png`) })
  const deadline = Date.now() + 20000
  for (;;) {
    execFileSync('import', ['-window', windowId(), '-depth', '8', `png24:${path}`])
    const png = readPng(path)
    const found = count(png, colours)
    if (Object.values(found).every((n) => n >= MIN_PIXELS)) {
      console.log(`ok ${name} ${png.w}x${png.h} ${JSON.stringify(found)}`)
      return png
    }
    if (Date.now() > deadline) throw new Error(`${name}: colours missing ${JSON.stringify(found)}`)
    await new Promise((r) => setTimeout(r, 500))
  }
}

let failed = false
const check = async (name, run) => {
  try {
    await run()
    console.log(`PASS ${name}`)
  } catch (error) {
    failed = true
    console.log(`FAIL ${name}: ${error.message}`)
  }
}

await check('figcraft opens and draws the sample', async () => {
  await waitText('opened')
  const png = await waitColours('1-opened', SAMPLE_COLOURS)
  const before = count(png, CREATED_COLOUR).created
  if (before) throw new Error(`created colour already on screen (${before} px)`)
})
await check('figcraft draws the text of the sample', async () => {
  const found = countText(readPng(join(out, '1-opened.png')))
  if (found < MIN_PIXELS) throw new Error(`only ${found} text pixels`)
  console.log(`ok text ${found} px`)
})
await check('a driver click creates a node that is drawn', async () => {
  await send({ cmd: 'click', key: 'create' })
  await waitText('created')
  await waitColours('2-created', CREATED_COLOUR)
})
await check('an OS click reaches the app', async () => {
  const [x, y, w, h] = (await send({ cmd: 'find', key: 'tap' })).element.rect
  const at = [Math.round(x + w / 2), Math.round(y + h / 2)].map(String)
  execFileSync('xdotool', [
    'mousemove',
    '--window',
    windowId(),
    ...at,
    'sleep',
    '0.3',
    'click',
    '1'
  ])
  await waitText('Taps 1')
})
socket.end()
process.exitCode = failed ? 1 : 0
