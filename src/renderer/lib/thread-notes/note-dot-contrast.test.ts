import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { contrastRatio, oklchComponentsToHex } from '@/lib/themes/color-utils'
import { TERMUL_LIGHT_CHROME } from '@/lib/themes/termul-light-chrome'

const css = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../../index.css'), 'utf8')

/** The declarations of the last `selector { ... }` block in index.css. */
function block(selector: string): string {
  const start = css.lastIndexOf(`${selector} {`)
  expect(start, `${selector} block`).toBeGreaterThan(-1)
  return css.slice(start, css.indexOf('\n}', start))
}

/** `--note-dot-<hue>` as "L C H" from a block, resolving `var(--note-<hue>)` through `:root`. */
function dotComponents(scope: string, hue: string): string {
  const own = new RegExp(`--note-dot-${hue}:\\s*([^;]+);`).exec(block(scope))?.[1]?.trim()
  const value =
    own ?? new RegExp(`--note-dot-${hue}:\\s*([^;]+);`).exec(block(':root'))?.[1]?.trim()
  expect(value, `--note-dot-${hue}`).toBeDefined()
  const alias = /^var\(--(note-[a-z]+)\)$/.exec(value as string)?.[1]
  if (!alias) return value as string
  const hueValue = new RegExp(`--${alias}:\\s*var\\(--(project-[a-z]+)\\)`).exec(
    block(':root')
  )?.[1]
  const project = new RegExp(`--${hueValue}:\\s*([0-9. ]+);`).exec(css)?.[1]
  expect(project, `--${hueValue}`).toBeDefined()
  return (project as string).trim()
}

const HUES = ['amber', 'emerald', 'blue', 'violet'] as const
/** Troupe Light's chat page and the raised card the Notes panel draws on. */
const SURFACES = [TERMUL_LIGHT_CHROME.background, TERMUL_LIGHT_CHROME.card]

describe('note dot contrast', () => {
  it.each(HUES)('the %s dot clears 3.5:1 on Troupe Light surfaces', (hue) => {
    const dot = oklchComponentsToHex(dotComponents(':root:not(.dark)', hue))
    for (const surface of SURFACES) {
      expect(contrastRatio(dot, surface), `${hue} ${dot} on ${surface}`).toBeGreaterThanOrEqual(3.5)
    }
  })

  it('keeps the dark dots on the identity hues', () => {
    // No dark override: the dot aliases the hue, so dark themes are unchanged.
    for (const hue of HUES) {
      expect(new RegExp(`--note-dot-${hue}:\\s*var\\(--note-${hue}\\)`).test(block(':root'))).toBe(
        true
      )
    }
  })

  it('leaves the tint hues alone so text over a highlight keeps its contrast', () => {
    expect(block(':root:not(.dark)')).not.toMatch(/--note-(amber|emerald|blue|violet):/)
  })
})
