#!/usr/bin/env bun
/**
 * Generates core/design/.../TroupeColors.kt from the PWA's runtime theme dump.
 *
 *   bun apps/android/tools/design-tokens/gen-colors.ts            # TSV -> Kotlin
 *   bun apps/android/tools/design-tokens/gen-colors.ts --extract <ui-spec.md>
 *                                                                 # spec -> TSV, then Kotlin
 *
 * Input: runtime-theme.tsv (committed), one row per CSS variable as the
 * running `applyColorTheme('termul')` / `applyColorTheme('termul-light')`
 * leave it on <html style> (dark raw, light raw, and the spec's hex columns).
 * `--extract` rebuilds the TSV from the "Full runtime dump" table of the UI
 * spec. Every row whose value resolves to one colour becomes a TroupeColors
 * field; shadows and plain numbers are skipped (shadows live in Shadows.kt).
 * Where the spec gives a hex, the resolved colour must match it to 1/255.
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const HERE = dirname(new URL(import.meta.url).pathname)
const TSV = join(HERE, 'runtime-theme.tsv')
const OUT = join(
  HERE,
  '../../core/design/src/commonMain/kotlin/dev/usetroupe/android/core/design/TroupeColors.kt'
)

type Appearance = 'dark' | 'light'
interface Row {
  token: string
  dark: string
  darkHex: string
  light: string
  lightHex: string
}

/**
 * Variables the components read that the runtime dump does not list: they are
 * declared once in index.css and derive from theme tokens.
 */
const DERIVED: Row[] = [
  {
    // index.css:473
    token: '--popover-edge',
    dark: 'color-mix(in oklab, oklch(var(--popover)), oklch(var(--foreground)) 19.5%)',
    darkHex: '',
    light: 'color-mix(in oklab, oklch(var(--popover)), oklch(var(--foreground)) 19.5%)',
    lightHex: ''
  },
  {
    // index.css:370 (dark), index.css:482 (light)
    token: '--rail-keycap',
    dark: 'oklch(var(--muted))',
    darkHex: '',
    light: 'color-mix(in oklab, oklch(var(--muted)), oklch(var(--foreground)) 6%)',
    lightHex: ''
  },
  ...(
    [
      // index.css:373-381; not overwritten per theme.
      ['--project-blue', '0.625 0.187 259.7'],
      ['--project-purple', '0.557 0.251 301.9'],
      ['--project-green', '0.72 0.192 149.5'],
      ['--project-yellow', '0.786 0.16 85.7'],
      ['--project-red', '0.636 0.209 25.4'],
      ['--project-cyan', '0.801 0.134 209.6'],
      ['--project-pink', '0.654 0.214 354.1'],
      ['--project-orange', '0.706 0.186 48.1'],
      ['--project-gray', '0.551 0.023 264.4']
    ] as const
  ).map(([token, raw]) => ({ token, dark: raw, darkHex: '', light: raw, lightHex: '' })),
  ...(
    [
      // index.css:383-396 and 519-525, the letter tile of a project somebody gave a colour.
      ['--project-avatar-foreground', '1 0 0', '1 0 0'],
      ['--project-avatar-purple', '0.36 0.15 301.9', '0.52 0.22 301.9'],
      ['--project-avatar-green', '0.43 0.1 149.5', '0.64 0.16 149.5'],
      ['--project-avatar-yellow', '0.46 0.065 85.7', '0.76 0.15 85.7'],
      ['--project-avatar-red', '0.39 0.12 25.4', '0.59 0.2 25.4'],
      ['--project-avatar-cyan', '0.43 0.075 209.6', '0.63 0.12 209.6'],
      ['--project-avatar-pink', '0.45 0.13 354.1', '0.63 0.21 354.1'],
      ['--project-avatar-orange', '0.42 0.085 48.1', '0.68 0.17 48.1']
    ] as const
  ).map(([token, dark, light]) => ({ token, dark, darkHex: '', light, lightHex: '' }))
]

// ---- colour maths (OKLCH / OKLab <-> sRGB, Björn Ottosson's matrices) ----

interface Rgba {
  r: number
  g: number
  b: number
  a: number
}

const toLinear = (c: number): number => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
const fromLinear = (c: number): number =>
  c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055

