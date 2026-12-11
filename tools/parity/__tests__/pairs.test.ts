import { describe, expect, test } from 'bun:test'
import { copyFileSync, existsSync, mkdtempSync, utimesSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { writePairs } from '../lanes/pairs'

const FRAME = path.join(import.meta.dir, '../fixtures/frame-a.png')

function frames(): string {
  const root = mkdtempSync(path.join(tmpdir(), 'parity-pairs-'))
  copyFileSync(FRAME, path.join(root, 'react-step.png'))
  copyFileSync(FRAME, path.join(root, 'rune-step.png'))
  return root
}

describe('writePairs', () => {
  test('pairs a React frame with its Rune frame', () => {
    const root = frames()
    writePairs(root)
    expect(existsSync(path.join(root, 'pair-step.png'))).toBe(true)
  })

  test('never pairs a frame left by an earlier run', () => {
    const root = frames()
    const earlier = new Date(Date.now() - 60_000)
    utimesSync(path.join(root, 'react-step.png'), earlier, earlier)
    writePairs(root, Date.now() - 1_000)
    expect(existsSync(path.join(root, 'pair-step.png'))).toBe(false)
  })
})
