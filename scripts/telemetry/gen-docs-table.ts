// Renders the "What Troupe sends" event table from the blessed catalog
// (`infra/telemetry/src/catalog.json`, written by the host's catalog test).
//
//   bun scripts/telemetry/gen-docs-table.ts                  print the table
//   bun scripts/telemetry/gen-docs-table.ts --write <doc>    replace it between the markers
//   bun scripts/telemetry/gen-docs-table.ts --check <doc>    fail when the doc is stale

import { readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export type PropertyType = string | readonly string[]
export type Catalog = Record<string, Record<string, PropertyType>>

export const START_MARKER = '<!-- telemetry-events:start -->'
export const END_MARKER = '<!-- telemetry-events:end -->'

const SYSTEM_PREFIX = '$'

function describeType(type: PropertyType): string {
  return typeof type === 'string'
    ? type
    : `one of ${type.map((value) => `\`${value}\``).join(', ')}`
}

export function renderTable(catalog: Catalog): string {
  const rows = Object.keys(catalog)
    .sort()
    .map((event) => {
      const keys = Object.keys(catalog[event])
        .filter((key) => !key.startsWith(SYSTEM_PREFIX))
        .sort()
      const properties =
        keys.length === 0
          ? 'none'
          : keys.map((key) => `\`${key}\` (${describeType(catalog[event][key])})`).join(', ')
      return `| \`${event}\` | ${properties} |`
    })
  return [
    '| Event | Properties |',
    '| --- | --- |',
    ...rows,
    '',
    'Every event also sets `$process_person_profile: false`, so no person profile is ever created.'
  ].join('\n')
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
  const catalogPath = flag('--catalog') ?? join(repoRoot, 'infra/telemetry/src/catalog.json')
  const table = renderTable(JSON.parse(readFileSync(catalogPath, 'utf-8')) as Catalog)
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
