/**
 * How the composer's slash and mention menus match a row against the typed
 * filter. Shared so both menus rank the same way the command palette does.
 */
import { defaultFilter } from 'cmdk'

export interface MatchFields {
  names: (string | null | undefined)[]
  details: (string | null | undefined)[]
}

/**
 * Rank one menu row against the trimmed filter. `null` drops the row. A fuzzy
 * hit on a name scores above 0 (cmdk's command-score, as in the command
 * palette). A plain substring hit on a detail scores 0, below every name hit.
 * An empty filter keeps every row at 0, so the original order stands.
 */
export function scoreFields(filter: string, { names, details }: MatchFields): number | null {
  if (!filter) return 0
  const nameScore = Math.max(0, ...names.map((name) => (name ? defaultFilter(name, filter) : 0)))
  if (nameScore > 0) return nameScore
  const lower = filter.toLowerCase()
  return details.some((detail) => (detail ?? '').toLowerCase().includes(lower)) ? 0 : null
}

export interface Scored<T> {
  value: T
  score: number
}

/** The entries that match the trimmed filter, best first, ties in list order. */
export function rankByFields<T>(
  entries: readonly T[],
  filter: string,
  fields: (entry: T) => MatchFields
): Scored<T>[] {
  const scored = entries.flatMap((value) => {
    const score = scoreFields(filter, fields(value))
    return score === null ? [] : [{ value, score }]
  })
  return scored.sort((a, b) => b.score - a.score)
}

/** The values best first, ties in list order. */
export function bestFirst<T>(scored: Scored<T>[]): T[] {
  return [...scored].sort((a, b) => b.score - a.score).map((s) => s.value)
}
