#!/usr/bin/env bun
/**
 * Generates core/design/.../TroupeIcons.kt: Compose ImageVectors for every
 * Hugeicons glyph the PWA exports from src/renderer/components/icons/index.tsx,
 * under the PWA's own export names (`Settings`, `X`, `ChevronRight` ...).
 *
 *   bun apps/android/tools/design-tokens/gen-icons.ts [<termul checkout>]
 *
 * The checkout (default /root/termul) must have node_modules installed; the
 * glyph data comes from @hugeicons/core-free-icons (Stroke Rounded, MIT).
 *
 * Rendering matches the PWA's HugeiconsIcon call: a 24 viewport, every element
 * gets stroke=currentColor at width 1.5 (the app always passes strokeWidth, so
 * filled outline paths are stroked too), caps and joins as the element says.
 */
import { existsSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const HERE = dirname(new URL(import.meta.url).pathname)
const ROOT = process.argv[2] ?? '/root/termul'
const INDEX = join(ROOT, 'src/renderer/components/icons/index.tsx')
const DATA = join(ROOT, 'node_modules/@hugeicons/core-free-icons/dist/esm/index.js')
const PKG = join(ROOT, 'node_modules/@hugeicons/core-free-icons/package.json')
const OUT = join(
  HERE,
  '../../core/design/src/commonMain/kotlin/dev/usetroupe/android/core/design/TroupeIcons.kt'
)

if (!existsSync(DATA)) throw new Error(`no Hugeicons data at ${DATA}; run bun install in ${ROOT}`)
const icons = (await import(DATA)) as Record<string, [string, Record<string, string>][]>
const version = (await Bun.file(PKG).json()).version as string
const src = await Bun.file(INDEX).text()

// `import { A, B as C } from '@hugeicons/core-free-icons'`: local name -> Hugeicons name.
const importBlock = src.slice(
  src.indexOf('import {') + 'import {'.length,
  src.indexOf("} from '@hugeicons/core-free-icons'")
)
const localToData = new Map<string, string>()
for (const part of importBlock.split(',')) {
  const [data, local] = part.trim().split(/\s+as\s+/)
  if (data) localToData.set(local ?? data, data)
}

// `export const Name = hugeIcon('Name', Local)` and `export const Alias = Name`.
const exports: { name: string; data: string }[] = []
for (const m of src.matchAll(/export const (\w+) = hugeIcon\('(\w+)', (\w+)\)/g)) {
  const data = localToData.get(m[3])
  if (!data) throw new Error(`${m[1]}: ${m[3]} is not imported from Hugeicons`)
  exports.push({ name: m[1], data })
}
const exported = new Set(exports.map((e) => e.name))
const aliases: { name: string; target: string }[] = []
for (const m of src.matchAll(/^export const (\w+) = (\w+)$/gm)) {
  if (exported.has(m[2]) || m[2] === 'Square') aliases.push({ name: m[1], target: m[2] })
}

interface PathSpec {
  d: string
  fill: boolean
  evenOdd: boolean
  cap: 'Round' | 'Butt' | 'Square'
  join: 'Round' | 'Miter' | 'Bevel'
}

const num = (v: number): string => Number(v.toFixed(4)).toString()

/** A circle as two arcs, after an optional `matrix(a b c d e f)` that must keep it a circle. */
function circlePath(a: Record<string, string>): string {
  let cx = Number(a.cx)
  let cy = Number(a.cy)
  let r = Number(a.r)
  if (a.transform) {
    const m = a.transform.match(/^matrix\(([^)]+)\)$/)
    if (!m) throw new Error(`unsupported transform ${a.transform}`)
    const [ma, mb, mc, md, me, mf] = m[1]
      .trim()
      .split(/[\s,]+/)
      .map(Number)
    const det = ma * md - mb * mc
    if (Math.abs(ma * mc + mb * md) > 1e-6 || Math.abs(ma * ma + mb * mb - Math.abs(det)) > 1e-6) {
      throw new Error(`transform ${a.transform} does not keep a circle round`)
    }
    ;[cx, cy] = [ma * cx + mc * cy + me, mb * cx + md * cy + mf]
    r *= Math.sqrt(Math.abs(det))
  }
  return `M${num(cx - r)} ${num(cy)}A${num(r)} ${num(r)} 0 1 0 ${num(cx + r)} ${num(cy)}A${num(r)} ${num(r)} 0 1 0 ${num(cx - r)} ${num(cy)}Z`
}

