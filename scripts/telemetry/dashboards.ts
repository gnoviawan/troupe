import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import catalog from '../../infra/telemetry/src/catalog.json'
import { expandFragments } from './fragments'
import type { Catalog } from './gen-docs-table'
import { SCRIPT_EVENTS } from './github-downloads'
import {
  ALERTS,
  type AlertSpec,
  DASHBOARDS,
  type DashboardSpec,
  INSIGHTS,
  type InsightSpec,
  type View
} from './insights'
import {
  API_HOST,
  type Fetch,
  PostHogProject,
  parseTarget,
  readSecrets,
  type Secrets
} from './posthog'
import { catalogProblems } from './query-check'

const TAG_PREFIX = 'troupe-telemetry:'
export const MAX_DESCRIPTION = 400
const WRITE_SCOPES = ['dashboard:write', 'insight:write', 'alert:write']

type Json = null | boolean | number | string | readonly Json[] | { readonly [key: string]: Json }
type Fields = Readonly<Record<string, Json>>

interface Tagged {
  id: number
  tags?: string[]
}
export type ExistingDashboard = Tagged & Record<string, unknown>
export type ExistingInsight = Tagged & {
  short_id: string
  dashboard_tiles?: { dashboard_id: number; deleted?: boolean | null }[]
} & Record<string, unknown>
export type ExistingAlert = {
  id: string
  insight_short_id: string
  created_at: string
} & Record<string, unknown>

export interface Existing {
  dashboards: ExistingDashboard[]
  insights: ExistingInsight[]
  alerts: ExistingAlert[]
}

interface Desired {
  dashboards: readonly DashboardSpec[]
  insights: readonly InsightSpec[]
  alerts: readonly AlertSpec[]
}

type Kind = 'dashboard' | 'insight' | 'alert'

export interface Change {
  kind: Kind
  key: string
  action: 'create' | 'update' | 'unchanged' | 'left alone'
  /** The fields that differ. Empty unless the action is `update`. */
  fields: string[]
  /** What to send for this action. An update changes the object with this `id`. */
  write?: { id?: number | string; body: Fields }
}

export const queryText = (key: string): string =>
  expandFragments(readFileSync(new URL(`./queries/${key}.sql`, import.meta.url), 'utf-8').trim())

const tagOf = (kind: 'dashboard' | 'insight', key: string): string => `${TAG_PREFIX}${kind}:${key}`

const columns = (names: readonly string[]): Json => names.map((column) => ({ column }))

function chart(view: View): Fields {
  switch (view.kind) {
    case 'table':
      return { display: 'ActionsTable' }
    case 'line':
    case 'bars':
      return {
        display: view.kind === 'line' ? 'ActionsLineGraph' : 'ActionsBar',
        chartSettings: {
          xAxis: { column: view.x },
          yAxis: columns(view.y),
          showLegend: view.y.length > 1,
          showValuesOnSeries: view.kind === 'bars'
        }
      }
    case 'stacked':
      return {
        display: 'ActionsStackedBar',
        chartSettings: {
          xAxis: { column: view.x },
          yAxis: columns([view.y]),
          seriesBreakdownColumn: view.by,
          showLegend: true
        }
      }
  }
}

const dashboardFields = ({ name, description }: DashboardSpec): Fields => ({ name, description })

export function insightFields(spec: InsightSpec): Fields {
  return {
    name: spec.name,
    description: `${spec.question} ${spec.bias}`,
    query: {
      kind: 'DataVisualizationNode',
      source: { kind: 'HogQLQuery', query: queryText(spec.key) },
      ...chart(spec.view)
    }
  }
}

/** Leaves out `enabled` and the recipients: those belong to the operator once the alert exists. */
const alertFields = (spec: AlertSpec): Fields => ({
  name: spec.name,
  condition: { type: 'absolute_value' },
  threshold: { configuration: { type: 'absolute', bounds: { upper: 0 } } },
  config: {
    type: 'HogQLAlertConfig',
    evaluation: 'any_row',
    column: spec.column,
    label_column: spec.label
  },
  calculation_interval: 'daily'
})

