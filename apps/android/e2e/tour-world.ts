/**
 * What the `tour-*` flows show: the projects, chats, connectors and pull requests that the mockup of
 * the app's design has, so a picture can stand beside it. Neutral sample data, no real project, person
 * or computer. `tour-agent.ts` plays the chats and `tour.ts` puts all of it on the test server.
 */
import { type Check, freshState, type Item, type State, type When } from './fake-gh/scenario'

export const COMPUTER = 'Studio'

export type ProjectId = 'web' | 'api' | 'bill' | 'docs'
export const PROJECTS: { id: ProjectId; name: string }[] = [
  { id: 'web', name: 'troupe-web' },
  { id: 'api', name: 'api-server' },
  { id: 'bill', name: 'billing-api' },
  { id: 'docs', name: 'docs-site' }
]

export type Edit = { path: string; add: number; del: number; kind: 'M' | 'A' | 'D' }
const edit = (path: string, add: number, del: number, kind: Edit['kind'] = 'M'): Edit => ({
  path,
  add,
  del,
  kind
})

/** The files that differ from the last commit, as Changes lists them. */
export const CHANGED: Record<ProjectId, Edit[]> = {
  web: [
    edit('src/pages/settings.tsx', 86, 12),
    edit('src/styles/theme.css', 64, 20),
    edit('src/ui/toggle.tsx', 38, 0, 'A'),
    edit('src/styles/tokens.ts', 14, 4),
    edit('src/hooks/use-theme.ts', 12, 0, 'A'),
    edit('src/styles/old-theme.css', 0, 2, 'D')
  ],
  api: [
    edit('routes/upload.ts', 24, 3),
    edit('lib/bucket.ts', 14, 0, 'A'),
    edit('config/limits.ts', 4, 4)
  ],
  bill: [],
  docs: [edit('content/install.mdx', 12, 3)]
}

/** Files a project has besides [CHANGED], so All files is not empty. */
export const UNCHANGED: Record<ProjectId, string[]> = {
  web: [
    '.github/workflows/ci.yml',
    'public/favicon.svg',
    'tests/settings.spec.ts',
    'README.md',
    'package.json',
    'tsconfig.json'
  ],
  api: ['README.md', 'package.json', 'tests/login.spec.ts'],
  bill: ['README.md', 'package.json'],
  docs: ['README.md', 'content/index.mdx']
}

/** The old and the new text of a file whose diff has exactly [edit].add and [edit].del lines. */
export function texts({ path, add, del, kind }: Edit): { before: string; after: string } {
  const lines = (count: number, word: string) =>
    Array.from({ length: count }, (_, i) => `// ${word} ${i + 1} of ${path}`)
  const kept = kind === 'M' ? lines(8, 'line') : []
  const text = (middle: string[]) => `${[...kept, ...middle, ...kept].join('\n')}\n`
  return {
    before: kind === 'A' ? '' : text(lines(del, 'old line')),
    after: kind === 'D' ? '' : text(lines(add, 'new line'))
  }
}

export type AgentKey = 'claude' | 'codex' | 'gemini'
/** `templateId` is what the app takes the logo from. */
export const AGENTS: Record<AgentKey, { name: string; templateId: string }> = {
  claude: { name: 'Claude Code', templateId: 'claude-acp' },
  codex: { name: 'Codex', templateId: 'codex-acp' },
  gemini: { name: 'Gemini CLI', templateId: 'gemini' }
}

export const MODELS: Record<AgentKey, [name: string, description: string][]> = {
  claude: [
    ['Opus 5.6', 'For hard, long work'],
    ['Sonnet 5.6', 'Fast, good for most work'],
    ['Haiku 5.5', 'Quick and light'],
    ['Fable 5.2', 'For planning and writing']
  ],
  codex: [
    ['Codex default', 'What the computer uses now'],
    ['Codex mini', 'Quick and light']
  ],
  gemini: [
    ['Gemini Pro', 'For hard, long work'],
    ['Gemini Flash', 'Quick and light']
  ]
}