function toPaths(dataName: string): PathSpec[] {
  const glyph = icons[dataName]
  if (!glyph) throw new Error(`Hugeicons has no ${dataName}`)
  return glyph.map(([tag, a]) => {
    const d = tag === 'path' ? a.d : tag === 'circle' ? circlePath(a) : null
    if (!d) throw new Error(`${dataName}: unsupported element <${tag}>`)
    if (tag === 'path' && a.transform) throw new Error(`${dataName}: transformed path`)
    const cap =
      a.strokeLinecap === 'round' ? 'Round' : a.strokeLinecap === 'square' ? 'Square' : 'Butt'
    const join =
      a.strokeLinejoin === 'round' ? 'Round' : a.strokeLinejoin === 'bevel' ? 'Bevel' : 'Miter'
    return { d, fill: a.fill === 'currentColor', evenOdd: a.fillRule === 'evenodd', cap, join }
  })
}

const pathCall = (p: PathSpec): string =>
  `        p("${p.d}", ${[
    p.fill ? 'fill = true' : null,
    p.evenOdd ? 'evenOdd = true' : null,
    p.cap !== 'Round' ? `cap = StrokeCap.${p.cap}` : null,
    p.join !== 'Round' ? `join = StrokeJoin.${p.join}` : null
  ]
    .filter(Boolean)
    .join(', ')})`.replace(', )', ')')

const body = exports
  .map(
    ({ name, data }) =>
      `    /** Web \`${name}\` = Hugeicons \`${data}\`. */\n    val ${name}: ImageVector by lazy {\n      icon(\n        "${name}",\n${toPaths(data).map(pathCall).join(',\n')},\n      )\n    }`
  )
  .join('\n\n')

const kt = `// GENERATED by apps/android/tools/design-tokens/gen-icons.ts from
// @hugeicons/core-free-icons ${version} (MIT) and src/renderer/components/icons/index.tsx.
// Do not edit by hand: rerun the generator.
@file:Suppress("ktlint", "LargeClass")

package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Hugeicons free, Stroke Rounded, under the PWA's names (${exports.length} glyphs, ${aliases.length} aliases,
 * plus the custom Stop square). 24 viewport, stroke 1.5; tint with \`Icon(tint = ...)\`.
 */
@Suppress("MemberVisibilityCanBePrivate")
object TroupeIcons {
    private class P(
        val d: String,
        val fill: Boolean = false,
        val evenOdd: Boolean = false,
        val cap: StrokeCap = StrokeCap.Round,
        val join: StrokeJoin = StrokeJoin.Round,
    )

    private fun p(
        d: String,
        fill: Boolean = false,
        evenOdd: Boolean = false,
        cap: StrokeCap = StrokeCap.Round,
        join: StrokeJoin = StrokeJoin.Round,
    ) = P(d, fill, evenOdd, cap, join)

    private val ink = SolidColor(Color.Black)

    private fun icon(name: String, vararg paths: P): ImageVector =
        ImageVector.Builder(
            name = name,
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            for (path in paths) {
                addPath(
                    pathData = addPathNodes(path.d),
                    pathFillType = if (path.evenOdd) PathFillType.EvenOdd else PathFillType.NonZero,
                    fill = if (path.fill) ink else null,
                    stroke = ink,
                    strokeLineWidth = 1.5f,
                    strokeLineCap = path.cap,
                    strokeLineJoin = path.join,
                )
            }
        }.build()

${body}

    /** Web \`Square\`: the stop button's glyph, a 16x16 square with radius 1 (icons/index.tsx). */
    val Square: ImageVector by lazy {
      icon("Square", p("M5 4H19A1 1 0 0 1 20 5V19A1 1 0 0 1 19 20H5A1 1 0 0 1 4 19V5A1 1 0 0 1 5 4Z"))
    }

    /** The composer's Stop glyph (same as \`Square\`). */
    val Stop: ImageVector get() = Square

${aliases.map((a) => `    val ${a.name}: ImageVector get() = ${a.target}`).join('\n')}

    /** Web name -> glyph, for the gallery and lookups by name. */
    val byName: Map<String, () -> ImageVector> = linkedMapOf(
${[...exports.map((e) => e.name), 'Square'].map((n) => `        "${n}" to { ${n} },`).join('\n')}
    )
}
`
writeFileSync(OUT, kt)
console.log(`wrote ${exports.length} icons + ${aliases.length} aliases -> ${OUT}`)
