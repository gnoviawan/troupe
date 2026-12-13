#!/usr/bin/env node
// Writes Brotli and gzip copies of a troupe-web bundle's app_bg.wasm and app.js beside them
// (<file>.br, <file>.gz), so the server can send them as they are instead of compressing per
// request. Prints the raw, gzip and Brotli sizes and appends the table to the GitHub job
// summary when one is set.
//   node scripts/rune/web-size.mjs <bundle dir>
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { promisify } from 'node:util'
import zlib from 'node:zlib'

const brotli = promisify(zlib.brotliCompress)
const gzip = promisify(zlib.gzip)

export const FILES = ['app_bg.wasm', 'app.js']

export async function compress(bytes) {
  const [br, gz] = await Promise.all([
    brotli(bytes, {
      params: {
        [zlib.constants.BROTLI_PARAM_QUALITY]: zlib.constants.BROTLI_MAX_QUALITY,
        [zlib.constants.BROTLI_PARAM_LGWIN]: zlib.constants.BROTLI_MAX_WINDOW_BITS,
        [zlib.constants.BROTLI_PARAM_SIZE_HINT]: bytes.length
      }
    }),
    gzip(bytes, { level: zlib.constants.Z_BEST_COMPRESSION })
  ])
  return { br, gz }
}

export async function measure(dir) {
  return Promise.all(
    FILES.map(async (name) => {
      const path = join(dir, name)
      const bytes = readFileSync(path)
      const { br, gz } = await compress(bytes)
      writeFileSync(`${path}.br`, br)
      writeFileSync(`${path}.gz`, gz)
      return { name, raw: bytes.length, gz: gz.length, br: br.length }
    })
  )
}

const mib = (n) => `${(n / 1024 / 1024).toFixed(2)} MiB`

export function table(rows) {
  const lines = ['| file | raw | gzip -9 | brotli -11 |', '| --- | ---: | ---: | ---: |']
  for (const r of rows) {
    lines.push(
      `| ${r.name} | ${r.raw} (${mib(r.raw)}) | ${r.gz} (${mib(r.gz)}) | ${r.br} (${mib(r.br)}) |`
    )
  }
  return `${lines.join('\n')}\n`
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const dir = process.argv[2]
  if (!dir) {
    console.error('usage: web-size.mjs <bundle dir>')
    process.exit(2)
  }
  const report = `### troupe-web size\n\n${table(await measure(dir))}`
  process.stdout.write(report)
  if (process.env.GITHUB_STEP_SUMMARY)
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${report}\n`)
}