/** PostHog adds its own defaults to what it stores, so only the fields we set are compared. */
function holds(actual: unknown, wanted: Json): boolean {
  if (typeof wanted !== 'object' || wanted === null) return actual === wanted
  if (typeof actual !== 'object' || actual === null) return false
  if (Array.isArray(wanted)) {
    return (
      Array.isArray(actual) &&
      actual.length === wanted.length &&
      wanted.every((item, index) => holds(actual[index], item))
    )
  }
  return Object.entries(wanted).every(([key, value]) =>
    holds((actual as Record<string, unknown>)[key], value)
  )
}

/** A copy made in PostHog keeps our tag, so the oldest object is ours and the rest are left alone. */
function owned<T extends Tagged>(items: readonly T[], tag: string): T | undefined {
  return items.filter((item) => item.tags?.includes(tag)).sort((a, b) => a.id - b.id)[0]
}

const tilesOf = (insight: ExistingInsight): number[] =>
  (insight.dashboard_tiles ?? []).filter((tile) => !tile.deleted).map((tile) => tile.dashboard_id)

/** The first alert on our own insight is ours. Later ones were added by hand and are left alone. */
const alertOn = (
  alerts: readonly ExistingAlert[],
  insight: ExistingInsight | undefined
): ExistingAlert | undefined =>
  alerts
    .filter((alert) => insight && alert.insight_short_id === insight.short_id)
    .sort((a, b) => a.created_at.localeCompare(b.created_at))[0]

function changeOf(
  kind: Kind,
  key: string,
  actual: ({ id: number | string } & Record<string, unknown>) | undefined,
  wanted: Fields,
  onCreate: Fields
): Change {
  if (!actual) {
    return { kind, key, action: 'create', fields: [], write: { body: { ...wanted, ...onCreate } } }
  }
  const fields = Object.keys(wanted).filter((field) => !holds(actual[field], wanted[field]))
  if (fields.length === 0) return { kind, key, action: 'unchanged', fields }
  return { kind, key, action: 'update', fields, write: { id: actual.id, body: wanted } }
}

export function planChanges(desired: Desired, existing: Existing): Change[] {
  const ownDashboard = (key: string) => owned(existing.dashboards, tagOf('dashboard', key))
  const ownInsight = (key: string) => owned(existing.insights, tagOf('insight', key))

  const dashboards = desired.dashboards.map((spec) =>
    changeOf('dashboard', spec.key, ownDashboard(spec.key), dashboardFields(spec), {
      tags: [tagOf('dashboard', spec.key)]
    })
  )
  const insights = desired.insights.map((spec) => {
    const insight = ownInsight(spec.key)
    const home = ownDashboard(spec.dashboard)?.id ?? 0
    const shownOn = insight ? tilesOf(insight) : []
    return changeOf(
      'insight',
      spec.key,
      insight && { ...insight, dashboards: shownOn },
      { ...insightFields(spec), dashboards: shownOn.includes(home) ? shownOn : [...shownOn, home] },
      { tags: [tagOf('insight', spec.key)] }
    )
  })
  const alerts = desired.alerts.map((spec) => {
    const insight = ownInsight(spec.insight)
    return changeOf('alert', spec.insight, alertOn(existing.alerts, insight), alertFields(spec), {
      insight: insight?.id ?? 0,
      enabled: false,
      subscribed_users: []
    })
  })

  const managed = new Set<unknown>([
    ...desired.dashboards.map((spec) => ownDashboard(spec.key)),
    ...desired.insights.map((spec) => ownInsight(spec.key))
  ])
  const leftAlone = (kind: Kind, items: readonly Tagged[]): Change[] =>
    items.flatMap((item) => {
      const tag = item.tags?.find((name) => name.startsWith(TAG_PREFIX))
      if (!tag || managed.has(item)) return []
      return [{ kind, key: `${tag} #${item.id}`, action: 'left alone', fields: [] }]
    })
  return [
    ...dashboards,
    ...insights,
    ...alerts,
    ...leftAlone('dashboard', existing.dashboards),
    ...leftAlone('insight', existing.insights)
  ]
}

const DESIRED: Desired = { dashboards: DASHBOARDS, insights: INSIGHTS, alerts: ALERTS }
const PATHS: Record<Kind, string> = {
  dashboard: 'dashboards/',
  insight: 'insights/',
  alert: 'alerts/'
}

