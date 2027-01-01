// Talks to App Store Connect for the ios-testflight workflow. See README.md.
//   node testflight.mjs check | plan | distribute
import { appendFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { AppleError, createClient, readKey } from './apple.mjs'
import { appChanges, hasCommit, notesTitle, whatToTest } from './notes.mjs'
import { refusedKey, wrongShapes } from './secrets.mjs'

const BUNDLE_ID = 'dev.usetroupe.ios'
const EXTERNAL_GROUP = 'Nightly'
const INTERNAL_GROUP = 'Team'
const WORKFLOW = 'ios-testflight.yml'
const DAY = 24 * 60 * 60 * 1000
// A build stops working 90 days after its upload.
const RENEW_AFTER_DAYS = 30
const POLL = 60_000
const WAIT = 60 * 60_000

// Apple's external states of a build that outside testers have or will get.
const WITH_OUTSIDERS = [
  'WAITING_FOR_BETA_REVIEW',
  'IN_BETA_REVIEW',
  'BETA_APPROVED',
  'READY_FOR_BETA_TESTING',
  'IN_BETA_TESTING'
]

const SECRETS = {
  ASC_KEY_ID: 'the Key ID of the App Store Connect API key',
  ASC_ISSUER_ID: 'the Issuer ID shown above the list of team keys',
  ASC_KEY_P8: 'the whole text of the downloaded .p8 file',
  APPLE_TEAM_ID: 'the Team ID of the Apple Developer account'
}

export class Problem extends Error {}

/** `io` holds everything that reaches outside: env, fetch, now, sleep, say, git. */
export function connect(io) {
  const { keyId, issuerId, p8 } = secretsOf(io)
  return createClient({ keyId, issuerId, p8 }, io)
}

function secretsOf({ env }) {
  const secret = (name) => (env[name] ?? '').trim()
  return {
    keyId: secret('ASC_KEY_ID'),
    issuerId: secret('ASC_ISSUER_ID'),
    p8: secret('ASC_KEY_P8'),
    teamId: secret('APPLE_TEAM_ID')
  }
}

/**
 * Says which pieces of Apple's setup are there. Returns the app record, or null when not ready.
 * It only reads, unless `registerBundleId` asks it to fill in a missing bundle id.
 */
export async function check(io, { registerBundleId = false } = {}) {
  let ready = true
  const ok = (text) => io.say(`- OK: ${text}`)
  const missing = (text) => {
    ready = false
    io.say(`- MISSING: ${text}`)
  }
  const note = (text) => io.say(`- NOTE: ${text}`)

  for (const [name, meaning] of Object.entries(SECRETS)) {
    if ((io.env[name] ?? '').trim()) ok(`the secret ${name} is set.`)
    else missing(`the secret ${name}. It is ${meaning}.`)
  }
  if (!ready) {
    note('the key, the bundle id and the app record can only be checked once all secrets are set.')
    return null
  }

  const shapes = wrongShapes(secretsOf(io))
  const nameWrongShapes = () => {
    for (const [name, text] of Object.entries(shapes)) missing(`a usable ${name}: ${text}.`)
  }
  try {
    readKey(io.env.ASC_KEY_P8.trim())
  } catch {
    nameWrongShapes()
    missing(
      'a usable ASC_KEY_P8. It must be the whole text of the .p8 file, with its BEGIN and END lines.'
    )
    return null
  }

  const apple = connect(io)
  let app
  try {
    app = await findApp(apple)
  } catch (error) {
    if (!(error instanceof AppleError) || error.status >= 500) throw error
    if (error.status !== 401) {
      missing(explain(error))
      return null
    }
    nameWrongShapes()
    // Without a real Key ID there is nothing more to ask Apple.
    const asIndividual = shapes.ASC_KEY_ID ? 'refused' : await tryAsIndividualKey(io)
    if (asIndividual === 'refused' && Object.keys(shapes).length) {
      note('Apple refuses the key. Correct the above and run the check again.')
    } else {
      missing(refusedKey(asIndividual))
    }
    return null
  }
  ok('Apple accepts the key.')

  // Only a key that may manage users can use Apple's cloud signing for distribution.
  if (await allowed(() => apple.get('/v1/users', { limit: 1 }))) ok('the key has the Admin role.')
  else {
    missing('the Admin role on the key. Apple signs the app only for an Admin key. Make a new one.')
  }

  const known = await apple.get('/v1/bundleIds', { 'filter[identifier]': BUNDLE_ID, limit: 200 })
  if (known.data.some((id) => id.attributes.identifier === BUNDLE_ID)) {
    ok(`the bundle id ${BUNDLE_ID} is registered.`)
  } else if (!registerBundleId) {
    missing(`the bundle id ${BUNDLE_ID}. Run mode=release once, which registers it.`)
  } else {
    try {
      await apple.post('/v1/bundleIds', {
        data: {
          type: 'bundleIds',
          attributes: { identifier: BUNDLE_ID, name: 'Troupe iOS', platform: 'IOS' }
        }
      })
      ok(`the bundle id ${BUNDLE_ID} was missing and is registered now.`)
    } catch (error) {
      if (!(error instanceof AppleError)) throw error
      missing(`the bundle id ${BUNDLE_ID}, and it could not be registered. ${explain(error)}`)
    }
  }

  if (app) {
    ok('the app record exists.')
    await noteExternalTesting(apple, app, note)
  } else {
    missing(
      `the app record. Only a person can make it: App Store Connect, Apps, +, New App, platform iOS, bundle id ${BUNDLE_ID}, SKU ${BUNDLE_ID}, full access.`
    )
  }
  return ready ? app : null
}

/** Reads the same list once more, with the token that Apple wants for an individual key. */
async function tryAsIndividualKey(io) {
  const { keyId, p8 } = secretsOf(io)
  try {
    await findApp(createClient({ keyId, p8 }, io))
    return 'accepted'
  } catch (error) {
    if (!(error instanceof AppleError)) return 'unclear'
    // Apple knows the key when it says what the key may not do.
    return { 401: 'refused', 403: 'accepted' }[error.status] ?? 'unclear'
  }
}

async function noteExternalTesting(apple, app, note) {
  const group = (await groupsOf(apple, app)).find(isNightlyGroup)
  if (!group) {
    note(`no external group named "${EXTERNAL_GROUP}" yet, so builds go to the team only.`)
    return
  }
  const gaps = await reviewGaps(apple, app)
  if (gaps.length) note(`Apple's review for outside testers still needs: ${gaps.join(', ')}.`)
  if (!group.attributes.publicLinkEnabled) {
    note(`the group "${EXTERNAL_GROUP}" has no public link. Switch it on in TestFlight.`)
  }
}

/** What an error means for the person who set up the account. */
export function explain(error) {
  if (error.codes.some((code) => /AGREEMENT|CONTRACT/.test(code))) {
    return 'An agreement with Apple is missing or expired. The Account Holder must accept it at developer.apple.com/account or in App Store Connect, Business.'
  }
  if (error.status === 401) {
    return 'The key does not work. It was revoked, it is not a team key, or ASC_KEY_ID, ASC_ISSUER_ID and ASC_KEY_P8 do not belong together.'
  }
  if (error.status === 403) return `The key may not do this. ${error.message}`
  return error.message
}

async function allowed(request) {
  try {
    await request()
    return true
  } catch (error) {
    if (error instanceof AppleError && error.status === 403) return false
    throw error
  }
}

async function findApp(apple) {
  const { data } = await apple.get('/v1/apps', { 'filter[bundleId]': BUNDLE_ID, limit: 200 })
  return data.find((app) => app.attributes.bundleId === BUNDLE_ID) ?? null
}

async function groupsOf(apple, app) {
  const { data } = await apple.get('/v1/betaGroups', { 'filter[app]': app.id, limit: 200 })
  return data
}

function isTeamGroup(group) {
  return group.attributes.isInternalGroup && group.attributes.name === INTERNAL_GROUP
}

function isNightlyGroup(group) {
  return !group.attributes.isInternalGroup && group.attributes.name === EXTERNAL_GROUP
}

/** Newest first. */
async function newestBuilds(apple, app) {
  const { data } = await apple.get('/v1/builds', {
    'filter[app]': app.id,
    'filter[preReleaseVersion.platform]': 'IOS',
    sort: '-uploadedDate',
    limit: 200
  })
  return data
}

function isUsable(build) {
  return (
    !build.attributes.expired && ['PROCESSING', 'VALID'].includes(build.attributes.processingState)
  )
}

/** Build numbers are "<run number>.<attempt>" of this workflow. */
export function compareBuildNumbers(a, b) {
  const [left, right] = [a, b].map((version) => version.split('.').map(Number))
  for (let i = 0; i < Math.max(left.length, right.length); i++) {
    const difference = (left[i] ?? 0) - (right[i] ?? 0)
    if (difference) return difference
  }
  return 0
}

/** The commit a build was made from, or null when its run or the commit cannot be found. */
export async function commitOfBuild(version, io) {
  const run = Number(version.split('.')[0])
  for (let page = 1; page <= 10; page++) {
    const response = await io.fetch(
      `https://api.github.com/repos/${io.env.GITHUB_REPOSITORY}/actions/workflows/${WORKFLOW}/runs?per_page=100&page=${page}`,
      {
        headers: {
          Accept: 'application/vnd.github+json',
          Authorization: `Bearer ${io.env.GITHUB_TOKEN}`
        }
      }
    )
    if (!response.ok) throw new Problem(`GitHub answered ${response.status} for the list of runs.`)
    const runs = (await response.json()).workflow_runs
    const found = runs.find((candidate) => candidate.run_number === run)
    if (found) return hasCommit(found.head_sha, io.git) ? found.head_sha : null
    if (runs.length < 100 || runs.at(-1).run_number < run) return null
  }
  return null
}

/** Decides whether tonight needs an upload. */
export async function plan(io) {
  const app = await check(io, { registerBundleId: true })
  if (!app) throw new Problem('Not ready to upload. The list above says what is missing.')

  const buildNumber = `${io.env.GITHUB_RUN_NUMBER}.${io.env.GITHUB_RUN_ATTEMPT}`
  const builds = await newestBuilds(connect(io), app)
  const higher = builds.find((b) => compareBuildNumbers(b.attributes.version, buildNumber) >= 0)
  if (higher) {
    throw new Problem(
      `Apple already has build ${higher.attributes.version}, and this run would be ${buildNumber}. Build numbers must go up.`
    )
  }

  const { upload, reason } = await needsUpload(builds.find(isUsable), io)
  io.say(`- ${upload ? `UPLOAD build ${buildNumber}` : 'NO UPLOAD'}: ${reason}`)
  return { upload, buildNumber }
}

async function needsUpload(last, io) {
  if (!last) return { upload: true, reason: 'TestFlight has no working build.' }
  const { version, uploadedDate } = last.attributes
  const days = Math.floor((io.now() - Date.parse(uploadedDate)) / DAY)
  if (days >= RENEW_AFTER_DAYS) {
    return { upload: true, reason: `build ${version} is ${days} days old and would expire.` }
  }
  const from = await commitOfBuild(version, io)
  if (!from) return { upload: true, reason: `the commit of build ${version} is not known.` }
  return appChanges(from, io.env.GITHUB_SHA, io.git).changed
    ? { upload: true, reason: `the app changed since build ${version}.` }
    : { upload: false, reason: `the app did not change since build ${version}.` }
}

/**
 * Brings the newest build (or `io.env.BUILD_NUMBER`) to the testers. Safe to run again: it only
 * does what is not done yet, so a night without an upload finishes what an earlier night could not.
 */
export async function distribute(io) {
  const apple = connect(io)
  const app = await findApp(apple)
  if (!app) throw new Problem('The app record is gone.')

  const version =
    io.env.BUILD_NUMBER || (await newestBuilds(apple, app)).find(isUsable)?.attributes.version
  if (!version) throw new Problem('TestFlight has no working build.')
  const deadline = io.now() + WAIT
  const internal = await waitForBuild(apple, app, version, 'internalBuildState', deadline, io)
  const { build } = internal
  io.say(`- OK: Apple has processed build ${version}.`)

  await describeBuild(apple, app, build, io)
  if (internal.state === 'MISSING_EXPORT_COMPLIANCE') {
    throw new Problem(
      `Build ${version} waits for the encryption answer. Set ITSAppUsesNonExemptEncryption in the app's Info.plist; for this build, answer it in TestFlight.`
    )
  }

  const groups = await groupsOf(apple, app)
  await addToGroup(apple, build, groups.find(isTeamGroup) ?? (await createTeam(apple, app, io)), io)

  const nightly = groups.find(isNightlyGroup)
  if (!nightly) {
    io.say(`- NOTE: no external group named "${EXTERNAL_GROUP}", so no outside testers.`)
    return
  }
  const external = await waitForBuild(apple, app, version, 'externalBuildState', deadline, io)
  if (await submitForReview(apple, app, external, io)) {
    await addToGroup(apple, build, nightly, io)
  }
  const { publicLinkEnabled, publicLink } = nightly.attributes
  io.say(
    publicLinkEnabled
      ? `- OK: public link ${publicLink}`
      : `- NOTE: the group "${EXTERNAL_GROUP}" has no public link. Switch it on in TestFlight.`
  )
  await failOnRejection(apple, app)
}

async function addToGroup(apple, build, group, io) {
  const { name, isInternalGroup, hasAccessToAllBuilds } = group.attributes
  const { data: joined } = await apple.get('/v1/betaGroups', {
    'filter[builds]': build.id,
    limit: 200
  })
  const seesAll = isInternalGroup && hasAccessToAllBuilds
  if (!seesAll && !joined.some((other) => other.id === group.id)) {
    await apple.post(`/v1/builds/${build.id}/relationships/betaGroups`, {
      data: [{ type: 'betaGroups', id: group.id }]
    })
  }
  io.say(`- OK: build ${build.attributes.version} is in the group "${name}".`)
}

/** Waits until Apple has processed the build and `stateName`, one of its two TestFlight states. */
async function waitForBuild(apple, app, version, stateName, deadline, io) {
  for (;;) {
    const { data, included = [] } = await apple.get('/v1/builds', {
      'filter[app]': app.id,
      'filter[version]': version,
      'filter[preReleaseVersion.platform]': 'IOS',
      sort: '-uploadedDate',
      include: 'buildBetaDetail',
      limit: 1
    })
    const build = data[0]
    const state = build?.attributes.processingState
    if (state === 'VALID') {
      const detail = included.find((item) => item.type === 'buildBetaDetails')
      const testState = detail?.attributes[stateName]
      if (testState && testState !== 'PROCESSING') {
        return { build, detailId: detail.id, state: testState }
      }
    }
    const refusal = await uploadErrors(apple, app, version)
    if (refusal || state === 'FAILED' || state === 'INVALID') {
      throw new Problem(`Apple refused build ${version}: ${refusal || state}`)
    }
    if (io.now() >= deadline) {
      throw new Problem(
        `Apple is still processing build ${version} after an hour. The next run goes on from here.`
      )
    }
    await io.sleep(POLL)
  }
}

async function uploadErrors(apple, app, version) {
  const { data } = await apple.get(`/v1/apps/${app.id}/buildUploads`, {
    'filter[cfBundleVersion]': version,
    limit: 1
  })
  const state = data[0]?.attributes.state
  if (state?.state !== 'FAILED') return ''
  return (state.errors ?? []).map((e) => `${e.code}: ${e.description}`).join('; ') || 'FAILED'
}

async function describeBuild(apple, app, build, io) {
  const { version } = build.attributes
  const locale = app.attributes.primaryLocale
  const { data } = await apple.get('/v1/betaBuildLocalizations', {
    'filter[build]': build.id,
    limit: 200
  })
  const existing = data.find((item) => item.attributes.locale === locale)
  if (existing?.attributes.whatsNew?.startsWith(notesTitle(version))) return

  const previous = (await newestBuilds(apple, app)).find(
    (other) => isUsable(other) && compareBuildNumbers(other.attributes.version, version) < 0
  )
  const previousBuild = previous?.attributes.version
  const commit = await commitOfBuild(version, io)
  const from = previousBuild && (await commitOfBuild(previousBuild, io))
  const whatsNew = whatToTest({
    build: version,
    commit,
    previousBuild,
    changes: from && commit ? appChanges(from, commit, io.git) : null
  })
  if (existing) {
    await apple.patch(`/v1/betaBuildLocalizations/${existing.id}`, {
      data: { type: 'betaBuildLocalizations', id: existing.id, attributes: { whatsNew } }
    })
  } else {
    await apple.post('/v1/betaBuildLocalizations', {
      data: {
        type: 'betaBuildLocalizations',
        attributes: { locale, whatsNew },
        relationships: { build: { data: { type: 'builds', id: build.id } } }
      }
    })
  }
  io.say(`- OK: "What to Test" is written for build ${version}.`)
}

/** Makes the team's group and invites the Account Holder, once. Later its testers are yours. */
async function createTeam(apple, app, io) {
  const { data: team } = await apple.post('/v1/betaGroups', {
    data: {
      type: 'betaGroups',
      // Not every build at once: testers hear about a build after its text is written.
      attributes: { name: INTERNAL_GROUP, isInternalGroup: true, hasAccessToAllBuilds: false },
      relationships: { app: { data: { type: 'apps', id: app.id } } }
    }
  })
  try {
    const { data } = await apple.get('/v1/users', { 'filter[roles]': 'ACCOUNT_HOLDER', limit: 1 })
    const { username, firstName, lastName } = data[0].attributes
    await apple.post('/v1/betaTesters', {
      data: {
        type: 'betaTesters',
        attributes: { email: username, firstName, lastName },
        relationships: { betaGroups: { data: [{ type: 'betaGroups', id: team.id }] } }
      }
    })
    io.say(`- OK: made the group "${INTERNAL_GROUP}" and invited the Account Holder.`)
  } catch (error) {
    if (!(error instanceof AppleError)) throw error
    io.say(
      `- NOTE: made the group "${INTERNAL_GROUP}", but its testers must be added by hand in TestFlight. ${error.message}`
    )
  }
  return team
}

/** The names of the fields Apple's review needs and that are still empty. */
async function reviewGaps(apple, app) {
  const { data: review } = await apple.get(`/v1/apps/${app.id}/betaAppReviewDetail`)
  const { data: texts } = await apple.get(`/v1/apps/${app.id}/betaAppLocalizations`, { limit: 50 })
  const contact = review?.attributes ?? {}
  const needed = {
    'contact first name': contact.contactFirstName,
    'contact last name': contact.contactLastName,
    'contact phone': contact.contactPhone,
    'contact email': contact.contactEmail,
    'beta app description': texts.length && texts.every((text) => text.attributes.description),
    'feedback email': texts.some((text) => text.attributes.feedbackEmail),
    ...(contact.demoAccountRequired && {
      'sign-in name for the reviewer': contact.demoAccountName,
      'sign-in password for the reviewer': contact.demoAccountPassword
    })
  }
  return Object.keys(needed).filter((name) => !needed[name])
}

/** Returns whether the build may be in the external group. */
async function submitForReview(apple, app, { build, detailId, state }, io) {
  if (WITH_OUTSIDERS.includes(state)) {
    io.say(`- OK: Apple's review for outside testers: ${state}.`)
    return true
  }
  if (state !== 'READY_FOR_BETA_SUBMISSION') {
    throw new Problem(
      `Outside testers cannot get build ${build.attributes.version}: ${state}. TestFlight in App Store Connect says why.`
    )
  }
  const gaps = await reviewGaps(apple, app)
  if (gaps.length) {
    io.say(`- NOTE: not sent to Apple's review for outsiders. Still needed: ${gaps.join(', ')}.`)
    return false
  }
  await apple.patch(`/v1/buildBetaDetails/${detailId}`, {
    data: { type: 'buildBetaDetails', id: detailId, attributes: { autoNotifyEnabled: true } }
  })
  try {
    await apple.post('/v1/betaAppReviewSubmissions', {
      data: {
        type: 'betaAppReviewSubmissions',
        relationships: { build: { data: { type: 'builds', id: build.id } } }
      }
    })
  } catch (error) {
    // Apple reviews one build of a version at a time, so a later night sends its newest build.
    if (!(error instanceof AppleError) || ![409, 422].includes(error.status)) throw error
    io.say(`- NOTE: Apple did not take this build for its review tonight. ${error.message}`)
    return false
  }
  io.say("- OK: sent to Apple's review for outside testers.")
  return true
}

/**
 * Apple's answer often comes after the next build is up, so this looks at all builds: a rejected
 * one that is newer than every approved one fails the run.
 */
async function failOnRejection(apple, app) {
  const newest = async (state) => {
    const { data } = await apple.get('/v1/builds', {
      'filter[app]': app.id,
      'filter[preReleaseVersion.platform]': 'IOS',
      'filter[betaAppReviewSubmission.betaReviewState]': state,
      sort: '-uploadedDate',
      limit: 1
    })
    return data[0]?.attributes.version
  }
  const rejected = await newest('REJECTED')
  if (!rejected) return
  const approved = await newest('APPROVED')
  if (approved && compareBuildNumbers(approved, rejected) > 0) return
  throw new Problem(
    `Apple's review rejected build ${rejected} for outside testers. App Store Connect, App Review says why.`
  )
}

async function main(command) {
  const io = {
    env: process.env,
    fetch: globalThis.fetch,
    now: Date.now,
    sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
    say: (line) => report(line)
  }
  switch (command) {
    case 'check':
      if (!(await check(io))) throw new Problem('Not ready to upload yet.')
      report('\nReady to upload.')
      return
    case 'plan': {
      const { upload, buildNumber } = await plan(io)
      appendFileSync(process.env.GITHUB_OUTPUT, `upload=${upload}\nbuild-number=${buildNumber}\n`)
      return
    }
    case 'distribute':
      await distribute(io)
      return
    default:
      throw new Problem('Usage: testflight.mjs check | plan | distribute')
  }
}

function report(line) {
  console.log(line)
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${line}\n`)
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  main(process.argv[2]).catch((error) => {
    report(`\n${error instanceof AppleError ? explain(error) : error.message}`)
    process.exitCode = 1
  })
}
