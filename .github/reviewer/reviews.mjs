// The reviews this workflow posts come from the Actions token's bot user.
const BOT_LOGIN = 'github-actions[bot]'
export const REVIEWS_PER_PAGE = 100

// Every review this workflow posts ends with `<!-- termul-reviewer:<sha> -->`.
// The prefix alone matches a review of any commit: Thermo reviews a PR once, so
// a review of an earlier commit also means "already reviewed".
export const MARKER_PREFIX = '<!-- termul-reviewer:'

// True when github-actions[bot] already posted a review whose body carries
// `marker`. Reviews from anyone else are ignored, so a user cannot paste the
// marker to suppress a review. `fetchPage(page)` returns one page (1-based) of
// the PR's reviews. Pages are read until one comes back short.
export async function hasBotReview(fetchPage, marker) {
  for (let page = 1; ; page++) {
    const reviews = await fetchPage(page)
    const found = reviews.some(
      (r) =>
        r.user?.login === BOT_LOGIN &&
        r.user?.type === 'Bot' &&
        typeof r.body === 'string' &&
        r.body.includes(marker)
    )
    if (found) return true
    if (reviews.length < REVIEWS_PER_PAGE) return false
  }
}

// Claude Agent SDK error codes (SDKAssistantMessageError) that mean the
// provider refused the run: a bad or revoked key, billing or a quota, a model
// it no longer offers, or the service being down.
const PROVIDER_ERRORS = new Set([
  'authentication_failed',
  'oauth_org_not_allowed',
  'account_on_hold',
  'verification_required',
  'billing_error',
  'rate_limit',
  'overloaded',
  'model_not_found',
  'server_error',
  'cloud_credential_error'
])

// The RunError shape for a provider error code reported by the SDK (on an
// assistant message's `error` or an API-error result), or undefined for any
// other code.
export function providerRunError(code, message) {
  if (!PROVIDER_ERRORS.has(code)) return undefined
  return { code, message: String(message ?? code) }
}

// True when the run failed at the provider before the reviewer did any work,
// so retrying with the next API key can help.
export function shouldTryNextKey({ status, error, tools, tokens, findings }) {
  return (
    findings === undefined &&
    status === 'error' &&
    tools === 0 &&
    tokens === 0 &&
    providerRunError(error?.code, error?.message) !== undefined
  )
}

// How a review ends, from the last turn's status and error plus the tool calls
// and tokens of every turn. `findings` stays undefined until post_findings
// records them. This job is advisory, so a provider that failed before the
// reviewer did any work skips the review instead of failing the PR.
export function reviewOutcome({ status, error, tools, tokens, findings }) {
  if (findings !== undefined) return { kind: 'post' }
  const cause = `${error?.code ?? 'unknown'}: ${error?.message ?? 'no error details'}`
  if (status === 'error' && tools === 0 && tokens === 0) {
    return { kind: 'skip', message: `Thermo Review could not run: ${cause}` }
  }
  const detail = error === undefined ? '' : ` ${cause}`
  return { kind: 'fail', message: `Run ended (${status}) without calling post_findings.${detail}` }
}

