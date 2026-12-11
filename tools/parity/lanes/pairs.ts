import { existsSync, readdirSync, statSync } from 'node:fs'
import path from 'node:path'
import { blankImage, blit, readPng, writePng } from '../png'

/**
 * Pairs each `react-<step>.png` with its `rune-<step>.png`, React left. With `since` (ms), only
 * frames both written at or after it are paired, so a rerun of one client never pairs with a
 * frame left by an earlier run.
 */
export function writePairs(root: string, since?: number): void {
  const fresh = (file: string): boolean => since === undefined || statSync(file).mtimeMs >= since
  for (const file of readdirSync(root).filter((f) => f.startsWith('react-'))) {
    const other = path.join(root, file.replace(/^react-/, 'rune-'))
    if (!existsSync(other) || !fresh(path.join(root, file)) || !fresh(other)) continue
    const [a, b] = [readPng(path.join(root, file)), readPng(other)]
    const out = blankImage(a.width + 16 + b.width, Math.max(a.height, b.height), 255)
    blit(a, out, 0, 0, a.width, a.height, 0, 0)
    blit(b, out, 0, 0, b.width, b.height, a.width + 16, 0)
    writePng(path.join(root, file.replace(/^react-/, 'pair-')), out)
  }
}
