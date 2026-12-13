import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import zlib from 'node:zlib'
import { compress, measure, table } from './web-size.mjs'

const script = join(import.meta.dirname, 'web-size.mjs')

function bundle() {
  const dir = mkdtempSync(join(tmpdir(), 'web-size-'))
  writeFileSync(join(dir, 'app_bg.wasm'), Buffer.alloc(100_000, 7))
  writeFileSync(join(dir, 'app.js'), 'export default 1;\n'.repeat(50))
  return dir
}

test('compress returns Brotli and gzip that decode to the input', async () => {
  const bytes = Buffer.from('troupe '.repeat(1000))
  const { br, gz } = await compress(bytes)
  assert.deepEqual(zlib.brotliDecompressSync(br), bytes)
  assert.deepEqual(zlib.gunzipSync(gz), bytes)
  assert.ok(br.length < 100 && gz.length < 100)
})

test('measure writes .br and .gz sidecars that decode to app_bg.wasm and app.js', async () => {
  const dir = bundle()
  try {
    const rows = await measure(dir)
    assert.deepEqual(
      rows.map((r) => [r.name, r.raw]),
      [
        ['app_bg.wasm', 100_000],
        ['app.js', 900]
      ]
    )
    for (const r of rows) {
      const bytes = readFileSync(join(dir, r.name))
      const br = readFileSync(join(dir, `${r.name}.br`))
      const gz = readFileSync(join(dir, `${r.name}.gz`))
      assert.deepEqual([br.length, gz.length], [r.br, r.gz])
      assert.deepEqual(zlib.brotliDecompressSync(br), bytes)
      assert.deepEqual(zlib.gunzipSync(gz), bytes)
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