// Earlier rounds of this PR, so the reviewer does not report again what an
// earlier round already reported and the author fixed or rebutted.
const TRUSTED_ASSOCIATIONS = new Set(['OWNER', 'MEMBER', 'COLLABORATOR'])
const MARKER_RE = /<!-- termul-reviewer:([0-9a-f]{7,40}) -->/
const FINDING_RE = /^- \*\*(high|medium|low)\*\* `([^`]+)` — (.+)$/
export const MAX_COMMENT_CHARS = 2_000
export const MAX_DISCUSSION_CHARS = 30_000

const clip = (text, max) => (text.length > max ? `${text.slice(0, max)} …[clipped]` : text)

// The findings listed in one Thermo review body: severity, file:line, title and
// the detail line under it.
export function parseThermoFindings(body) {
  const lines = String(body ?? '').split('\n')
  const findings = []
  for (const [index, line] of lines.entries()) {
    const match = FINDING_RE.exec(line)
    if (match === null) continue
    const detail = lines[index + 1]?.startsWith('  ') ? lines[index + 1].trim() : ''
    findings.push({ severity: match[1], location: match[2], title: match[3], detail })
  }
  return findings
}

const isBotReview = (r) => r.user?.login === BOT_LOGIN && r.user?.type === 'Bot'
const isTrusted = (item) =>
  item.user?.type !== 'Bot' &&
  TRUSTED_ASSOCIATIONS.has(item.author_association) &&
  typeof item.body === 'string' &&
  item.body.trim() !== ''

// One prompt section with Thermo's findings on earlier commits and what people
// with write access said on the PR, oldest first. Comments from bots and from
// people without write access are left out: they are untrusted input that
// could talk the reviewer out of a real bug. When the section is too long the
// oldest comments go first; earlier findings are always kept.
export function discussionSection({ reviews, comments, headSha }) {
  const rounds = []
  for (const review of reviews) {
    if (!isBotReview(review)) continue
    const sha = MARKER_RE.exec(review.body ?? '')?.[1]
    if (sha === undefined || sha === headSha) continue
    const findings = parseThermoFindings(review.body)
    if (findings.length === 0) continue
    rounds.push(
      [
        `Thermo on ${sha.slice(0, 7)} (${review.submitted_at ?? 'unknown time'}):`,
        ...findings.map(
          (f) =>
            `- ${f.severity} ${f.location} — ${clip(f.title, 200)}${f.detail ? `\n  ${clip(f.detail, 600)}` : ''}`
        )
      ].join('\n')
    )
  }

  const said = [
    ...reviews
      .filter(isTrusted)
      .map((r) => ({ at: r.submitted_at, who: r.user.login, body: r.body })),
    ...comments
      .filter(isTrusted)
      .map((c) => ({ at: c.created_at, who: c.user.login, body: c.body }))
  ]
    .sort((a, b) => String(a.at).localeCompare(String(b.at)))
    .map(
      (c) =>
        `<comment author="${c.who}" at="${c.at}">\n${clip(c.body.trim(), MAX_COMMENT_CHARS)}\n</comment>`
    )

  if (rounds.length === 0 && said.length === 0) return ''
  const head = rounds.join('\n\n')
  const kept = []
  let size = head.length
  for (let i = said.length - 1; i >= 0; i--) {
    if (size + said[i].length > MAX_DISCUSSION_CHARS) break
    kept.unshift(said[i])
    size += said[i].length
  }
  const dropped = said.length - kept.length
  return [
    '<earlier_rounds>',
    head || '(no earlier Thermo findings)',
    '',
    dropped > 0 ? `(${dropped} older comments left out)` : '',
    ...kept,
    '</earlier_rounds>'
  ]
    .filter((line, i, all) => line !== '' || all[i - 1] !== '')
    .join('\n')
}

const MAX_LISTED_FILES = 100

// The first `max` characters of a diff that is too long for the prompt.
// `coverage` is null for a whole diff. For a cut one it counts the files and
// names those that were cut or left out.
export function truncateDiff(text, max) {
  if (text.length <= max) return { text, coverage: null }
  const files = [...text.matchAll(/^diff --git "?a\/(.+?)"? "?b\/(.+?)"?$/gm)]
  const whole = files.filter((_, i) => (files[i + 1]?.index ?? text.length) <= max).length
  return {
    text: `${text.slice(0, max)}\n…[truncated]\n`,
    coverage: { total: files.length, omitted: files.slice(whole).map((file) => file[2]) }
  }
}

// The diff with the widest context that fits in `max`. A diff that is too long
// even with the narrowest context is truncated here: GitHub refuses to serve
// the diff of a PR with more than 300 files or 20,000 lines.
// `diffWith(unified)` returns the diff with that many lines of context.
export function fitDiff(diffWith, max) {
  let text = ''
  for (const unified of [15, 8, 3]) {
    text = diffWith(unified)
    if (text.length <= max) return { text, coverage: null, unified }
  }
  return { ...truncateDiff(text, max), unified: 3 }
}

// No findings in a part of the diff is no CLEAN verdict for the PR.
export function verdict(findings, coverage) {
  if (findings.length > 0) return 'FINDINGS'
  return coverage ? 'PARTIAL' : 'CLEAN'
}

// The lines that say which files a truncated review did not read in full.
export function coverageLines(coverage) {
  if (!coverage) return []
  const { total, omitted } = coverage
  const listed = omitted.slice(0, MAX_LISTED_FILES)
  const more = omitted.length - listed.length
  return [
    '',
    `**Partial review:** the diff was too long. ${omitted.length} of ${total} files were not reviewed in full.`,
    '',
    '<details><summary>Files not reviewed in full</summary>',
    '',
    ...listed.map((file) => `- \`${file.replace(/[`\r\n]/g, '')}\``),
    ...(more > 0 ? [`- and ${more} more`] : []),
    '',
    '</details>'
  ]
}