export const COMMANDS: [name: string, description: string][] = [
  ['review', 'Check a change before it lands'],
  ['fix-ci', 'Find why a check failed and fix it'],
  ['release-notes', 'Write notes from merged work'],
  ['compact', 'Make room in a long chat'],
  ['clear', 'Start again with the same files']
]

export const LONG_COMMAND = `cd ~/code/troupe-web/apps/landing && python3 - <<'PY'
import json, re
from pathlib import Path

root = Path("content/pages")
seen, broken = {}, []

for page in sorted(root.glob("**/*.mdx")):
    text = page.read_text()
    front = re.match(r"---\\n(.*?)\\n---", text, re.S)
    if not front:
        broken.append((page, "no front matter"))
        continue
    meta = dict(
        line.split(":", 1)
        for line in front.group(1).splitlines()
        if ":" in line
    )
    slug = meta.get("slug", page.stem).strip()
    if slug in seen:
        broken.append((page, f"same slug as {seen[slug]}"))
    seen[slug] = page
    for link in re.findall(r"\\]\\((/[^)#]+)", text):
        if not (root / f"{link.strip('/')}.mdx").exists():
            broken.append((page, f"dead link {link}"))

for page, why in broken:
    print(f"{page}: {why}")

Path("dist/links.json").write_text(
    json.dumps({k: str(v) for k, v in seen.items()}, indent=2)
)
if broken:
    raise SystemExit(f"{len(broken)} problems")
print("all links are good")
PY
bun run build && bun run test:links`

/** One thing the agent does in a turn. `command`, `ready`, `question`, `form` and `install` wait for an answer. */
export type Step =
  | { say: string }
  /** Said word by word. */
  | { type: string }
  | { read: number }
  | { looked: number }
  | { edits: Edit[] }
  | { plan: string[]; at: number }
  | { usage: number }
  | { command: string }
  /** Asks to start with that plan. */
  | { ready: string[] }
  /** Subagents that go on in the background. */
  | { agents: string[] }
  | { question: string; options: [label: string, description: string][] }
  | { form: string; why: string; field: string; value: string; toggle: string }
  | { install: { name: string; url: string } }
  /** A picture file of that name with more pixels than an iPhone unpacks. */
  | { large: string }
  | { work: true }
  | { crash: string }

export type Chat = {
  title: string
  /** None for a quick chat. */
  project?: ProjectId
  agent: AgentKey
  you: string
  steps: Step[]
  /** When it said its last word: hours ago, or that many days ago at that time. */
  ago?: { hours: number } | { days: number; at: [hour: number, minute: number] }
  branch?: string
}

const done = (say: string): Step[] => [{ say }]

