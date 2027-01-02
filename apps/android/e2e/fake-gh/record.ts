/**
 * Records the host's `/github/*` replies for the Android mapping tests:
 *
 *   bun apps/android/e2e/fake-gh/record.ts
 *
 * against a running server fixture (`../server-fixture.ts`; E2E_PORT 8188, E2E_CONTROL_PORT 8190).
 * It resets the fixture's GitHub data, makes each request below in order (reads before the writes
 * that change them) and writes every reply body, the whole `IpcBody` JSON, as a Kotlin raw string
 * constant in `GithubRecorded.kt`. Times in the replies are relative to the run.
 */
import { writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const PORT = Number(process.env.E2E_PORT ?? 8188)
const CONTROL = `http://127.0.0.1:${Number(process.env.E2E_CONTROL_PORT ?? 8190)}`
const TOKEN = 'android-e2e-token'
const OUT = resolve(
  import.meta.dir,
  '../../core/data/src/commonTest/kotlin/dev/usetroupe/android/core/data/github/GithubRecorded.kt'
)

type Reply = { success: boolean; data?: unknown; error?: string; code?: string }

async function control(path: string): Promise<Record<string, unknown>> {
  const response = await fetch(`${CONTROL}${path}`, { method: path === '/state' ? 'GET' : 'POST' })
  if (!response.ok) throw new Error(`${path}: HTTP ${response.status} ${await response.text()}`)
  return (await response.json()) as Record<string, unknown>
}

async function github(
  route: string,
  body: Record<string, unknown>
): Promise<{ text: string; reply: Reply }> {
  const response = await fetch(`http://127.0.0.1:${PORT}/github/${route}`, {
    method: 'POST',
    headers: { authorization: `Bearer ${TOKEN}`, 'content-type': 'application/json' },
    body: JSON.stringify(body)
  })
  const text = await response.text()
  if (!response.ok) throw new Error(`/github/${route}: HTTP ${response.status} ${text}`)
  return { text, reply: JSON.parse(text) as Reply }
}

/** A Kotlin raw string holding [text] verbatim. Function replacers: a string one would read `$'` as a pattern. */
function kotlinRaw(text: string): string {
  return `"""${text.replaceAll('$', () => `\${'$'}`).replaceAll('"""', () => `""\${'"'}`)}"""`
}

const prs = {
  repo: 'origin',
  kind: 'pr',
  search: '',
  labels: [],
  labelMode: 'any',
  assignee: { kind: 'anyone' },
  sort: 'updated'
}
const issues = { ...prs, kind: 'issue' }

async function main(): Promise<void> {
  await control('/github/reset')
  const state = await control('/state')
  const alpha = join(String(state.workspace), 'alpha-app')
  const beta = join(String(state.workspace), 'beta-service')
  const failedJob = 41000001284

  type Step = [name: string, route: string, body: Record<string, unknown>, before?: string]
  const steps: Step[] = [
    ['CONTEXT_CONNECTED', 'context', { cwd: alpha }],
    ['CONTEXT_NOT_GITHUB', 'context', { cwd: beta }],
    [
      'ITEMS_OPEN_PRS',
      'items',
      { cwd: alpha, filter: { ...prs, state: 'open', reviewRequested: false }, refresh: true }
    ],
    [
      'ITEMS_REVIEW_REQUESTED_PRS',
      'items',
      { cwd: alpha, filter: { ...prs, state: 'open', reviewRequested: true }, refresh: true }
    ],
    [
      'ITEMS_MERGED_PRS',
      'items',
      { cwd: alpha, filter: { ...prs, state: 'merged', reviewRequested: false }, refresh: true }
    ],
    [
      'ITEMS_OPEN_ISSUES',
      'items',
      { cwd: alpha, filter: { ...issues, state: 'open', reviewRequested: false }, refresh: true }
    ],
    [
      'ITEMS_CLOSED_ISSUES',
      'items',
      { cwd: alpha, filter: { ...issues, state: 'closed', reviewRequested: false }, refresh: true }
    ],
    ['ITEM_PR_128', 'item', { cwd: alpha, repo: 'origin', kind: 'pr', number: 128, refresh: true }],
    [
      'ITEM_ISSUE_131',
      'item',
      { cwd: alpha, repo: 'origin', kind: 'issue', number: 131, refresh: true }
    ],
    ['CHECKS_128', 'checks', { cwd: alpha, repo: 'origin', number: 128, refresh: true }],
    ['CHECK_LOG_FAILED', 'check-log', { cwd: alpha, repo: 'origin', jobId: failedJob }],
    ['REPO_META', 'repo-meta', { cwd: alpha, repo: 'origin', refresh: true }],
    [
      'ITEM_NOT_FOUND',
      'item',
      { cwd: alpha, repo: 'origin', kind: 'issue', number: 999, refresh: true }
    ],
    [
      'MERGE_REFUSED',
      'merge',
      { cwd: alpha, repo: 'origin', number: 128, action: { kind: 'merge', method: 'squash' } }
    ],
    [
      'MERGE',
      'merge',
      { cwd: alpha, repo: 'origin', number: 125, action: { kind: 'merge', method: 'squash' } }
    ],
    [
      'COMMENT',
      'comment',
      {
        cwd: alpha,
        repo: 'origin',
        kind: 'issue',
        number: 131,
        target: { kind: 'conversation' },
        body: 'Fixed by #128.'
      }
    ],
    [
      'ITEM_STATE',
      'item-state',
      {
        cwd: alpha,
        repo: 'origin',
        kind: 'issue',
        number: 131,
        action: { kind: 'close', reason: 'completed' }
      }
    ],
    ['CONTEXT_SIGNED_OUT', 'context', { cwd: alpha }, '/github/mode?mode=signed_out']
  ]

  const constants: string[] = []
  for (const [name, route, body, before] of steps) {
    if (before) await control(before)
    const { text, reply } = await github(route, body)
    console.log(
      `${name.padEnd(28)} /github/${route.padEnd(10)} ${reply.success ? 'ok' : `${reply.code}: ${reply.error}`}`
    )
    constants.push(`    const val ${name} = ${kotlinRaw(text)}`)
  }
  await control('/github/reset')

  writeFileSync(
    OUT,
    [
      '// Generated by apps/android/e2e/fake-gh/record.ts from the E2E server fixture. Do not edit; rerun it.',
      'package dev.usetroupe.android.core.data.github',
      '',
      "/** The host's GitHub route reply bodies (`IpcBody` JSON) for the fixture's seeded GitHub data. */",
      'internal object GithubRecorded {',
      constants.join('\n\n'),
      '}',
      ''
    ].join('\n')
  )
  console.log(`wrote ${OUT}`)
}

await main()
