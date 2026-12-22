export type DashboardKey = 'growth' | 'partner' | 'adoption' | 'health'
export type Audience = 'marketing' | 'investors' | 'partners' | 'product' | 'app health'

export interface DashboardSpec {
  key: DashboardKey
  name: string
  description: string
}

export type View =
  | { kind: 'table' }
  | { kind: 'line' | 'bars'; x: string; y: readonly string[] }
  | { kind: 'stacked'; x: string; y: string; by: string }

export interface InsightSpec {
  /** Identifies the insight in PostHog and names its file in `queries/`. */
  key: string
  dashboard: DashboardKey
  audience: Audience
  name: string
  question: string
  /** What the number leaves out or counts too much. */
  bias: string
  view: View
}

export interface AlertSpec {
  insight: string
  name: string
  column: string
  label: string
}

export const DASHBOARDS: readonly DashboardSpec[] = [
  {
    key: 'growth',
    name: 'Troupe: Growth',
    description:
      'Installs, active use, retention and where people come from. Usage numbers cover only installs that saw the notice and left usage stats on.'
  },
  {
    key: 'partner',
    name: 'Troupe: Agents and models',
    description:
      'Turns and tokens per agent and model. Token counts are a lower bound for Claude and Codex.'
  },
  {
    key: 'adoption',
    name: 'Troupe: Feature adoption',
    description: 'Which agents and features active installs use.'
  },
  {
    key: 'health',
    name: 'Troupe: App health',
    description:
      'Crashes, failures and speed, by version. Error reports are opt-in, so a rate covers only installs that started with them on. Everything else is a count of affected installs.'
  }
]