function oklabToRgb(L: number, A: number, B: number): [number, number, number] {
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3
  const r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s
  const g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s
  const b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s
  const clamp = (v: number): number => Math.min(1, Math.max(0, fromLinear(v)))
  return [clamp(r), clamp(g), clamp(b)]
}

function rgbToOklab({ r, g, b }: Rgba): [number, number, number] {
  const lr = toLinear(r)
  const lg = toLinear(g)
  const lb = toLinear(b)
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb)
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb)
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb)
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
  ]
}

function oklch(l: number, c: number, h: number, a = 1): Rgba {
  const rad = (h * Math.PI) / 180
  const [r, g, b] = oklabToRgb(l, c * Math.cos(rad), c * Math.sin(rad))
  return { r, g, b, a }
}

function hex(value: string): Rgba {
  const h = value.replace('#', '')
  const byte = (i: number): number => Number.parseInt(h.slice(i, i + 2), 16) / 255
  if (h.length === 6) return { r: byte(0), g: byte(2), b: byte(4), a: 1 }
  if (h.length === 8) return { r: byte(0), g: byte(2), b: byte(4), a: byte(6) }
  throw new Error(`bad hex ${value}`)
}

/** color-mix(in oklab, A, B p%) for opaque colours. */
function mixOklab(a: Rgba, b: Rgba, weightB: number): Rgba {
  const la = rgbToOklab(a)
  const lb = rgbToOklab(b)
  const mix = la.map((v, i) => v * (1 - weightB) + lb[i] * weightB) as [number, number, number]
  const [r, g, bb] = oklabToRgb(...mix)
  return { r, g, b: bb, a: a.a * (1 - weightB) + b.a * weightB }
}

const byte = (v: number): number => Math.round(Math.min(1, Math.max(0, v)) * 255)

function argb(c: Rgba): string {
  return [c.a, c.r, c.g, c.b]
    .map((v) => byte(v).toString(16).padStart(2, '0'))
    .join('')
    .toUpperCase()
}

// ---- resolving a raw CSS value ----

/** Split on top-level commas (not inside parentheses). */
function splitArgs(s: string): string[] {
  const out: string[] = []
  let depth = 0
  let start = 0
  for (let i = 0; i < s.length; i++) {
    if (s[i] === '(') depth++
    else if (s[i] === ')') depth--
    else if (s[i] === ',' && depth === 0) {
      out.push(s.slice(start, i).trim())
      start = i + 1
    }
  }
  out.push(s.slice(start).trim())
  return out
}

function resolver(rows: Map<string, Row>, appearance: Appearance) {
  const raw = (token: string): string => {
    const row = rows.get(token)
    if (!row) throw new Error(`unknown token ${token}`)
    return appearance === 'dark' ? row.dark : row.light
  }

  /** "L C H" components behind `oklch(var(--x))`. */
  const components = (value: string): [number, number, number] | null => {
    const v = value.trim()
    const ref = v.match(/^var\((--[\w-]+)\)$/)
    if (ref) return components(raw(ref[1]))
    const nums = v.split(/\s+/).map(Number)
    return nums.length === 3 && nums.every(Number.isFinite)
      ? (nums as [number, number, number])
      : null
  }

  const resolve = (value: string): Rgba | null => {
    const v = value.trim()
    const triple = components(v)
    if (triple && !v.startsWith('var(')) return oklch(...triple)
    if (/^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(v)) return hex(v)
    const ref = v.match(/^var\((--[\w-]+)\)$/)
    if (ref) return resolve(raw(ref[1]))
    const fn = v.match(/^oklch\((.*)\)$/)
    if (fn) {
      const [body, alpha] = fn[1].split('/').map((p) => p.trim())
      const c = components(body)
      if (!c) return null
      return oklch(...c, alpha === undefined ? 1 : Number(alpha))
    }
    const mix = v.match(/^color-mix\(in oklab,(.*)\)$/)
    if (mix) {
      const [a, bWithWeight] = splitArgs(mix[1])
      const m = bWithWeight.match(/^(.*)\s+([\d.]+)%$/)
      if (!m) return null
      const ca = resolve(a)
      const cb = resolve(m[1])
      return ca && cb ? mixOklab(ca, cb, Number(m[2]) / 100) : null
    }
    return null
  }
  return resolve
}

// ---- TSV in, Kotlin out ----

