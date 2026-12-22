import type { Catalog, PropertyType } from './gen-docs-table'

export interface QueryNames {
  events: string[]
  properties: string[]
  comparedValues: [property: string, value: string][]
}

const matches = (text: string, pattern: RegExp): string[][] =>
  [...text.matchAll(pattern)].map((match) => match.slice(1))
const unique = (names: string[]): string[] => [...new Set(names)].sort()

export function namesIn(sql: string): QueryNames {
  const code = sql.replace(/--.*$/gm, '')
  const single = matches(code, /\bevent\s*!?=\s*'([^']*)'/g).flat()
  const listed = matches(code, /\bevent\s+(?:NOT\s+)?IN\s*\(([^)]*)\)/gi).flatMap(([list]) =>
    matches(list, /'([^']*)'/g).flat()
  )
  return {
    events: unique([...single, ...listed]),
    properties: unique(matches(code, /\bproperties\.(\$?\w+)/g).flat()),
    comparedValues: matches(code, /\bproperties\.(\$?\w+)\s*=\s*'([^']*)'/g).map(
      ([property, value]) => [property, value]
    )
  }
}

const accepts = (type: PropertyType, value: string): boolean =>
  typeof type === 'string' || ('list' in type ? type.list : type).includes(value)

/** Every name in the query that the catalog does not have. An empty list means the query is fine. */
export function catalogProblems(sql: string, catalog: Catalog): string[] {
  const { events, properties, comparedValues } = namesIn(sql)
  const problems: string[] = []
  if (events.length === 0) problems.push('names no event')
  if (/\bproperties\b(?!\.\$?\w)/.test(sql.replace(/--.*$/gm, ''))) {
    problems.push('reads properties without naming one')
  }
  problems.push(
    ...events.filter((event) => !catalog[event]).map((event) => `unknown event ${event}`)
  )
  const typesOf = (property: string): PropertyType[] =>
    events.flatMap((event) => {
      const type = catalog[event]?.[property]
      return type === undefined ? [] : [type]
    })
  problems.push(
    ...properties
      .filter((property) => typesOf(property).length === 0)
      .map((property) => `unknown property ${property}`)
  )
  problems.push(
    ...comparedValues
      .filter(([property, value]) => {
        const types = typesOf(property)
        return types.length > 0 && !types.some((type) => accepts(type, value))
      })
      .map(([property, value]) => `${property} is never ${value}`)
  )
  return problems
}