/** Chats that ended. Their ages are written into the store while the server is stopped. */
export const QUIET = {
  regex: {
    title: 'Quick question about regex',
    agent: 'claude',
    ago: { hours: 2 },
    you: 'Can I match a word only when no colon follows it?',
    steps: done(
      'Use a lookahead for that. `\\b\\w+\\b(?!:)` takes the word and skips it when a colon comes next.'
    )
  },
  notes: {
    title: 'Write the release notes',
    project: 'docs',
    agent: 'gemini',
    ago: { hours: 5 },
    you: 'Write the release notes for this week.',
    steps: done(
      'The draft is in `CHANGELOG.md`. Six points, newest first. I left out two changes that nobody outside the team will notice.'
    )
  },
  react: {
    title: 'Upgrade to React 20',
    project: 'web',
    agent: 'codex',
    ago: { days: 1, at: [14, 20] },
    you: 'Upgrade to React 20.',
    steps: done('Merged in #482. Two old refs had to change. The rest worked as it was.')
  },
  cold: {
    title: 'Why is cold start slow?',
    project: 'api',
    agent: 'claude',
    ago: { days: 1, at: [9, 5] },
    you: 'Why is cold start slow?',
    steps: done(
      'The pool opens before the config is read, so it waits for a timeout first. That is 1.4 of the 2.1 seconds. Do you want me to swap the two?'
    )
  },
  uploads: {
    title: 'Move uploads to object storage',
    project: 'api',
    agent: 'claude',
    ago: { days: 3, at: [11, 30] },
    branch: 'object-store',
    you: 'Move uploads to object storage. Plan it first.',
    steps: done(
      'The plan is ready to read. It has five steps, and old files keep working while the new ones move.'
    )
  },
  toc: {
    title: 'Add a table of contents',
    project: 'docs',
    agent: 'claude',
    ago: { days: 4, at: [16, 0] },
    you: 'Add a table of contents.',
    steps: done('Shipped. The change is small and the tests pass.')
  },
  icons: {
    title: 'Swap the icon set',
    project: 'web',
    agent: 'claude',
    ago: { days: 4, at: [10, 0] },
    you: 'Swap the icon set.',
    steps: done('Shipped. The change is small and the tests pass.')
  },
  tax: {
    title: 'Tax rounding on invoices',
    project: 'bill',
    agent: 'codex',
    ago: { days: 8, at: [15, 10] },
    you: 'Some invoices are one cent off.',
    steps: done(
      'It rounds each line and then the total. Now it rounds once. Two cases are still open, both with a discount.'
    )
  }
} satisfies Record<string, Chat>

const RATE_PLAN = [
  'Add a token bucket per user',
  'Return 429 with a retry time',
  'Read the limit from the config',
  'Cover the burst case in tests',
  'Write it down in the docs',
  'Run the whole suite'
]

/** Chats that fail, end unread, work or ask. They start in this order, so the last one is the newest. */
export const LIVE = {
  hooks: {
    title: 'Billing webhook retries',
    project: 'bill',
    agent: 'claude',
    you: 'Retries fire twice when the first call times out. Find out why.',
    steps: [
      {
        say: 'The timeout starts a retry, but the first call is still running. Both finish, so the invoice is paid twice. I am adding a key per attempt.'
      },
      { edits: [edit('src/webhook.ts', 9, 2), edit('src/retry.ts', 6, 1)] },
      { crash: 'You have hit your 5-hour usage limit. It resets at 18:40.' }
    ]
  },
  dark: {
    title: 'Add dark mode to settings',
    project: 'web',
    agent: 'claude',
    you: 'Add dark mode to settings.',
    steps: [
      { usage: 62_000 },
      { say: 'Done. Settings has a theme switch now. It follows the system until you touch it.' },
      { edits: CHANGED.web }
    ]
  },
  rate: {
    title: 'Rate limit the upload route',
    project: 'api',
    agent: 'codex',
    branch: 'rate-limit',
    you: 'Add a rate limit to the upload route. Keep it simple.',
    steps: [
      { usage: 62_000 },
      {
        say: 'A token bucket per user fits here. The limit goes in the config, so you can change it without a deploy.'
      },
      {
        plan: RATE_PLAN,
        at: 2
      },
      { agents: ['Check the old clients', 'Look for other uploads'] },
      { read: 7 },
      { say: 'The route has no user when the token is old. I will count those by address.' },
      { edits: CHANGED.api },
      { work: true }
    ]
  },
  flaky: {
    title: 'Fix the flaky login test',
    project: 'api',
    agent: 'claude',
    you: 'The login test fails once a day. Find out why.',
    steps: [
      {
        say: 'It waits 200 ms for a redirect that sometimes takes 300. I changed it to wait for the page and not for the clock.'
      },
      { edits: [edit('tests/login.spec.ts', 6, 4)] },
      { work: true }
    ]
  },
  footer: {
    title: 'Pick the footer for signup',
    project: 'web',
    agent: 'codex',
    you: 'Clean up the signup page. Two footers, really?',
    steps: [
      { usage: 62_000 },
      { read: 6 },
      {
        say: 'There are two because the old one is still used by three pages. I can move them all to one.'
      },
      {
        question: 'Which footer should I keep?',
        options: [
          ['Compact', 'One line, links on the right'],
          ['Columns', 'Three groups, logo on top'],
          ['Keep both', 'Pick per page in the front matter']
        ]
      }
    ]
  },
  cache: {
    title: 'Clean up the build cache',
    project: 'web',
    agent: 'claude',
    you: 'The build folder is 3 GB. Can you clean it up and make sure the build still works?',
    steps: [
      { usage: 62_000 },
      {
        say: 'Most of it is `.turbo`, 2.6 GB of old cache. The rest is `dist`. Both are rebuilt from source, so it is safe to remove them.'
      },
      { looked: 4 },
      { say: 'I will remove both, then run one clean build to check.' },
      { command: 'rm -rf dist .turbo && bun run build' }
    ]
  }
} satisfies Record<string, Chat>

