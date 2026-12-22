/** The names of the properties that say which build a health event is about. The queries and the test
 * data both take them from here. */
export const HEALTH_FIELDS = {
  version: 'version',
  errorReports: 'error_reports'
} as const

const FRAGMENTS: Record<string, string> = {
  version: `ifNull(toString(properties.${HEALTH_FIELDS.version}), 'unknown')`,
  /** Sorts a column named `version` by number, without a suffix such as `-nightly`. `unknown` becomes 0
   * and comes last in a DESC order. */
  version_order:
    "arrayMap(part -> ifNull(toInt(extract(part, '^[0-9]+')), 0), arraySlice(splitByChar('.', version), 1, 3))",
  reports_on: `(event = 'app_started' AND toString(properties.${HEALTH_FIELDS.errorReports}) = 'true')`,
  is_panic:
    "JSONExtractString(ifNull(toString(properties.$exception_list), ''), 1, 'type') = 'panic'"
}

/** Replaces each `{{name}}` in a query, so that an expression used by several queries has one source. */
export function expandFragments(sql: string): string {
  return sql.replace(/\{\{(\w+)\}\}/g, (_, name: string) => {
    const fragment = FRAGMENTS[name]
    if (!fragment) throw new Error(`no SQL fragment is named ${name}`)
    return fragment
  })
}
