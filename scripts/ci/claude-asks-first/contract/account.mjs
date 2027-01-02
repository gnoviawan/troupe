// What Troupe reads of a Claude account: plan limits on the wire, the usage
// read of the SDK, and the sign-in of the CLI. The login is made up, and the
// only server that Claude reaches is the one on localhost.
import { existsSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import {
  endGroup,
  environment,
  expect,
  makePlace,
  startGroup,
  until,
  withAdapter
} from './harness.mjs'
import { say, startModel } from './model.mjs'

const PLAN = 'max'
const USAGE_METHOD = 'usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET'

/** The file in which Claude keeps a login on Linux. */
const signedIn = () => ({
  '.credentials.json': {
    claudeAiOauth: {
      accessToken: 'made-up-login',
      refreshToken: 'made-up-renewal',
      expiresAt: Date.now() + 24 * 3600 * 1000,
      scopes: ['user:inference', 'user:profile'],
      subscriptionType: PLAN
    }
  }
})

const inAnHour = () => Math.floor(Date.now() / 1000) + 3600

/** How the API refuses a request once the 5-hour window is used up. */
function usedUp(resetsAt) {
  const window = {
    status: 'rejected',
    reset: resetsAt,
    'representative-claim': 'five_hour',
    '5h-status': 'rejected',
    '5h-reset': resetsAt,
    '5h-utilization': '1.0',
    'overage-status': 'rejected',
    'overage-disabled-reason': 'org_level_disabled'
  }
  const headers = Object.fromEntries(
    Object.entries(window).map(([name, value]) => [
      `anthropic-ratelimit-unified-${name}`,
      String(value)
    ])
  )
  return {
    status: 429,
    headers: { ...headers, 'retry-after': '3600', 'x-should-retry': 'false' },
    body: {
      type: 'error',
      error: { type: 'rate_limit_error', message: 'This request would exceed the rate limit.' }
    }
  }
}

const withLimit = (resetsAt) => ({
  files: signedIn(),
  signedIn: true,
  answer: ({ last }) => (last.includes('LIMIT') ? usedUp(resetsAt) : say('ok'))
})

const isUsedUp = (limit, resetsAt) => limit?.status === 'rejected' && limit.resetsAt === resetsAt

async function earlyLimit(run) {
  const resetsAt = inAnHour()
  await withAdapter(run, withLimit(resetsAt), async ({ tryPrompt, sessionId }) => {
    const answer = await tryPrompt(sessionId, 'LIMIT')
    const data = answer.error?.data
    expect(data?.errorKind === 'rate_limit', 'no error with errorKind "rate_limit"', answer)
    expect(isUsedUp(data.rateLimit, resetsAt), 'no rejected rateLimit with resetsAt', answer)
  })
}

async function laterLimit(run) {
  const resetsAt = inAnHour()
  await withAdapter(run, withLimit(resetsAt), async (context) => {
    const { prompt, tryPrompt, sessionId, updatesOf } = context
    await prompt(sessionId, 'hello')
    // Only the update counts here: the error of a later turn may carry the
    // limit of the turn before.
    await tryPrompt(sessionId, 'LIMIT')
    const limits = () =>
      updatesOf(sessionId)
        .filter((update) => update.sessionUpdate === 'usage_update')
        .map((update) => update._meta?.['_claude/rateLimit'])
        .filter(Boolean)
    await until('a rejected _claude/rateLimit on a usage_update', () =>
      limits().some((limit) => isUsedUp(limit, resetsAt))
    ).catch((error) => expect(false, error.message, limits()))
  })
}

/** Reads the usage as the host does (src-tauri/src/acp/claude_agent/usage.rs). */
async function readUsage({ install, work }, files) {
  expect(existsSync(install.sdk), `the SDK is not at ${install.sdk}`)
  const { query } = await import(pathToFileURL(install.sdk).href)
  const place = makePlace(work, files)
  const model = await startModel()
  const abortController = new AbortController()
  const timer = setTimeout(() => abortController.abort(), 25_000)
  const idle = (async function* () {
    await new Promise(() => {})
  })()
  let session
  try {
    session = query({
      prompt: idle,
      options: {
        abortController,
        cwd: place.temp,
        env: environment(place, model),
        persistSession: false,
        mcpServers: {},
        strictMcpConfig: true,
        settingSources: []
      }
    })
    await session.initializationResult()
    expect(typeof session[USAGE_METHOD] === 'function', `the SDK has no ${USAGE_METHOD}`)
    const usage = await session[USAGE_METHOD]({ skipBehaviors: true })
    expect(usage && 'subscription_type' in usage, 'no subscription_type', usage)
    expect(typeof usage.rate_limits_available === 'boolean', 'no rate_limits_available', usage)
    return usage
  } finally {
    clearTimeout(timer)
    session?.close()
    model.close()
  }
}

async function usageRead(run) {
  const known = await readUsage(run, signedIn())
  expect(known.subscription_type === PLAN, `subscription_type is not "${PLAN}"`, known)
  expect(known.rate_limits_available === true, 'rate_limits_available is not true', known)
  // The host takes this pair for an account that is signed out.
  const unknown = await readUsage(run, {})
  expect(
    unknown.subscription_type === null && unknown.rate_limits_available === false,
    'a folder without a login does not read as signed out',
    unknown
  )
}

/** What the CLI says to a code without its second half. Older ones say the first. */
const INCOMPLETE = /Invalid code|doesn't look like the full code/
/** The link as the host finds it (src-tauri/src/acp/claude_agent/logins.rs). */
const LINK = /visit:[\s\S]*?(https:\/\/[^\s\p{Cc}]+)[\s\p{Cc}]/u

async function signIn({ install, work }) {
  expect(existsSync(install.cli), `the Claude CLI is not at ${install.cli}`)
  const place = makePlace(work)
  const model = await startModel()
  const cli = startGroup(install.cli, ['auth', 'login'], {
    cwd: place.temp,
    // As the host: no browser opens here.
    env: { ...environment(place, model), BROWSER: 'true' }
  })
  let output = ''
  let ended
  const keep = (chunk) => {
    output += chunk
  }
  cli.stdout.on('data', keep)
  cli.stderr.on('data', keep)
  cli.on('error', (error) => {
    ended = error.message
  })
  cli.on('exit', (code) => {
    ended = `exit ${code}`
  })
  const awaitOutput = async (what, pattern) => {
    const found = await until(what, () => pattern.exec(output) ?? ended).catch((error) =>
      expect(false, error.message, output)
    )
    expect(Array.isArray(found), `the CLI stopped (${ended}) before ${what}`, output)
    return found
  }
  try {
    const [, link] = await awaitOutput('a link after "visit:"', LINK)
    expect(URL.canParse(link), 'the link is no URL', link)
    // The second answer shows that the first refusal left the sign-in waiting.
    for (const code of ['incomplete', 'stillincomplete']) {
      output = ''
      cli.stdin.write(`${code}\n`)
      await awaitOutput('a known reply to an incomplete code', INCOMPLETE)
    }
    expect(!ended, `the CLI stopped (${ended}) after an incomplete code`, output)
  } finally {
    endGroup(cli)
    model.close()
  }
}

export const accountCases = [
  {
    name: 'a limit before the first usage is an error with errorKind and rateLimit',
    check: earlyLimit
  },
  { name: 'a later limit comes as _claude/rateLimit on a usage_update', check: laterLimit },
  {
    name: 'the SDK usage read gives rate_limits_available and subscription_type',
    check: usageRead
  },
  { name: '`claude auth login` prints a link and survives an incomplete code', check: signIn }
]