/** Chats a flow asks for by itself (`POST /tour/chat?id=`), because Home is drawn without them. */
export const EXTRA = {
  links: {
    title: 'Check every link on the landing page',
    project: 'web',
    agent: 'claude',
    you: 'Before we ship, check that no link on the landing page is dead.',
    steps: [
      { usage: 62_000 },
      {
        say: 'There are 46 pages. I will read each one, collect its links and test them against the pages that exist.'
      },
      { read: 46 },
      { command: LONG_COMMAND }
    ]
  },
  form: {
    title: 'Give the login test a database',
    project: 'api',
    agent: 'claude',
    you: 'The login test fails once a day. Find out why.',
    steps: [
      {
        say: 'It waits 200 ms for a redirect that sometimes takes 300. I changed it to wait for the page and not for the clock.'
      },
      { edits: [edit('tests/login.spec.ts', 6, 4)] },
      {
        form: 'Where can the test keep its data?',
        why: 'It needs its own database, so other tests do not change it.',
        field: 'Database name',
        value: 'login_test',
        toggle: 'Empty it after each run'
      }
    ]
  },
  plan: {
    title: 'Plan the upload limit',
    project: 'api',
    agent: 'codex',
    you: 'Add a rate limit to the upload route. Keep it simple.',
    steps: [
      { usage: 62_000 },
      {
        say: 'A token bucket per user fits here. The limit goes in the config, so you can change it without a deploy.'
      },
      { read: 7 },
      { say: 'The route has no user when the token is old. I will count those by address.' },
      { ready: RATE_PLAN }
    ]
  },
  issues: {
    title: 'Fix the three oldest bugs',
    project: 'web',
    agent: 'codex',
    you: 'Fix the three oldest bugs on our board.',
    steps: [
      {
        say: 'I cannot see the board from here. It is in Linear, and Studio has no connector for it yet.'
      },
      { install: { name: 'Linear', url: 'https://mcp.linear.app/mcp' } }
    ]
  }
} satisfies Record<string, Chat>

/** Asked in an open chat: a longer answer, which comes in while the person reads it. */
export const ASKED = {
  you: 'How does it follow the phone?',
  steps: [
    { read: 2 },
    {
      type: `The switch has three places, and **System** is the first one.

1. On *System* the page asks the browser what the phone uses.
2. When the phone changes at sunset, the page changes with it.
3. A tap on *Light* or *Dark* keeps that choice on this device.

This is all there is to it:

\`\`\`ts
const dark = matchMedia('(prefers-color-scheme: dark)')
dark.addEventListener('change', () => apply(theme))
\`\`\`

Nothing blinks on the first load, because the script runs before the page is drawn. Do you want a test for the change at sunset too?`
    }
  ]
} satisfies { you: string; steps: Step[] }