function extractFromSpec(specPath: string): void {
  const md = readFileSync(specPath, 'utf8')
  const start = md.indexOf('| Token | Dark (raw) | Dark hex | Light (raw) | Light hex |')
  if (start < 0) throw new Error('runtime dump table not found in spec')
  const lines = md.slice(start).split('\n').slice(2)
  const rows: string[] = ['token\tdark\tdarkHex\tlight\tlightHex']
  for (const line of lines) {
    if (!line.startsWith('|')) break
    const cells = line
      .split('|')
      .slice(1, -1)
      .map((c) => c.trim().replace(/^`|`$/g, ''))
    if (cells.length !== 5) throw new Error(`bad row: ${line}`)
    rows.push(cells.join('\t'))
  }
  writeFileSync(TSV, `${rows.join('\n')}\n`)
  console.log(`extracted ${rows.length - 1} variables -> ${TSV}`)
}

function readRows(): Row[] {
  const [, ...lines] = readFileSync(TSV, 'utf8').trimEnd().split('\n')
  return lines.map((line) => {
    const [token, dark, darkHex, light, lightHex] = line.split('\t')
    return { token, dark, darkHex, light, lightHex }
  })
}

const camel = (token: string): string =>
  token.replace(/^--/, '').replace(/-([a-z0-9])/g, (_, c: string) => c.toUpperCase())

function generate(): void {
  const dumped = readRows()
  const all = [...dumped, ...DERIVED]
  const rows = new Map(all.map((r) => [r.token, r]))
  const dark = resolver(rows, 'dark')
  const light = resolver(rows, 'light')

  const fields: { name: string; token: string; dark: string; light: string }[] = []
  for (const row of all) {
    if (row.token.startsWith('__')) continue
    const d = dark(row.dark)
    const l = light(row.light)
    if (!d || !l) continue // shadows, alphas, opacity
    for (const [label, c, expected] of [
      ['dark', d, row.darkHex],
      ['light', l, row.lightHex]
    ] as const) {
      if (!expected) continue
      const want = hex(expected)
      const off = Math.max(
        ...(['r', 'g', 'b'] as const).map((k) => Math.abs(byte(c[k]) - byte(want[k])))
      )
      if (off > 1)
        throw new Error(`${row.token} ${label}: resolved #${argb(c)} vs spec ${expected}`)
    }
    fields.push({ name: camel(row.token), token: row.token, dark: argb(d), light: argb(l) })
  }

  const kt = `// GENERATED by apps/android/tools/design-tokens/gen-colors.ts from runtime-theme.tsv.
// Do not edit by hand: change the input and rerun the generator.
package dev.usetroupe.android.core.design

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/**
 * Every colour token of the PWA theme (${fields.length} tokens), as the running
 * \`applyColorTheme('termul')\` (dark) and \`applyColorTheme('termul-light')\` (light)
 * resolve them. Alpha modifiers (\`bg-foreground/10\`) stay at the call site:
 * \`colors.foreground.copy(alpha = 0.10f)\`.
 */
@Immutable
data class TroupeColors(
    val isDark: Boolean,
${fields.map((f) => `    /** \`${f.token}\` */\n    val ${f.name}: Color,`).join('\n')}
) {
    /** Every token as (name, colour), in theme order: the gallery and lookups by name. */
    fun tokens(): List<Pair<String, Color>> = listOf(
${fields.map((f) => `        "${f.name}" to ${f.name},`).join('\n')}
    )

    companion object {
        /** Troupe dark (\`termul\`), the default appearance. */
        val Dark: TroupeColors = TroupeColors(
            isDark = true,
${fields.map((f) => `            ${f.name} = Color(0x${f.dark}),`).join('\n')}
        )

        /** Troupe light (\`termul-light\`). */
        val Light: TroupeColors = TroupeColors(
            isDark = false,
${fields.map((f) => `            ${f.name} = Color(0x${f.light}),`).join('\n')}
        )
    }
}
`
  writeFileSync(OUT, kt)
  console.log(`wrote ${fields.length} colour tokens (${dumped.length} dumped variables) -> ${OUT}`)
}

const args = process.argv.slice(2)
if (args[0] === '--extract') {
  if (!args[1]) throw new Error('usage: --extract <ui-spec.md>')
  extractFromSpec(args[1])
}
generate()
