/**
 * The GitHub world the fake `gh` (`./gh`) serves to the Android E2E server: one repository,
 * github.com/troupe-e2e/alpha-app, seen by the viewer `gn`. The flows assert these strings.
 *
 * The state is plain JSON in a file the fixture owns (`FAKE_GH_STATE`); `gh` reads it on every
 * call and writes it back after a write (comment, close/reopen, merge, labels, assignees).
 */

/** Seeded moments are seconds before the call that reads them; a write stamps an epoch ms. */
export type When = { ago: number } | { at: number }

export type Mode = 'connected' | 'signed_out'

export type Comment = { id: string; databaseId: number; author: string; body: string; when: When }

export type TimelineEvent = {
  id: string
  type:
    | 'LabeledEvent'
    | 'UnlabeledEvent'
    | 'AssignedEvent'
    | 'UnassignedEvent'
    | 'ClosedEvent'
    | 'ReopenedEvent'
    | 'MergedEvent'
  actor: string
  when: When
  label?: string
  assignee?: string
}

/** One check run as `gh pr checks --json name,state,bucket,link,workflow` reports it. */
export type Check = {
  name: string
  workflow: string
  bucket: 'pass' | 'fail' | 'pending' | 'skipping' | 'cancel'
  state: 'SUCCESS' | 'FAILURE' | 'PENDING' | 'SKIPPED' | 'NEUTRAL' | 'CANCELLED'
  runId: number
  jobId: number
  log: string[]
}

export type ReviewThread = {
  id: string
  path: string
  line: number | null
  resolved: boolean
  outdated: boolean
  comments: Comment[]
}

export type Pull = {
  draft: boolean
  head: string
  base: string
  headSha: string
  additions: number
  deletions: number
  changedFiles: number
  mergeable: 'MERGEABLE' | 'CONFLICTING' | 'UNKNOWN'
  mergeStateStatus: string
  autoMerge: boolean
  reviewRequested: string[]
  checks: Check[]
  threads: ReviewThread[]
}

/**
 * An issue when `pr` is null, a pull request otherwise. `MERGED` is a pull request's only.
 * A list row shows only `updated`, so a seeded item's `updated` is the age the flows read on it;
 * a write moves it to now.
 */
export type Item = {
  id: string
  number: number
  title: string
  state: 'OPEN' | 'CLOSED' | 'MERGED'
  stateReason: 'COMPLETED' | 'NOT_PLANNED' | 'REOPENED' | null
  author: string
  body: string
  labels: string[]
  assignees: string[]
  created: When
  updated: When
  comments: Comment[]
  events: TimelineEvent[]
  pr: Pull | null
}

export type Label = { id: string; name: string; color: string; description: string }
export type User = { id: string; login: string }

export type State = {
  mode: Mode
  host: string
  owner: string
  name: string
  viewer: string
  labels: Label[]
  users: User[]
  items: Item[]
  /** The last id handed out, so written comments and events get unique ids. */
  serial: number
}

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

const E2E_LOG = [
  'Run bun run test:e2e',
  '$ playwright test',
  'Running 42 tests using 4 workers',
  '  ✓ settings › saves theme (812ms)',
  '  ✓ upload › accepts a png (1.2s)',
  '  ✘ login › redirects after sign-in (5.0s)',
  '    Error: expect(page).toHaveURL()',
  '    Expected: "http://localhost:4173/home"',
  '    Received: "http://localhost:4173/login"',
  '  1 failed, 41 passed (38.4s)',
  'error: "test:e2e" exited with code 1'
]

function ciChecks(runId: number, firstJob: number, e2e: 'pass' | 'fail'): Check[] {
  const pass = (name: string, jobId: number, log: string[]): Check => ({
    name,
    workflow: 'CI',
    bucket: 'pass',
    state: 'SUCCESS',
    runId,
    jobId,
    log
  })
  return [
    pass('lint', firstJob, ['Run bun run lint', 'Checked 214 files in 1.1s. No fixes applied.']),
    pass('unit', firstJob + 1, [
      'Run bun test',
      ' 318 pass',
      ' 0 fail',
      'Ran 318 tests across 41 files. [4.82s]'
    ]),
    pass('build', firstJob + 2, ['Run bun run build', 'Bundled 412 modules in 2.3s']),
    e2e === 'pass'
      ? pass('e2e (chromium)', firstJob + 3, [
          'Run bun run test:e2e',
          'Running 42 tests using 4 workers',
          '  42 passed (36.9s)'
        ])
      : {
          name: 'e2e (chromium)',
          workflow: 'CI',
          bucket: 'fail',
          state: 'FAILURE',
          runId,
          jobId: firstJob + 3,
          log: E2E_LOG
        }
  ]
}

