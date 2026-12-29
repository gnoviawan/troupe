import { join } from 'node:path'
import { connect, session } from './scripts/rune/drive.mjs'

const [, , sock, out, name, prefix, focus] = process.argv
const s = session(await connect(sock))
const sleep = (ms) => new Promise((done) => setTimeout(done, Math.max(0, ms)))
const cmd = async (c) => {
  const r = await s.send(c)
  if (!r.ok) throw new Error(`${JSON.stringify(c)}: ${JSON.stringify(r)}`)
  return r
}
const all = async () => (await s.send({ cmd: 'tree' })).elements ?? []
const find = async (test) => {
  for (let i = 0; i < 100; i += 1) {
    const el = (await all()).find(test)
    if (el) return el
    await sleep(200)
  }
  throw new Error('not there')
}
let n = 0
const snap = async (what) => {
  await cmd({ cmd: 'snap', path: join(out, `${name}-${String(n).padStart(2, '0')}-${what}.png`) })
  n += 1
}
const el = await find((e) => e.key?.startsWith(prefix) && e.role === 'switch')
await sleep(1500)
if (focus === 'focus') {
  const field = await find((e) => e.key?.startsWith('composer') && e.key.endsWith('-field'))
  console.log('field', JSON.stringify(field))
  await cmd({ cmd: 'click', x: field.rect[0] + 40, y: field.rect[1] + field.rect[3] / 2 })
  await sleep(700)
}
console.log('switch', JSON.stringify(el))
await snap('before')
const press = async (word, times) => {
  await cmd({ cmd: 'click', key: el.key })
  const t0 = Date.now()
  for (const at of times) {
    await sleep(t0 + at - Date.now())
    await snap(`${word}-${at}`)
  }
}
await press('first', [50, 150, 300, 600, 1000, 2000, 4000])
await press('second', [300, 1000])
await press('third', [300, 1000])
console.log('focused', JSON.stringify((await all()).filter((e) => e.focused).map((e) => e.key)))
s.close()
