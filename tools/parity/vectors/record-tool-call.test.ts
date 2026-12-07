import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { OUT_DIR, sourceHash, sourcesOutsideWorkflow } from './record'
import { jsonCases, recordJson, recordToolCall, toolCallCases, toolCallSources } from './tool-call'

// Rewrite `out/tool-call/` with
//   RECORD_VECTORS=1 bun run test tools/parity/vectors

const DIR = join(OUT_DIR, 'tool-call')
const FILE = join(DIR, 'tool-call.json')

describe('tool call row vectors', () => {
  it('match what the tool call row shows today', () => {
    for (const file of ['parity-vectors.yml', 'rune.yml'] as const) {
      expect(sourcesOutsideWorkflow(toolCallSources, file), `${file} paths`).toEqual([])
    }
    const recorded = {
      sources: Object.fromEntries(toolCallSources.map((path) => [path, sourceHash(path)])),
      calls: toolCallCases.map(recordToolCall),
      json: jsonCases.map(recordJson)
    }
    const text = `${JSON.stringify(recorded, null, 1)}\n`
    if (process.env.RECORD_VECTORS === '1') {
      mkdirSync(DIR, { recursive: true })
      writeFileSync(FILE, text)
      return
    }
    expect(existsSync(FILE), `${FILE} is missing`).toBe(true)
    expect(readFileSync(FILE, 'utf8'), `${FILE} is stale: rerun with RECORD_VECTORS=1`).toBe(text)
  })
})
