import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import zlib from 'node:zlib'
import { compress, measure, overBudget, table } from './web-size.mjs'

const script = join(import.meta.dirname, 'web-size.mjs')

function bundle() {
  const dir = mkdtempSync(join(tmpdir(), 'web-size-'))
  writeFileSync(join(dir, 'app_bg.wasm'), Buffer.alloc(100_000, 7))
  writeFileSync(join(dir, 'app.js'), 'export default 1;\n'.repeat(50))
  writeFileSync(join(dir, 'app.js.gz'), 'stale')
  writeFileSync(join(dir, 'mermaid.wasm'), Buffer.alloc(5_000, 3))
  writeFileSync(join(dir, 'index.html'), '<!doctype html>')
  return dir
}

test('compress returns Brotli and gzip that decode to the input', async () => {
  const bytes = Buffer.from('troupe '.repeat(1000))
  const { br, gz } = await compress(bytes)
  assert.deepEqual(zlib.brotliDecompressSync(br), bytes)
  assert.deepEqual(zlib.gunzipSync(gz), bytes)
  assert.ok(br.length < 100 && gz.length < 100)
})

test('measure writes .br copies of app.js and every wasm module, and drops old .gz copies', async () => {
  const dir = bundle()
  try {
    const rows = await measure(dir)
    assert.deepEqual(
      rows.map((r) => [r.name, r.raw]),
      [
        ['app.js', 900],
        ['app_bg.wasm', 100_000],
        ['mermaid.wasm', 5_000]
      ]
    )
    for (const r of rows) {
      const bytes = readFileSync(join(dir, r.name))
      const br = readFileSync(join(dir, `${r.name}.br`))
      assert.equal(br.length, r.br)
      assert.deepEqual(zlib.brotliDecompressSync(br), bytes)
      assert.equal(existsSync(join(dir, `${r.name}.gz`)), false)
      assert.ok(r.br < r.raw && r.gz < r.raw, `${r.name} compresses`)
    }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('table renders bytes and MiB per file', () => {
  assert.equal(
    table([{ name: 'app_bg.wasm', raw: 39578108, gz: 10485760, br: 8388608 }]),
    '| file | raw | gzip -9 | brotli -11 |\n' +
      '| --- | ---: | ---: | ---: |\n' +
      '| app_bg.wasm | 39578108 (37.74 MiB) | 10485760 (10.00 MiB) | 8388608 (8.00 MiB) |\n'
  )
})

test('the CLI prints the table and appends it to the job summary', () => {
  const dir = bundle()
  try {
    const summary = join(dir, 'summary.md')
    const out = execFileSync('node', [script, dir], {
      encoding: 'utf8',
      env: { ...process.env, GITHUB_STEP_SUMMARY: summary }
    })
    assert.match(out, /^### troupe-web size\n/)
    assert.match(out, /\| app_bg\.wasm \| 100000 \(0\.10 MiB\) \|/)
    assert.match(out, /\| app\.js \| 900 \(0\.00 MiB\) \|/)
    assert.equal(readFileSync(summary, 'utf8'), `${out}\n`)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('overBudget names each limit app_bg.wasm is over', () => {
  const budget = { name: 'app_bg.wasm', raw: 1000, br: 300 }
  const row = (raw, br) => [
    { name: 'app.js', raw: 9999, gz: 9999, br: 9999 },
    { name: 'app_bg.wasm', raw, gz: 0, br }
  ]
  assert.deepEqual(overBudget(row(1000, 300), budget), [])
  assert.deepEqual(overBudget(row(1001, 301), budget), [
    'app_bg.wasm is 1001 B raw, over its 1000 B budget',
    'app_bg.wasm is 301 B as Brotli, over its 300 B budget'
  ])
})