async function readExisting(project: PostHogProject): Promise<Existing> {
  const [dashboards, insights, alerts] = await Promise.all([
    project.list<ExistingDashboard>(PATHS.dashboard),
    project.list<ExistingInsight>(PATHS.insight),
    project.list<ExistingAlert>(PATHS.alert)
  ])
  return { dashboards, insights, alerts }
}

/** Insights need the IDs of new dashboards and alerts those of new insights, so each kind is
 * planned again after the one before it exists. */
async function apply(project: PostHogProject, plan: readonly Change[]): Promise<Existing> {
  let existing: Existing | undefined
  for (const kind of ['dashboard', 'insight', 'alert'] as const) {
    if (!plan.some((change) => change.kind === kind && change.write)) continue
    existing ??= await readExisting(project)
    for (const { kind: of, key, write } of planChanges(DESIRED, existing)) {
      if (of !== kind || !write) continue
      const { id, body } = write
      const saved = await (id === undefined
        ? project.request<Tagged>('POST', PATHS[kind], body)
        : project.request<Tagged>('PATCH', `${PATHS[kind]}${id}/`, body))
      if (id === undefined && kind !== 'alert' && !saved.tags?.includes(tagOf(kind, key))) {
        throw new Error(
          `PostHog did not keep the tag on ${kind} ${key} (#${saved.id}). A rerun would create it twice, so delete it by hand first.`
        )
      }
    }
    existing = await readExisting(project)
  }
  return existing ?? (await readExisting(project))
}

function assertPublishable(): void {
  const known: Catalog = { ...catalog, ...SCRIPT_EVENTS }
  const problems = INSIGHTS.flatMap((spec) =>
    catalogProblems(queryText(spec.key), known).map((problem) => `${spec.key}: ${problem}`)
  )
  if (problems.length > 0) throw new Error(`Queries disagree with the catalog: ${problems}`)
}

const count = (plan: readonly Change[], action: Change['action']): number =>
  plan.filter((change) => change.action === action).length

function describe(plan: readonly Change[], applied: boolean): string[] {
  const [created, updated] = applied ? ['created', 'updated'] : ['to create', 'to update']
  return [
    ...plan
      .filter((change) => change.action !== 'unchanged')
      .map(({ action, kind, key, fields }) =>
        [action, kind, key, fields.length > 0 ? `(${fields.join(', ')})` : ''].join(' ').trim()
      ),
    `${count(plan, 'create')} ${created}, ${count(plan, 'update')} ${updated}, ${count(plan, 'unchanged')} unchanged`
  ]
}

const USAGE =
  'bun scripts/telemetry/dashboards.ts --project <PostHog project ID> [--target staging|production] [--apply]'

export async function run(
  argv: readonly string[],
  deps: { fetch: Fetch; secrets: () => Secrets; log: (line: string) => void }
): Promise<void> {
  const { log } = deps
  if (argv.includes('--help')) return log(USAGE)
  assertPublishable()
  const project = await PostHogProject.open(parseTarget(argv), deps.secrets(), deps.fetch)
  const applying = argv.includes('--apply')
  if (applying) await project.requireScopes(WRITE_SCOPES)
  const plan = planChanges(DESIRED, await readExisting(project))
  if (!applying) {
    log(`Plan for project ${project.id}. Nothing is written without --apply.`)
    for (const line of describe(plan, false)) log(line)
    return
  }
  const stored = await apply(project, plan)
  for (const line of describe(plan, true)) log(line)
  for (const { key, name } of DASHBOARDS) {
    const dashboard = owned(stored.dashboards, tagOf('dashboard', key))
    log(`${name}: ${API_HOST}/project/${project.id}/dashboard/${dashboard?.id}`)
  }
  const unsettled = planChanges(DESIRED, stored).filter((change) => change.write)
  if (unsettled.length > 0) {
    const what = unsettled.map(({ kind, key, fields }) => `${kind} ${key} (${fields.join(', ')})`)
    throw new Error(`PostHog did not store what was sent: ${what.join('; ')}`)
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  run(process.argv.slice(2), { fetch, secrets: readSecrets, log: console.log }).catch((error) => {
    console.error(error instanceof Error ? error.message : error)
    process.exit(1)
  })
}
