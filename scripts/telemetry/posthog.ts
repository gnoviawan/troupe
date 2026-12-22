import { readFileSync } from 'node:fs'

export const API_HOST = 'https://eu.posthog.com'
export const CAPTURE_HOST = 'https://eu.i.posthog.com'
export const SECRETS_FILE = '/root/.config/troupe-telemetry/posthog.env'

export type TargetName = 'staging' | 'production'
export type Fetch = (url: string, init?: RequestInit) => Promise<Response>

const PROJECT_KEY_NAMES: Record<TargetName, string> = {
  staging: 'POSTHOG_STAGING_KEY',
  production: 'POSTHOG_PROD_KEY'
}
const PERSONAL_KEY_NAME = 'POSTHOG_PERSONAL_API_KEY'
const PAGE_SIZE = 100

export type Secrets = Readonly<Record<string, string>>

export function readSecrets(path = SECRETS_FILE): Secrets {
  const lines = readFileSync(path, 'utf-8').split('\n')
  return Object.fromEntries(
    lines.flatMap((line) => {
      const match = /^\s*(?:export\s+)?(\w+)\s*=\s*(.*?)\s*$/.exec(line)
      return match ? [[match[1], match[2].replace(/^(["'])(.*)\1$/, '$2')]] : []
    })
  )
}

function secret(secrets: Secrets, name: string): string {
  const value = secrets[name]
  if (!value) throw new Error(`${name} is not set in the secrets file`)
  return value
}

export function flag(argv: readonly string[], name: string): string | undefined {
  const index = argv.indexOf(name)
  return index === -1 ? undefined : argv[index + 1]
}

export function parseTarget(argv: readonly string[]): { target: TargetName; projectId: string } {
  const target = flag(argv, '--target') ?? 'staging'
  if (target !== 'staging' && target !== 'production') {
    throw new Error('--target must be staging or production')
  }
  const projectId = flag(argv, '--project')
  if (!projectId || !/^\d+$/.test(projectId)) {
    throw new Error('--project <PostHog project ID> is required')
  }
  return { target, projectId }
}

/** One PostHog project, opened only after its project key matched the one for the target. */
export class PostHogProject {
  private constructor(
    readonly id: string,
    private readonly projectKey: string,
    private readonly personalKey: string,
    private readonly fetch: Fetch
  ) {}

  static async open(
    { target, projectId }: { target: TargetName; projectId: string },
    secrets: Secrets,
    fetch: Fetch
  ): Promise<PostHogProject> {
    const project = new PostHogProject(
      projectId,
      secret(secrets, PROJECT_KEY_NAMES[target]),
      secret(secrets, PERSONAL_KEY_NAME),
      fetch
    )
    const { api_token, timezone } = await project.request<{ api_token: string; timezone: string }>(
      'GET',
      ''
    )
    if (api_token !== project.projectKey) {
      throw new Error(
        `Project ${projectId} is not the ${target} project: its project key is not ${PROJECT_KEY_NAMES[target]}. Nothing was changed.`
      )
    }
    if (timezone !== 'UTC') {
      throw new Error(
        `Project ${projectId} uses the time zone ${timezone}. Set it to UTC, because Troupe's days are UTC days. Nothing was changed.`
      )
    }
    return project
  }

  /** Stops before the first write, so a key that may do half of the work does none of it. */
  async requireScopes(needed: readonly string[]): Promise<void> {
    const { scopes } = await this.call<{ scopes: string[] }>(
      'GET',
      '/api/personal_api_keys/@current/'
    )
    const missing = needed.filter((scope) => !scopes.includes(scope) && !scopes.includes('*'))
    if (missing.length > 0) {
      throw new Error(
        `The PostHog personal API key has no permission for ${missing.join(', ')}. Nothing was changed.`
      )
    }
  }

  request<T>(method: 'GET' | 'POST' | 'PATCH', path: string, body?: unknown): Promise<T> {
    return this.call<T>(method, `/api/projects/${this.id}/${path}`, body)
  }

  async list<T>(path: string): Promise<T[]> {
    const items: T[] = []
    for (;;) {
      const page = await this.request<{ next: string | null; results: T[] }>(
        'GET',
        `${path}?limit=${PAGE_SIZE}&offset=${items.length}`
      )
      items.push(...page.results)
      if (!page.next || page.results.length === 0) return items
    }
  }

  async query(sql: string): Promise<{ columns: string[]; rows: unknown[][] }> {
    const { columns, results } = await this.request<{ columns: string[]; results: unknown[][] }>(
      'POST',
      'query/',
      { query: { kind: 'HogQLQuery', query: sql }, refresh: 'force_blocking' }
    )
    return { columns, rows: results }
  }

  async capture(batch: readonly CapturedEvent[]): Promise<void> {
    const response = await this.fetch(`${CAPTURE_HOST}/batch/`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        api_key: this.projectKey,
        historical_migration: false,
        batch: batch.map((event) => ({
          ...event,
          properties: { ...event.properties, $geoip_disable: true, $process_person_profile: false }
        }))
      })
    })
    if (!response.ok) throw new Error(`PostHog refused the events: HTTP ${response.status}`)
  }

  private async call<T>(method: string, path: string, body?: unknown): Promise<T> {
    const response = await this.fetch(`${API_HOST}${path}`, {
      method,
      headers: { Authorization: `Bearer ${this.personalKey}`, 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body)
    })
    if (response.ok) return (await response.json()) as T
    const { detail } = (await response.json().catch(() => ({}))) as { detail?: string }
    throw new Error(`PostHog: ${method} ${path} gave HTTP ${response.status}. ${detail ?? ''}`)
  }
}

export interface CapturedEvent {
  event: string
  distinct_id: string
  uuid: string
  timestamp: string
  properties: Record<string, unknown>
}
