import { cn } from '@/lib/utils'
import type { Project, ProjectColor } from '@/types/project'

export interface ProjectIconProps {
  /** Only the fields the glyph draws: the settings preview passes its draft name and color. */
  project: Pick<Project, 'name' | 'color' | 'icon'>
  /** Square edge in px — the identity glyph sits at 13–18 px across surfaces (40 px in settings). */
  size?: number
  className?: string
}

const segmenter =
  typeof Intl !== 'undefined' && 'Segmenter' in Intl
    ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
    : null

/** The monogram: the first grapheme of the name, upper-cased; `?` for an empty name. */
export function projectMonogram(name: string): string {
  const trimmed = name.trim()
  if (!trimmed) return '?'
  const first = segmenter
    ? (segmenter.segment(trimmed)[Symbol.iterator]().next().value?.segment ?? '')
    : (Array.from(trimmed)[0] ?? '')
  return first.toUpperCase() || '?'
}

/** The letter's size for a tile edge: 11 px on the 16 px tile, never below 8 px. */
function letterSize(size: number): number {
  return Math.max(8, Math.round((size * 11) / 16))
}

/**
 * The colors that tint the letter tile (`--project-avatar-*`). Every project
 * starts out blue, so blue says nothing was picked and stays neutral, as do gray
 * and any color name this list does not know.
 */
const TINTS: readonly ProjectColor[] = [
  'purple',
  'green',
  'yellow',
  'red',
  'cyan',
  'pink',
  'orange'
]

/**
 * Per-project identity glyph (spec-project-icon). The `.project-avatar` tile
 * (index.css) is a fixed square with 4 px corners: a neutral face, a soft glaze
 * from the top and a 0.5 px rim that fades downward, over the first grapheme of
 * the name. A color picked for the project tints the letter tile. With an icon
 * (`project.icon.dataUri`, a `data:` payload, CSP-safe — resolved by the host or
 * uploaded in Project settings) the image covers the face under the same glaze
 * and rim, never the project color.
 *
 * Decorative inside rows that already carry the project name as text, so it is
 * `aria-hidden`, takes no pointer events and cannot be selected or dragged.
 */
export function ProjectIcon({ project, size = 16, className }: ProjectIconProps) {
  const dataUri = project.icon?.dataUri
  const tinted = !dataUri && TINTS.includes(project.color)
  return (
    <span
      aria-hidden="true"
      data-project-color={project.color}
      data-has-image={dataUri ? '' : undefined}
      data-tinted={tinted ? '' : undefined}
      style={{ width: size, height: size, fontSize: dataUri ? undefined : letterSize(size) }}
      className={cn('project-avatar', className)}
    >
      {dataUri ? (
        <img
          src={dataUri}
          alt=""
          width={size}
          height={size}
          draggable={false}
          className="project-avatar-image"
        />
      ) : (
        projectMonogram(project.name)
      )}
    </span>
  )
}
