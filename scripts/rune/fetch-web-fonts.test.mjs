import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { fetchFonts, sha256 } from './fetch-web-fonts.mjs'

const body = Buffer.from('a font')
const font = { name: 'A.ttf', url: 'https://fonts.test/A.ttf', sha256: sha256(body) }
const serve =
  (bytes, status = 200) =>
  async () =>
    new Response(bytes, { status })

test('writes a font whose hash matches the pin', async () => {
  const out = mkdtempSync(join(tmpdir(), 'web-fonts-'))
  assert.deepEqual(await fetchFonts(out, [font], serve(body)), [])
  assert.equal(readFileSync(join(out, 'A.ttf'), 'utf8'), 'a font')
})

test('refuses a font whose hash does not match and leaves no file', async () => {
  const out = mkdtempSync(join(tmpdir(), 'web-fonts-'))
  assert.deepEqual(await fetchFonts(out, [font], serve(Buffer.from('tampered'))), ['A.ttf'])
  assert.throws(() => readFileSync(join(out, 'A.ttf')))
})

test('reports a failed download', async () => {
  const out = mkdtempSync(join(tmpdir(), 'web-fonts-'))
  assert.deepEqual(await fetchFonts(out, [font], serve('', 404)), ['A.ttf'])
})

test('asks a busy server and a lost line again, and no more often than there are waits', async () => {
  const out = mkdtempSync(join(tmpdir(), 'web-fonts-'))
  const answers = (...list) => {
    const get = async () => {
      get.asked += 1
      const next = list.shift()
      if (next === 'lost') throw new Error('socket hang up')
      return new Response(next === 200 ? body : '', { status: next })
    }
    get.asked = 0
    return get
  }
  const late = answers(429, 'lost', 200)
  assert.deepEqual(await fetchFonts(out, [font], late, [0, 0, 0]), [])
  assert.equal(late.asked, 3)

  const busy = answers(429, 503, 429, 200)
  assert.deepEqual(await fetchFonts(join(out, 'busy'), [font], busy, [0, 0]), ['A.ttf'])
  assert.equal(busy.asked, 3)

  const gone = answers(404, 200)
  assert.deepEqual(await fetchFonts(join(out, 'gone'), [font], gone, [0, 0]), ['A.ttf'])
  assert.equal(gone.asked, 1)
})

test('keeps a matching file without downloading it again', async () => {
  const out = mkdtempSync(join(tmpdir(), 'web-fonts-'))
  writeFileSync(join(out, 'A.ttf'), body)
  const never = async () => {
    throw new Error('fetched')
  }
  assert.deepEqual(await fetchFonts(out, [font], never), [])
})