export const INSIGHTS: readonly InsightSpec[] = [
  {
    key: 'active-installs',
    dashboard: 'growth',
    audience: 'investors',
    name: 'Active installs: day, 7 days, 30 days',
    question: 'How many installs send prompts, per day, week and month?',
    bias: 'Installs, not people. Leaves out installs without the notice or with usage stats off, and a first chat that is closed within seconds.',
    view: { kind: 'line', x: 'day', y: ['active_today', 'active_7_days', 'active_30_days'] }
  },
  {
    key: 'people',
    dashboard: 'growth',
    audience: 'investors',
    name: 'Active installs and the people behind them',
    question: 'How many different people are behind the active installs?',
    bias: 'A person is known only when the install is linked to Troupe Connect, so linked people is a floor.',
    view: { kind: 'line', x: 'week', y: ['active_installs', 'linked_installs', 'linked_people'] }
  },
  {
    key: 'retention',
    dashboard: 'growth',
    audience: 'investors',
    name: 'Retention by install week',
    question: 'What share of new installs still sends prompts in week 2, 3, 4 and later?',
    bias: 'An install from before telemetry starts as new when it first reports. Reset ID makes a new install and ends the old one. Empty cells are not finished yet.',
    view: { kind: 'table' }
  },
  {
    key: 'activation-funnel',
    dashboard: 'growth',
    audience: 'investors',
    name: 'From install to week 4',
    question: 'Where do new installs stop: chat, prompt, week 2 or week 4?',
    bias: 'A chat that is closed within seconds is lost, so steps 2 and 3 are a little low. Only installs that are at least 28 days old count.',
    view: { kind: 'bars', x: 'stage', y: ['installs'] }
  },
  {
    key: 'acquisition',
    dashboard: 'growth',
    audience: 'marketing',
    name: 'Where new installs heard about Troupe',
    question: 'Which channels bring installs?',
    bias: 'An optional answer from onboarding. Upgraded installs were never asked and show as no answer.',
    view: { kind: 'bars', x: 'source', y: ['installs'] }
  },
  {
    key: 'website-sources',
    dashboard: 'growth',
    audience: 'marketing',
    name: 'Website page loads and download clicks by campaign',
    question: 'Which campaigns bring page loads and download clicks?',
    bias: 'Page loads, not visitors. A campaign is lost after the first full page load. Browsers with GPC or Do Not Track send nothing. Cannot be joined to installs.',
    view: { kind: 'table' }
  },
  {
    key: 'download-clicks',
    dashboard: 'growth',
    audience: 'marketing',
    name: 'Website download clicks by platform',
    question: 'Which builds do people click to download?',
    bias: 'Clicks, not finished downloads or people. Links to the GitHub releases page do not count.',
    view: { kind: 'stacked', x: 'week', y: 'clicks', by: 'build' }
  },
  {
    key: 'release-downloads',
    dashboard: 'growth',
    audience: 'marketing',
    name: 'GitHub downloads per stable release',
    question: 'How often is each stable release downloaded, and for which platform?',
    bias: 'Downloads, not installs: bots and repeats count, and so do updates on Windows, Linux and servers, which fetch the same files. No nightly builds. As fresh as the last run of github-downloads.ts.',
    view: { kind: 'stacked', x: 'release', y: 'downloads', by: 'platform' }
  },
  {
    key: 'pings-by-version',
    dashboard: 'growth',
    audience: 'product',
    name: 'Daily pings by version',
    question: 'How fast do computers move to a new version?',
    bias: 'Pings, not users: each ping has a new random ID. A computer sends one per UTC day while Troupe runs. CI and Do Not Track send none.',
    view: { kind: 'stacked', x: 'day', y: 'pings', by: 'release' }
  },
  {
    key: 'pings-by-platform',
    dashboard: 'growth',
    audience: 'product',
    name: 'Daily pings by system and surface',
    question: 'On which systems does Troupe run, and as desktop app or server?',
    bias: 'Pings, not users: each ping has a new random ID. A computer with the desktop app and a server sends two.',
    view: { kind: 'stacked', x: 'day', y: 'pings', by: 'platform' }
  },
  {
    key: 'ping-coverage',
    dashboard: 'growth',
    audience: 'investors',
    name: 'Daily pings beside installs with usage stats',
    question: 'How much of the running base do the usage charts see?',
    bias: 'The gap mixes three things: usage stats turned off, a notice nobody has seen, and computers that run Troupe without using it.',
    view: { kind: 'line', x: 'day', y: ['pings', 'installs_with_usage_events'] }
  },
  {
    key: 'opt-out',
    dashboard: 'growth',
    audience: 'product',
    name: 'Usage stats turned off, by install week',
    question: 'What share of installs turns usage stats off later?',
    bias: 'A floor. Saying no in the notice sends nothing, and neither does Do Not Track.',
    view: { kind: 'table' }
  },
  {
    key: 'turns-by-agent',
    dashboard: 'partner',
    audience: 'partners',
    name: 'Turns per week by agent',
    question: 'How much work does each agent do in Troupe?',
    bias: 'Not prompts that a person typed: sub-agents, automations and the turns Troupe starts to wake a parent count too. The current week is still filling.',
    view: { kind: 'stacked', x: 'week', y: 'turns', by: 'agent' }
  },
  {
    key: 'turns-by-model',
    dashboard: 'partner',
    audience: 'partners',
    name: 'Turns per week by model',
    question: 'Which models do the work?',
    bias: 'A turn counts once, under its main model, so helper models look smaller than they are. Unlisted models show as custom. The current week is still filling.',
    view: { kind: 'stacked', x: 'week', y: 'turns', by: 'model' }
  },
  {
    key: 'tokens-by-model',
    dashboard: 'partner',
    audience: 'partners',
    name: 'Tokens per week by model',
    question: 'How many tokens does each model process through Troupe?',
    bias: 'A lower bound for Claude and Codex, which do not report all sub-agent tokens. Agents that report no tokens are missing. Cache tokens count, thinking tokens are not added.',
    view: { kind: 'stacked', x: 'week', y: 'tokens', by: 'model' }
  },
  {
    key: 'agent-model-usage',
    dashboard: 'partner',
    audience: 'partners',
    name: 'Agent and model details, last 28 days',
    question: 'What does each agent and model pair do, and does the agent report tokens?',
    bias: 'Tokens are a lower bound for Claude and Codex. A helper model can have tokens and 0 turns. Codex thinking tokens are inside the output.',
    view: { kind: 'table' }
  },
  {
    key: 'agent-share',
    dashboard: 'partner',
    audience: 'partners',
    name: 'Share of active installs per agent, last 28 days',
    question: 'What share of active installs uses each agent?',
    bias: 'Adds up to more than 100 percent, because an install can use several agents. Needs one finished turn.',
    view: { kind: 'bars', x: 'agent', y: ['pct_of_active'] }
  },
  {
    key: 'chats-by-agent',
    dashboard: 'adoption',
    audience: 'product',
    name: 'Chats started per week by agent',
    question: 'Which agents do people pick for a new chat?',
    bias: 'Chats, not installs, so a few heavy users can lead. Agents outside the public registry show as custom.',
    view: { kind: 'stacked', x: 'week', y: 'chats', by: 'agent' }
  },
  {
    key: 'feature-share',
    dashboard: 'adoption',
    audience: 'investors',
    name: 'Share of active installs per feature, last 28 days',
    question: 'Which features do active installs use?',
    bias: 'MCP servers added by hand in Settings are missing. Sub-agents and terminals come from the weekly heartbeat, so a new install shows after 7 days.',
    view: { kind: 'bars', x: 'feature', y: ['pct_of_active'] }
  },
  {
    key: 'connect-people',
    dashboard: 'adoption',
    audience: 'investors',
    name: 'People using Troupe Connect per week',
    question: 'How many people sign up for Connect, link a computer and use the relay?',
    bias: 'People, because Connect sends one hash per account. Independent of the usage stats switch. A direct route without the relay is not visible.',
    view: { kind: 'line', x: 'week', y: ['signed_up', 'linked_a_computer', 'used_the_relay'] }
  },
  {
    key: 'weekly-intensity',
    dashboard: 'adoption',
    audience: 'investors',
    name: 'Chats per install per week',
    question: 'How deeply do installs use Troupe?',
    bias: 'Leaves out weeks without a chat. Chats started by sub-agents do not count.',
    view: { kind: 'line', x: 'week', y: ['median_chats', 'p90_chats'] }
  },
  {
    key: 'onboarding-project',
    dashboard: 'adoption',
    audience: 'product',
    name: 'Last onboarding step: project picked or skipped',
    question: 'Do new users open a project in setup?',
    bias: 'Only installs that reached the last step. Usage stats start after the notice, so nothing shows who left setup before it.',
    view: { kind: 'bars', x: 'outcome', y: ['installs'] }
  },
  {
    key: 'crash-installs',
    dashboard: 'health',
    audience: 'app health',
    name: 'Installs with a crash or an app error per day',
    question: 'How many installs crash or hit an app error?',
    bias: 'Only installs that turned error reports on, and not a rate: see crash-free installs by version for that.',
    view: { kind: 'stacked', x: 'day', y: 'installs', by: 'kind' }
  },
  {
    key: 'crash-free-by-version',
    dashboard: 'health',
    audience: 'app health',
    name: 'Crash-free installs by version',
    question: 'Did a release start to crash?',
    bias: 'Host process only, on installs that started with error reports on: a small, self-chosen group, not all users. Counts every panic, also one that Troupe survives. A build that never starts reports nothing. Reports turned off later look crash-free. All builds of one nightly version share a row.',
    view: { kind: 'table' }
  },
  {
    key: 'crashes-by-version',
    dashboard: 'health',
    audience: 'app health',
    name: 'Crashes and errors by version and program',
    question:
      'Which version and which program crash: the host, a browser page or a desktop client?',
    bias: 'Counts, not a rate, so a version with more users shows more. Opt-in reports only. Unknown: old crash files, and pages the host did not serve or the browser restored. An old cached page can show the newer version of the server.',
    view: { kind: 'table' }
  },
  {
    key: 'agent-failures-by-version',
    dashboard: 'health',
    audience: 'app health',
    name: 'Agent failures by version',
    question: 'Did a release break an agent?',
    bias: 'The rate covers installs that started the version with error reports on, whether they use the agent or not, so compare one agent between versions, not agents with each other. A new agent release can cause it too.',
    view: { kind: 'table' }
  },
  {
    key: 'top-errors',
    dashboard: 'health',
    audience: 'app health',
    name: 'Top crashes and errors, last 28 days',
    question: 'Which bugs hit the most installs?',
    bias: 'Grouped by message text. The Error tracking page groups by stack trace. Opt-in reports only.',
    view: { kind: 'table' }
  },
  {
    key: 'agent-failures',
    dashboard: 'health',
    audience: 'app health',
    name: 'Installs with an agent failure, last 28 days',
    question: 'Which agents fail, at which stage, on how many installs?',
    bias: 'Not a rate: failures are opt-in reports. Troupe starts the saved agent early, so a failure needs no user action.',
    view: { kind: 'table' }
  },
  {
    key: 'save-and-update-failures',
    dashboard: 'health',
    audience: 'app health',
    name: 'Installs with a failed save or update per week',
    question: 'How many installs cannot save a chat or cannot update?',
    bias: 'Opt-in reports only. Update failures come from troupe-server, not from the desktop app.',
    view: { kind: 'stacked', x: 'week', y: 'installs', by: 'failure' }
  },
  {
    key: 'speed',
    dashboard: 'health',
    audience: 'app health',
    name: 'Startup and chat open time per week',
    question: 'Does Troupe get slower?',
    bias: 'All versions together. Installs that start often weigh more. An open that takes over 60 seconds is not reported.',
    view: {
      kind: 'line',
      x: 'week',
      y: ['startup_p50_ms', 'startup_p95_ms', 'chat_open_p50_ms', 'chat_open_p95_ms']
    }
  },
  {
    key: 'speed-by-version',
    dashboard: 'health',
    audience: 'app health',
    name: 'Startup and chat open time by version',
    question: 'Is a new version slower than the one before?',
    bias: 'All systems together, so a different mix of computers moves it too. Look at the number of starts and opens first. Rune desktop has its own version in the chat opens. Unknown: older builds, and pages the host did not serve or the browser restored.',
    view: { kind: 'table' }
  },
  {
    key: 'chat-open-by-client',
    dashboard: 'health',
    audience: 'app health',
    name: 'Chat open time by client, last 28 days',
    question: 'Which client opens chats fastest, and how many installs use it?',
    bias: 'Steps of 50 ms. An install that uses two clients counts for both. Opens in the last 30 seconds before a client closes are lost.',
    view: { kind: 'table' }
  },
  {
    key: 'memory',
    dashboard: 'health',
    audience: 'app health',
    name: 'Memory of the Troupe process per week',
    question: 'Does Troupe use more memory over time?',
    bias: 'Linux only. One sample per install per week, taken when the heartbeat leaves, so it is not always idle.',
    view: { kind: 'line', x: 'week', y: ['p50_mb', 'p95_mb'] }
  },
  {
    key: 'crash-spike',
    dashboard: 'health',
    audience: 'app health',
    name: 'Alert check: crashes doubled since yesterday',
    question: 'Did crashes jump on the last finished day?',
    bias: 'Starts at 3 installs, a guess until there is real traffic. Opt-in reports only. Crashes by version shows which release it is.',
    view: { kind: 'table' }
  },
  {
    key: 'agent-failure-spike',
    dashboard: 'health',
    audience: 'app health',
    name: 'Alert check: agent failures doubled since yesterday',
    question: 'Did failures of one agent jump on the last finished day?',
    bias: 'Starts at 3 installs, a guess until there is real traffic. Opt-in reports only.',
    view: { kind: 'table' }
  }
]

export const ALERTS: readonly AlertSpec[] = [
  {
    insight: 'crash-spike',
    name: 'Troupe: crashes doubled',
    column: 'spike',
    label: 'client'
  },
  {
    insight: 'agent-failure-spike',
    name: 'Troupe: failures of an agent doubled',
    column: 'spike',
    label: 'agent'
  }
]