const comment = (databaseId: number, author: string, body: string, ago: number): Comment => ({
  id: `IC_e2e${databaseId}`,
  databaseId,
  author,
  body,
  when: { ago }
})

const event = (
  id: string,
  type: TimelineEvent['type'],
  actor: string,
  ago: number,
  extra: Partial<TimelineEvent> = {}
): TimelineEvent => ({
  id,
  type,
  actor,
  when: { ago },
  ...extra
})

/** The seeded world, fresh: what `POST /github/reset` restores. */
export function freshState(): State {
  return {
    mode: 'connected',
    host: 'github.com',
    owner: 'troupe-e2e',
    name: 'alpha-app',
    viewer: 'gn',
    labels: [
      { id: 'LA_e2e_bug', name: 'bug', color: 'd73a4a', description: "Something isn't working" },
      {
        id: 'LA_e2e_documentation',
        name: 'documentation',
        color: '0075ca',
        description: 'Improvements or additions to documentation'
      },
      {
        id: 'LA_e2e_enhancement',
        name: 'enhancement',
        color: 'a2eeef',
        description: 'New feature or request'
      },
      { id: 'LA_e2e_ui', name: 'ui', color: '5319e7', description: 'Screens and layout' }
    ],
    users: [
      { id: 'U_e2e_gn', login: 'gn' },
      { id: 'U_e2e_dana', login: 'dana' },
      { id: 'U_e2e_dk', login: 'dk' }
    ],
    serial: 1000,
    items: [
      {
        id: 'PR_e2e128',
        number: 128,
        title: 'Fix the flaky login test',
        state: 'OPEN',
        stateReason: null,
        author: 'gn',
        body: 'Wait for the session cookie instead of a fixed 500 ms sleep.',
        labels: ['bug'],
        assignees: ['gn'],
        created: { ago: 4 * MINUTE },
        updated: { ago: 4 * MINUTE },
        comments: [
          comment(
            2600000101,
            'gn',
            'The test waited 500 ms for the session cookie. It now waits for the cookie itself.',
            3 * MINUTE
          )
        ],
        events: [
          event('LE_e2e1281', 'LabeledEvent', 'gn', 4 * MINUTE, { label: 'bug' }),
          event('AE_e2e1282', 'AssignedEvent', 'gn', 4 * MINUTE, { assignee: 'gn' })
        ],
        pr: {
          draft: false,
          head: 'fix-login',
          base: 'main',
          headSha: '3f9c2b7e8d41a6c05b2e9f7d1c3a8b6e4f0d2a91',
          additions: 13,
          deletions: 1,
          changedFiles: 4,
          mergeable: 'MERGEABLE',
          mergeStateStatus: 'UNSTABLE',
          autoMerge: false,
          reviewRequested: [],
          checks: ciChecks(9100000128, 41000001281, 'fail'),
          threads: [
            {
              id: 'PRRT_e2e1281',
              path: 'tests/e2e/login.spec.ts',
              line: 18,
              resolved: false,
              outdated: false,
              comments: [
                {
                  id: 'PRRC_e2e2600000102',
                  databaseId: 2600000102,
                  author: 'dana',
                  body: 'Could this also wait for the redirect, not only the cookie?',
                  when: { ago: 2 * MINUTE }
                }
              ]
            }
          ]
        }
      },
      {
        id: 'PR_e2e125',
        number: 125,
        title: 'Rate limit the upload route',
        state: 'OPEN',
        stateReason: null,
        author: 'dana',
        body: 'Uploads share one limiter of 10 requests a minute per user.',
        labels: [],
        assignees: ['dana'],
        created: { ago: HOUR },
        updated: { ago: HOUR },
        comments: [
          comment(2600000111, 'gn', 'Does this cover the multipart route too?', 50 * MINUTE),
          comment(2600000112, 'dana', 'Yes, both routes share the limiter now.', 40 * MINUTE)
        ],
        events: [event('AE_e2e1251', 'AssignedEvent', 'dana', HOUR, { assignee: 'dana' })],
        pr: {
          draft: false,
          head: 'upload-rate-limit',
          base: 'main',
          headSha: '8a1d4e6f2c9b07e3d5a1f8c2b6e9d0a4c7f3b215',
          additions: 58,
          deletions: 6,
          changedFiles: 3,
          mergeable: 'MERGEABLE',
          mergeStateStatus: 'CLEAN',
          autoMerge: false,
          reviewRequested: ['gn'],
          checks: ciChecks(9100000125, 41000001251, 'pass'),
          threads: []
        }
      },
      {
        id: 'PR_e2e127',
        number: 127,
        title: 'Add dark mode to settings',
        state: 'OPEN',
        stateReason: null,
        author: 'gn',
        body: 'A theme switch in Settings. Work in progress.',
        labels: [],
        assignees: [],
        created: { ago: DAY },
        updated: { ago: DAY },
        comments: [],
        events: [],
        pr: {
          draft: true,
          head: 'dark-mode-settings',
          base: 'main',
          headSha: 'c4e7a2d9b1f6083e5c2a7d4b9e1f6a3c8d0b5e72',
          additions: 120,
          deletions: 14,
          changedFiles: 7,
          mergeable: 'MERGEABLE',
          mergeStateStatus: 'DRAFT',
          autoMerge: false,
          reviewRequested: [],
          checks: [],
          threads: []
        }
      },
      {
        id: 'PR_e2e126',
        number: 126,
        title: 'Write the release notes',
        state: 'MERGED',
        stateReason: null,
        author: 'gn',
        body: 'Release notes for 1.4.',
        labels: ['documentation'],
        assignees: ['gn'],
        created: { ago: 3 * DAY },
        updated: { ago: 2 * DAY },
        comments: [],
        events: [event('ME_e2e1261', 'MergedEvent', 'gn', 2 * DAY)],
        pr: {
          draft: false,
          head: 'release-notes',
          base: 'main',
          headSha: 'e2b5d8a1c7f40936b2e8d5a1c4f7b0e3d6a9c158',
          additions: 42,
          deletions: 0,
          changedFiles: 1,
          mergeable: 'UNKNOWN',
          mergeStateStatus: 'UNKNOWN',
          autoMerge: false,
          reviewRequested: [],
          checks: ciChecks(9100000126, 41000001261, 'pass'),
          threads: []
        }
      },
      {
        id: 'I_e2e131',
        number: 131,
        title: 'Login test fails one run in five',
        state: 'OPEN',
        stateReason: null,
        author: 'gn',
        body: 'The e2e login test fails about one run in five on CI. It always passes on my machine.\n\nSteps: run `bun run test:e2e login` ten times.',
        labels: ['bug'],
        assignees: ['gn'],
        created: { ago: 2 * DAY },
        updated: { ago: 2 * DAY },
        comments: [
          comment(2600000131, 'dk', 'I can reproduce it with `--repeat-each 10`.', 40 * HOUR),
          comment(
            2600000132,
            'gn',
            'It looks like the redirect races the cookie write.',
            30 * HOUR
          ),
          comment(2600000133, 'dana', 'Seen it twice on CI today. Always the redirect step.', DAY)
        ],
        events: [
          event('LE_e2e1311', 'LabeledEvent', 'gn', 2 * DAY, { label: 'bug' }),
          event('AE_e2e1312', 'AssignedEvent', 'gn', 2 * DAY, { assignee: 'gn' })
        ],
        pr: null
      },
      {
        id: 'I_e2e129',
        number: 129,
        title: 'Dark mode for settings',
        state: 'OPEN',
        stateReason: null,
        author: 'dana',
        body: 'Settings should follow the system theme, with a switch to force light or dark.',
        labels: ['enhancement', 'ui'],
        assignees: ['gn', 'dk'],
        created: { ago: 5 * DAY },
        updated: { ago: 5 * DAY },
        comments: [
          comment(2600000129, 'gn', 'Following the system theme by default sounds right.', 4 * DAY)
        ],
        events: [
          event('LE_e2e1291', 'LabeledEvent', 'dana', 5 * DAY, { label: 'enhancement' }),
          event('LE_e2e1292', 'LabeledEvent', 'dana', 5 * DAY, { label: 'ui' }),
          event('AE_e2e1293', 'AssignedEvent', 'dana', 5 * DAY, { assignee: 'gn' }),
          event('AE_e2e1294', 'AssignedEvent', 'dana', 5 * DAY, { assignee: 'dk' })
        ],
        pr: null
      },
      {
        id: 'I_e2e120',
        number: 120,
        title: 'Upload button stays disabled',
        state: 'CLOSED',
        stateReason: 'COMPLETED',
        author: 'gn',
        body: 'After picking a file the upload button stays disabled until the page is reloaded.',
        labels: ['bug'],
        assignees: [],
        created: { ago: 6 * DAY },
        updated: { ago: 3 * DAY },
        comments: [],
        events: [event('CE_e2e1201', 'ClosedEvent', 'gn', 3 * DAY)],
        pr: null
      }
    ]
  }
}

export const repoUrl = (state: State): string =>
  `https://${state.host}/${state.owner}/${state.name}`

export const itemUrl = (state: State, item: Item): string =>
  `${repoUrl(state)}/${item.pr ? 'pull' : 'issues'}/${item.number}`

/** The link `gh pr checks` gives a job; the host reads the job id out of `/actions/runs/<run>/job/<job>`. */
export const jobUrl = (state: State, check: Check): string =>
  `${repoUrl(state)}/actions/runs/${check.runId}/job/${check.jobId}`