/** Asked in an open chat: a picture that an iPhone cannot show. */
export const ASKED_LARGE = {
  you: 'Draw me a map of all pages.',
  steps: [{ say: 'Here is the map, with every page on it.\n\n' }, { large: 'map.png' }]
} satisfies { you: string; steps: Step[] }

export const CHATS: Record<string, Chat> = { ...QUIET, ...LIVE, ...EXTRA }

const address = (id: string, name: string, url: string, enabled = true) => ({
  id: `tour-${id}`,
  type: 'http',
  name,
  url,
  headers: [],
  enabled
})

/** The connectors of the computer, as `shared/lww/acp/mcp-servers` holds them. */
export const CONNECTORS = [
  address('linear', 'Linear', 'https://mcp.linear.app/mcp'),
  address('github', 'GitHub', 'https://api.githubcopilot.com/mcp'),
  address('sentry', 'Sentry', 'https://mcp.sentry.dev/mcp'),
  address('supabase', 'Supabase', 'https://mcp.supabase.com/mcp'),
  address('notion', 'Notion', 'https://mcp.notion.com/mcp', false),
  {
    id: 'tour-files',
    type: 'stdio',
    name: 'Design files',
    command: 'npx',
    args: ['design-files-mcp'],
    env: [],
    enabled: false
  }
]

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

function pull(
  number: number,
  title: string,
  ago: number,
  now: 'running' | 'passed' | 'failed' | 'draft' | 'merged'
): Item {
  const when: When = { ago }
  const check = (name: string, bucket: Check['bucket'], state: Check['state'], job: number) => ({
    name,
    workflow: 'CI',
    bucket,
    state,
    runId: 9_200_000_000 + number,
    jobId: 42_000_000_000 + number * 10 + job,
    log: [`Run ${name}`]
  })
  const checks: Record<typeof now, Check[]> = {
    running: [
      check('lint', 'pass', 'SUCCESS', 1),
      check('unit', 'pending', 'PENDING', 2),
      check('build', 'pending', 'PENDING', 3)
    ],
    passed: [check('lint', 'pass', 'SUCCESS', 1), check('unit', 'pass', 'SUCCESS', 2)],
    failed: [check('lint', 'pass', 'SUCCESS', 1), check('unit', 'fail', 'FAILURE', 2)],
    draft: [],
    merged: [check('unit', 'pass', 'SUCCESS', 2)]
  }
  return {
    id: `PR_tour${number}`,
    number,
    title,
    state: now === 'merged' ? 'MERGED' : 'OPEN',
    stateReason: null,
    author: 'octo',
    body: title,
    labels: [],
    assignees: [],
    created: when,
    updated: when,
    comments: [],
    events: [],
    pr: {
      draft: now === 'draft',
      head: `pr-${number}`,
      base: 'main',
      headSha: `${number}`.padEnd(40, 'a'),
      additions: 42,
      deletions: 7,
      changedFiles: 3,
      mergeable: 'MERGEABLE',
      mergeStateStatus: now === 'draft' ? 'DRAFT' : now === 'failed' ? 'UNSTABLE' : 'CLEAN',
      autoMerge: false,
      reviewRequested: [],
      checks: checks[now],
      threads: []
    }
  }
}

/** The GitHub repository of troupe-web, seen by `octo`. */
export function github(): State {
  return {
    ...freshState(),
    name: 'troupe-web',
    viewer: 'octo',
    items: [
      pull(512, 'Add dark mode to settings', 20, 'running'),
      pull(509, 'Move uploads to object storage', 2 * HOUR, 'passed'),
      pull(507, 'Rate limit the upload route', 5 * HOUR, 'failed'),
      pull(498, 'Bump the test runner', 5 * DAY, 'draft'),
      pull(482, 'Upgrade to React 20', DAY, 'merged'),
      pull(477, 'Swap the icon set', 6 * DAY, 'merged')
    ]
  }
}
