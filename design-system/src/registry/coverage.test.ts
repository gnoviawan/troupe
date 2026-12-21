import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

const ROOT = join(import.meta.dirname, '..', '..', '..')
const UI = join(ROOT, 'src', 'renderer', 'components', 'ui')
const CANVAS = join(ROOT, 'design-system', 'src')

function sources(dir: string): string[] {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter(
      (entry) => entry.isFile() && /\.tsx?$/.test(entry.name) && !entry.name.includes('.test.')
    )
    .map((entry) => readFileSync(join(entry.parentPath, entry.name), 'utf8'))
}

/** Every module in components/ui except tests and hooks (`use-*`). */
function primitives(): string[] {
  return readdirSync(UI)
    .filter((name) => /\.tsx?$/.test(name) && !name.includes('.test.') && !name.startsWith('use-'))
    .map((name) => name.replace(/\.tsx?$/, ''))
}

describe('design-system canvas', () => {
  it('imports every primitive in components/ui', () => {
    // The compare page is a review aid, not coverage.
    const text = sources(join(CANVAS, 'previews'))
      .concat(sources(join(CANVAS, 'canvas')))
      .join('\n')
    const missing = primitives().filter((name) => !text.includes(`'@/components/ui/${name}'`))
    expect(missing, 'add a preview for each primitive to design-system/src/previews').toEqual([])
  })
})
