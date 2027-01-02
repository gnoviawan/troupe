#!/usr/bin/env node
// Writes a Brotli copy of a troupe-web bundle's app.js and of each wasm module (app_bg.wasm and
// the highlights, mermaid and spell modules Rune loads on demand) beside it (<file>.br), which
// troupe-server sends as is to every browser that accepts br. It writes no gzip copy:
// troupe-server embeds this folder, and a .gz of the wasm would add about 13 MB to its binary
// for the plain-HTTP clients its compression layer already gzips for. Run it after the last
// step that changes these files, since the server sends a copy even when it is older. Prints
// the raw, gzip and Brotli sizes, appends the table to the GitHub job summary when one is set,
// and fails when app_bg.wasm is over its budget.
//   node scripts/rune/web-size.mjs <bundle dir>
import { appendFileSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { promisify } from 'node:util'
import zlib from 'node:zlib'

const brotli = promisify(zlib.brotliCompress)
const gzip = promisify(zlib.gzip)

export function bundleFiles(dir) {
  return readdirSync(dir)
    .filter((name) => name === 'app.js' || name.endsWith('.wasm'))
    .sort()
}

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
    bundleFiles(dir).map(async (name) => {
      const path = join(dir, name)
      const bytes = readFileSync(path)
      const { br, gz } = await compress(bytes)
      writeFileSync(`${path}.br`, br)
      rmSync(`${path}.gz`, { force: true })
      return { name, raw: bytes.length, gz: gz.length, br: br.length }
    })
  )
}

// 10% over the 47,709,536 B raw and 12,170,632 B Brotli measured in #3269 at Rune 6e57ad7,
// opt-level s. Raise it in the PR that grows the bundle. The raw one went up from 52,500,000 B when
// chat cards (1.9 MB) and Crew (3.0 MB) met in one bundle, the Brotli one from 13,400,000 B when
// Crew with a chat for each place came to 13,392,459 B. Both went up when Crew with skills, jobs that
// go on until they are done and the check of an address came to 55,075,068 B and 13,659,706 B. The raw
// one went up again when Crew with a group's routines and replies came to 56,088,518 B, and the Brotli
// one when Crew with groups that answer by role and with projects came to 14,014,297 B. The raw one
// went up when the Claude cards and forks of #4241 met Crew and came to 57,009,709 B.
export const BUDGET = { name: 'app_bg.wasm', raw: 58_000_000, br: 14_300_000 }

export function overBudget(rows, budget = BUDGET) {
  const row = rows.find((r) => r.name === budget.name)
  const over = []
  if (row.raw > budget.raw)
    over.push(`${budget.name} is ${row.raw} B raw, over its ${budget.raw} B budget`)
  if (row.br > budget.br)
    over.push(`${budget.name} is ${row.br} B as Brotli, over its ${budget.br} B budget`)
  return over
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
  const rows = await measure(dir)
  const report = `### troupe-web size\n\n${table(rows)}`
  process.stdout.write(report)
  if (process.env.GITHUB_STEP_SUMMARY)
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${report}\n`)
  const over = overBudget(rows)
  for (const message of over) console.error(`::error::${message} (scripts/rune/web-size.mjs)`)
  if (over.length) process.exit(1)
}
