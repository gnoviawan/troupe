import { readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export type PropertyType = string | readonly string[] | { readonly list: readonly string[] }
export type Catalog = Record<string, Record<string, PropertyType>>
export type EventDocs = Record<string, { tier: string; sent_when: string }>

export const START_MARKER = '{/* telemetry-events:start */}'
export const END_MARKER = '{/* telemetry-events:end */}'

const SYSTEM_PREFIX = '$'
const STRUCTURED_TYPES: Record<string, string> = {
  exception_list: 'error message and stack trace',
  debug_images: 'build ID, memory address and size of the crashed program'
}
const MAX_LISTED_CHOICES = 9
/** Ranges such as `opens_200_400ms` and `opens_1000_2000ms` list from low to high. */
const byNumberThenName = new Intl.Collator('en', { numeric: true }).compare

function structuredText(type: PropertyType): string | undefined {
  return typeof type === 'string' ? STRUCTURED_TYPES[type] : undefined
}

function describeProperty(key: string, type: PropertyType): string {
  const structured = structuredText(type)
  if (structured) return `\`${key}\` (${structured})`
  if (typeof type === 'string' || 'list' in type) return `\`${key}\``
  if (type.length > MAX_LISTED_CHOICES) return `\`${key}\` (one of ${type.length} fixed values)`
  const values = type.map((value) => `\`${value}\``)
  const last = values.pop()
  const choices = values.length === 0 ? last : `${values.join(', ')} or ${last}`
  return `\`${key}\` (${choices})`
}

export function renderTable(catalog: Catalog, docs: EventDocs): string {
  const events = Object.keys(catalog).sort()
  const undocumented = events.filter((event) => !docs[event])
  const unknown = Object.keys(docs).filter((event) => !catalog[event])
  if (undocumented.length > 0 || unknown.length > 0) {
    throw new Error(
      `catalog.json and event-docs.json disagree: missing docs [${undocumented.join(', ')}], unknown docs [${unknown.join(', ')}]`
    )
  }
  const rows = events.map((event) => {
    const keys = Object.keys(catalog[event])
      .filter((key) => !key.startsWith(SYSTEM_PREFIX) || structuredText(catalog[event][key]))
      .sort(byNumberThenName)
    const properties =
      keys.length === 0
        ? 'None'
        : keys.map((key) => describeProperty(key, catalog[event][key])).join(', ')
    const { tier, sent_when } = docs[event]
    return `| \`${event}\` | ${tier} | ${sent_when} | ${properties} |`
  })
  return ['| Event | Tier | Sent when | Properties |', '| --- | --- | --- | --- |', ...rows].join(
    '\n'
  )
}

export function replaceBetweenMarkers(doc: string, table: string): string {
  const start = doc.indexOf(START_MARKER)
  const end = doc.indexOf(END_MARKER)
  if (start === -1 || end === -1 || end < start) {
    throw new Error(`the doc needs ${START_MARKER} and ${END_MARKER}, in that order`)
  }
  return `${doc.slice(0, start + START_MARKER.length)}\n\n${table}\n\n${doc.slice(end)}`
}

const repoRoot = resolve(fileURLToPath(import.meta.url), '..', '..', '..')

function main(argv: string[]): number {
  const flag = (name: string): string | undefined => {
    const index = argv.indexOf(name)
    return index === -1 ? undefined : argv[index + 1]
  }
  const readJson = <T>(path: string): T => JSON.parse(readFileSync(path, 'utf-8')) as T
  const catalog = readJson<Catalog>(
    flag('--catalog') ?? join(repoRoot, 'infra/telemetry/src/catalog.json')
  )
  const docs = readJson<EventDocs>(
    flag('--docs') ?? join(repoRoot, 'scripts/telemetry/event-docs.json')
  )
  const table = renderTable(catalog, docs)
  const write = flag('--write')
  const check = flag('--check')
  const target = write ?? check
  if (!target) {
    console.log(table)
    return 0
  }
  const doc = readFileSync(target, 'utf-8')
  const next = replaceBetweenMarkers(doc, table)
  if (check) {
    if (next === doc) return 0
    console.error(
      `${target} is stale. Run: bun scripts/telemetry/gen-docs-table.ts --write ${target}`
    )
    return 1
  }
  writeFileSync(target, next)
  return 0
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(main(process.argv.slice(2)))
}
