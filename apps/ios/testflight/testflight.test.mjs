import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { generateKeyPairSync, verify } from 'node:crypto'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { after, test } from 'node:test'
import { AppleError, createClient, createToken, readKey } from './apple.mjs'
import { whatToTest } from './notes.mjs'
import { check, commitOfBuild, compareBuildNumbers, distribute, plan } from './testflight.mjs'

const pair = generateKeyPairSync('ec', { namedCurve: 'P-256' })
const P8 = pair.privateKey.export({ type: 'pkcs8', format: 'pem' })
const NOW = Date.parse('2027-02-01T20:00:00Z')
const KEY_ID = '2X9R4HXF34'
const ISSUER_ID = '57246542-96fe-1a63-e053-0824d011072a'
const HOUR = 60 * 60 * 1000
const DAY = 24 * HOUR
const APP = {
  type: 'apps',
  id: 'app1',
  attributes: { bundleId: 'dev.usetroupe.ios', primaryLocale: 'en-US' }
}

const repo = mkdtempSync(join(tmpdir(), 'testflight-'))
after(() => rmSync(repo, { recursive: true }))
const git = (args) => execFileSync('git', ['-C', repo, ...args], { encoding: 'utf8' })
git(['init', '-q'])
const commit = (subject, file) => {
  mkdirSync(join(repo, dirname(file)), { recursive: true })
  writeFileSync(join(repo, file), subject)
  git(['add', '.'])
  git(['-c', 'user.name=t', '-c', 'user.email=t@example.test', 'commit', '-qm', subject])
  return git(['rev-parse', 'HEAD']).trim()
}
const FIRST = commit('feat(ios): first', 'apps/ios/a')
const SECOND = commit('fix(chat): keep the draft (#12)', 'apps/android/b')
git(['checkout', '-qb', 'side', FIRST])
commit('docs: elsewhere', 'docs/d')
git(['checkout', '-q', '-'])
git(['-c', 'user.name=t', '-c', 'user.email=t@example.test', 'merge', '-q', '--no-commit', 'side'])
const MERGE_ONLY = commit('Merge with an edit of its own', 'apps/ios/e')
const SCRIPTS_ONLY = commit('fix(ios): upload script', 'apps/ios/testflight/c')

function build(version, { daysOld = 1, ...attributes } = {}) {
  return {
    type: 'builds',
    id: `build-${version}`,
    attributes: {
      version,
      uploadedDate: new Date(NOW - daysOld * DAY).toISOString(),
      expired: false,
      processingState: 'VALID',
      ...attributes
    }
  }
}

function group(id, attributes) {
  return { type: 'betaGroups', id, attributes }
}

const refuse = (status, code, detail = '') => ({ status, body: { errors: [{ code, detail }] } })

/** An App Store Connect made of answers. `answers` replaces the ones of a finished setup. */
function world(setup = {}) {
  const { answers = {}, env = {}, builds = [], groups = [], runs = {}, reviews = {} } = setup
  // The external state of each poll; the last one stays.
  const external = [...(setup.external ?? ['READY_FOR_BETA_SUBMISSION'])]
  const requests = []
  const said = []
  const detail = () => ({
    type: 'buildBetaDetails',
    id: 'detail1',
    attributes: {
      internalBuildState: 'READY_FOR_BETA_TESTING',
      externalBuildState: external.length > 1 ? external.shift() : external[0]
    }
  })
  const table = {
    'GET /v1/apps': { data: [APP] },
    'GET /v1/users': {
      data: [{ attributes: { username: 'owner@example.test', firstName: 'O', lastName: 'W' } }]
    },
    'GET /v1/bundleIds': { data: [{ attributes: { identifier: 'dev.usetroupe.ios' } }] },
    'GET /v1/betaGroups': (query) => ({ data: query.has('filter[app]') ? groups : [] }),
    'GET /v1/builds': (query) => {
      const review = query.get('filter[betaAppReviewSubmission.betaReviewState]')
      if (review) return { data: reviews[review] ? [build(reviews[review])] : [] }
      const version = query.get('filter[version]')
      return {
        data: builds.filter((b) => [null, b.attributes.version].includes(version)),
        included: query.has('include') ? [detail()] : []
      }
    },
    'GET /v1/apps/app1/buildUploads': { data: [] },
    'GET /v1/betaBuildLocalizations': { data: [] },
    'POST /v1/betaBuildLocalizations': {},
    'POST /v1/betaGroups': { data: group('made', { name: 'Team', isInternalGroup: true }) },
    'POST /v1/betaTesters': {},
    'PATCH /v1/buildBetaDetails/detail1': {},
    'POST /v1/betaAppReviewSubmissions': {},
    'GET /v1/apps/app1/betaAppReviewDetail': {
      data: {
        attributes: {
          contactFirstName: 'O',
          contactLastName: 'W',
          contactPhone: '+1',
          contactEmail: 'o@example.test'
        }
      }
    },
    'GET /v1/apps/app1/betaAppLocalizations': {
      data: [{ attributes: { description: 'An app', feedbackEmail: 'f@example.test' } }]
    },
    ...Object.fromEntries(
      builds.map((b) => [`POST /v1/builds/${b.id}/relationships/betaGroups`, {}])
    ),
    ...answers
  }
  let clock = NOW
  const io = {
    env: {
      ASC_KEY_ID: 'KEYID12345',
      ASC_ISSUER_ID: 'issuer-1',
      ASC_KEY_P8: P8,
      APPLE_TEAM_ID: 'TEAMID1234',
      GITHUB_REPOSITORY: 'o/r',
      GITHUB_RUN_NUMBER: '42',
      GITHUB_RUN_ATTEMPT: '1',
      GITHUB_SHA: SCRIPTS_ONLY,
      ...env
    },
    git,
    now: () => clock,
    sleep: async (ms) => {
      clock += ms
    },
    say: (line) => said.push(line),
    fetch: async (url, { method = 'GET', body, headers } = {}) => {
      const { hostname, pathname, searchParams } = new URL(url)
      if (hostname === 'api.github.com') {
        const workflow_runs = Object.entries(runs)
          .map(([number, sha]) => ({ run_number: Number(number), head_sha: sha }))
          .sort((a, b) => b.run_number - a.run_number)
        return Response.json({ workflow_runs })
      }
      const name = `${method} ${pathname}`
      const parsed = body && JSON.parse(body)
      requests.push({ name, query: searchParams, body: parsed })
      const entry = table[name]
      if (!entry) return Response.json(refuse(404, 'NOT_FOUND', name).body, { status: 404 })
      const answer = typeof entry === 'function' ? entry(searchParams, parsed, headers) : entry
      return answer.status
        ? Response.json(answer.body, { status: answer.status })
        : Response.json(answer)
    }
  }
  const sent = (name) => requests.filter((r) => r.name === name).map((r) => r.body)
  return { io, said, sent, text: () => said.join('\n') }
}

const claims = (token) => JSON.parse(Buffer.from(token.split('.')[1], 'base64url').toString())

/** Apple's side of a key: it refuses the team token, and answers the individual one with this. */
const teamTokenRefused = (toIndividual) => (_query, _body, headers) =>
  claims(headers.Authorization).sub === 'user' ? toIndividual : refuse(401, 'NOT_AUTHORIZED')

test('the token is an ES256 JWT that Apple can verify and that lives under 20 minutes', () => {
  const token = createToken({ keyId: 'K', issuerId: 'I', key: readKey(P8) }, 1000)
  const [head, body, signature] = token.split('.')
  const read = (part) => JSON.parse(Buffer.from(part, 'base64url').toString())
  assert.deepEqual(read(head), { alg: 'ES256', kid: 'K', typ: 'JWT' })
  assert.deepEqual(read(body), { iss: 'I', iat: 1000, exp: 1900, aud: 'appstoreconnect-v1' })
  assert.equal(
    verify(
      'sha256',
      Buffer.from(`${head}.${body}`),
      { key: pair.publicKey, dsaEncoding: 'ieee-p1363' },
      Buffer.from(signature, 'base64url')
    ),
    true
  )
})

test('the token of an individual key has the subject "user" and no issuer', () => {
  const token = createToken({ keyId: 'K', key: readKey(P8) }, 1000)
  assert.deepEqual(claims(token), { sub: 'user', iat: 1000, exp: 1900, aud: 'appstoreconnect-v1' })
})

test('a read is tried again when Apple is busy, a refusal is not', async () => {
  const statuses = [503, 429, 200]
  let calls = 0
  const io = {
    now: () => NOW,
    sleep: async () => {},
    fetch: async () => {
      const status = statuses[calls++]
      return Response.json(status === 200 ? { data: 'here' } : {}, { status })
    }
  }
  const client = createClient({ keyId: 'K', issuerId: 'I', p8: P8 }, io)
  assert.deepEqual(await client.get('/v1/apps'), { data: 'here' })
  statuses.push(403)
  await assert.rejects(client.get('/v1/apps'), { status: 403 })
  assert.equal(calls, 4)
})

test('an error keeps emails out of the public log', () => {
  const error = new AppleError(409, [{ code: 'X', detail: 'owner@example.test is a tester' }])
  assert.equal(error.message, 'Apple answered 409: X: (email) is a tester')
})

test('check names every missing secret and asks Apple nothing', async () => {
  const { io, said, sent } = world({ env: { ASC_KEY_ID: '', ASC_ISSUER_ID: ' ', ASC_KEY_P8: '' } })
  assert.equal(await check(io), null)
  assert.deepEqual(said, [
    '- MISSING: the secret ASC_KEY_ID. It is the Key ID of the App Store Connect API key.',
    '- MISSING: the secret ASC_ISSUER_ID. It is the Issuer ID shown above the list of team keys.',
    '- MISSING: the secret ASC_KEY_P8. It is the whole text of the downloaded .p8 file.',
    '- OK: the secret APPLE_TEAM_ID is set.',
    '- NOTE: the key, the bundle id and the app record can only be checked once all secrets are set.'
  ])
  assert.deepEqual(sent('GET /v1/apps'), [])
})

test('check never prints a secret', async () => {
  const secrets = {
    ASC_KEY_ID: 'KEY-VALUE',
    ASC_ISSUER_ID: 'ISSUER-VALUE',
    APPLE_TEAM_ID: 'TEAM-V'
  }
  const body = P8.split('\n')[1]
  for (const answers of [
    {},
    { 'GET /v1/apps': refuse(401, 'NOT_AUTHORIZED') },
    { 'GET /v1/users': refuse(403, 'FORBIDDEN_ERROR') }
  ]) {
    const { io, text } = world({ env: secrets, answers })
    await check(io)
    for (const value of [...Object.values(secrets), body]) assert.ok(!text().includes(value))
  }
})

test('check says when the .p8 text is broken', async () => {
  const { io, text } = world({ env: { ASC_KEY_P8: 'AuthKey_X.p8' } })
  assert.equal(await check(io), null)
  assert.match(text(), /MISSING: a usable ASC_KEY_P8/)
})

test('check accepts secrets pasted with spaces and newlines around them', async () => {
  const { io } = world({ env: { ASC_KEY_ID: ' K\n', ASC_KEY_P8: `\n${P8}\n\n` } })
  assert.equal((await check(io)).id, 'app1')
})

for (const [name, answer, words] of [
  [
    'a key that may not list apps',
    refuse(403, 'FORBIDDEN_ERROR', 'no'),
    /MISSING: The key may not do this\. Apple answered 403/
  ],
  [
    'an agreement that only a person can accept',
    refuse(403, 'FORBIDDEN.REQUIRED_AGREEMENTS_MISSING_OR_EXPIRED'),
    /MISSING: An agreement with Apple is missing or expired\. The Account Holder must accept it/
  ]
]) {
  test(`check explains ${name}`, async () => {
    const { io, text } = world({ answers: { 'GET /v1/apps': answer } })
    assert.equal(await check(io), null)
    assert.match(text(), words)
  })
}

/** The lines of a check in which Apple refuses the team token, after the four "is set" lines. */
async function refusedCheck(env, toIndividual = refuse(401, 'NOT_AUTHORIZED')) {
  const { io, said, sent } = world({
    env: { ASC_KEY_ID: KEY_ID, ASC_ISSUER_ID: ISSUER_ID, ...env },
    answers: { 'GET /v1/apps': teamTokenRefused(toIndividual) }
  })
  assert.equal(await check(io), null)
  const text = said.join('\n')
  for (const value of [...Object.values(io.env).slice(0, 4), KEY_ID, ISSUER_ID]) {
    assert.ok(!text.includes(value.trim()), 'the public log holds a secret')
  }
  return { lines: said.slice(4), asked: sent('GET /v1/apps').length }
}

const CORRECT_IT = '- NOTE: Apple refuses the key. Correct the above and run the check again.'
const NOT_A_KEY_ID = '- MISSING: a usable ASC_KEY_ID: it must be 10 letters or digits, but it '
const NOT_AN_ISSUER_ID =
  '- MISSING: a usable ASC_ISSUER_ID: it must be a UUID, 36 characters with dashes, but it '

for (const [name, env, lines] of [
  [
    'the two ids swapped',
    { ASC_KEY_ID: ISSUER_ID, ASC_ISSUER_ID: KEY_ID },
    [
      '- MISSING: a usable ASC_KEY_ID: it holds a UUID, which is what an Issuer ID looks like. It looks swapped with ASC_ISSUER_ID.',
      '- MISSING: a usable ASC_ISSUER_ID: it holds 10 letters or digits, which is what a Key ID looks like. It looks swapped with ASC_KEY_ID.'
    ]
  ],
  [
    'an Issuer ID as the key id',
    { ASC_KEY_ID: ISSUER_ID },
    [`${NOT_A_KEY_ID}holds a UUID, which is what an Issuer ID looks like.`]
  ],
  [
    'the Team ID as the key id',
    { ASC_KEY_ID: 'TEAMID1234' },
    [
      '- MISSING: a usable ASC_KEY_ID: it holds the same value as APPLE_TEAM_ID. The Key ID is another one.'
    ]
  ],
  [
    'a file name as the key id',
    { ASC_KEY_ID: `AuthKey_${KEY_ID}.p8` },
    [`${NOT_A_KEY_ID}holds a file name. The Key ID is only the part between AuthKey_ and .p8.`]
  ],
  [
    'quotes around the key id',
    { ASC_KEY_ID: `"${KEY_ID}"` },
    [`${NOT_A_KEY_ID}has quotes, spaces or line breaks in it. The rest looks right.`]
  ],
  [
    'the .p8 text as the key id',
    { ASC_KEY_ID: P8 },
    [`${NOT_A_KEY_ID}holds the text of a .p8 file.`]
  ],
  ['a key id that is too short', { ASC_KEY_ID: 'SHORT' }, [`${NOT_A_KEY_ID}is too short.`]],
  [
    'a key id with another sign in it',
    { ASC_KEY_ID: '2X9R4-XF34' },
    [`${NOT_A_KEY_ID}holds something else.`]
  ],
  [
    'the Team ID as the issuer',
    { ASC_ISSUER_ID: 'TEAMID1234' },
    [
      '- MISSING: a usable ASC_ISSUER_ID: it holds the same value as APPLE_TEAM_ID. The Issuer ID is a UUID, 36 characters with dashes.'
    ]
  ],
  [
    'the key id as the issuer',
    { ASC_ISSUER_ID: KEY_ID },
    [
      `${NOT_AN_ISSUER_ID}holds 10 letters or digits, which is what a Key ID or a Team ID looks like.`
    ]
  ],
  [
    'a space inside the issuer',
    { ASC_ISSUER_ID: ISSUER_ID.replace('-', '- ') },
    [`${NOT_AN_ISSUER_ID}has quotes, spaces or line breaks in it. The rest looks right.`]
  ]
]) {
  test(`check finds ${name}`, async () => {
    assert.deepEqual((await refusedCheck(env)).lines, [...lines, CORRECT_IT])
  })
}

for (const [name, answer] of [
  ['gives the list', { data: [] }],
  ['answers 403', refuse(403, 'FORBIDDEN_ERROR')]
]) {
  test(`check asks for a Team Key when Apple ${name} to the token of an individual key`, async () => {
    const { lines } = await refusedCheck({}, answer)
    assert.equal(lines.length, 1)
    assert.match(
      lines[0],
      /^- MISSING: a Team Key\. ASC_KEY_ID and ASC_KEY_P8 belong together, but Apple takes them only as an individual key/
    )
  })
}

test('an individual key is found also when the issuer is wrong', async () => {
  const { lines } = await refusedCheck({ ASC_ISSUER_ID: 'none' }, { data: [APP] })
  assert.equal(lines[0], `${NOT_AN_ISSUER_ID}is too short.`)
  assert.match(lines[1], /^- MISSING: a Team Key\./)
})

test('check lists what is left when Apple refuses both tokens, and asks only twice', async () => {
  const { lines, asked } = await refusedCheck({})
  assert.equal(lines.length, 1)
  assert.match(lines[0], /refuses this one as a team key and as an individual key/)
  assert.match(lines[0], /ASC_KEY_P8 is the file of another key than ASC_KEY_ID/)
  assert.match(lines[0], /The key was revoked/)
  assert.match(lines[0], /ASC_ISSUER_ID is from another account/)
  assert.equal(asked, 2)
})

test('check claims nothing about the key when Apple fails on the individual token', async () => {
  const { lines } = await refusedCheck({}, refuse(503, 'UNAVAILABLE'))
  assert.deepEqual(lines, [
    '- MISSING: a key that Apple accepts. Apple refuses this one as a team key, and gave no clear answer to whether it is an individual key. Run the check again.'
  ])
})

test('check names a wrong id together with a broken .p8 text', async () => {
  const { io, said } = world({ env: { ASC_KEY_ID: ISSUER_ID, ASC_KEY_P8: 'AuthKey_X.p8' } })
  assert.equal(await check(io), null)
  assert.match(said[4], /MISSING: a usable ASC_KEY_ID: .* holds a UUID/)
  assert.match(said.at(-1), /MISSING: a usable ASC_KEY_P8/)
})

test('an id of an unknown shape is fine when Apple accepts it', async () => {
  const { io, text } = world({ env: { ASC_KEY_ID: 'NEWSHAPE-1234' } })
  assert.equal((await check(io)).id, 'app1')
  assert.doesNotMatch(text(), /ASC_KEY_ID:/)
})

test('check reports a weak key and a missing app record together', async () => {
  const { io, text } = world({
    answers: { 'GET /v1/users': refuse(403, 'FORBIDDEN_ERROR'), 'GET /v1/apps': { data: [] } }
  })
  assert.equal(await check(io), null)
  assert.match(text(), /MISSING: the Admin role on the key/)
  assert.match(text(), /MISSING: the app record\. Only a person can make it/)
})

const noBundleId = {
  'GET /v1/bundleIds': { data: [{ attributes: { identifier: 'dev.usetroupe.ios.widget' } }] },
  'POST /v1/bundleIds': {}
}

test('check only reads: a missing bundle id is named, not registered', async () => {
  const { io, sent, text } = world({ answers: noBundleId })
  assert.equal(await check(io), null)
  assert.deepEqual(sent('POST /v1/bundleIds'), [])
  assert.match(text(), /MISSING: the bundle id dev\.usetroupe\.ios\. Run mode=release once/)
})

test('a release registers the bundle id, also when Apple lists only longer ones', async () => {
  const { io, sent, text } = world({ answers: noBundleId })
  assert.equal((await plan(io)).upload, true)
  assert.deepEqual(sent('POST /v1/bundleIds')[0].data.attributes, {
    identifier: 'dev.usetroupe.ios',
    name: 'Troupe iOS',
    platform: 'IOS'
  })
  assert.match(text(), /was missing and is registered now/)
})

test('build numbers compare part by part', () => {
  assert.ok(compareBuildNumbers('10.1', '9.9') > 0)
  assert.ok(compareBuildNumbers('42.2', '42.1') > 0)
  assert.equal(compareBuildNumbers('42', '42.0'), 0)
})

test('the commit of a build comes from its workflow run', async () => {
  const { io } = world({ runs: { 41: SECOND, 39: FIRST } })
  assert.equal(await commitOfBuild('39.2', io), FIRST)
  assert.equal(await commitOfBuild('40.1', io), null)
})

for (const [name, setup, expected] of [
  ['the first build', {}, true],
  ['new app commits', { builds: [build('40.1')], runs: { 40: FIRST } }, true],
  ['commits outside the app only', { builds: [build('40.1')], runs: { 40: MERGE_ONLY } }, false],
  ['an app edit made inside a merge', { builds: [build('40.1')], runs: { 40: SECOND } }, true],
  ['a last commit that is gone', { builds: [build('40.1')], runs: { 40: 'f'.repeat(40) } }, true],
  [
    'no new commits, but a build of 30 days',
    { builds: [build('40.1', { daysOld: 30 })], runs: { 40: MERGE_ONLY } },
    true
  ],
  [
    'no new commits after a build that Apple refused',
    { builds: [build('41.1', { processingState: 'INVALID' })], runs: { 41: MERGE_ONLY } },
    true
  ]
]) {
  test(`plan ${expected ? 'uploads' : 'does not upload'}: ${name}`, async () => {
    const { io } = world(setup)
    assert.deepEqual(await plan(io), { upload: expected, buildNumber: '42.1' })
  })
}

test('plan stops when the build number would not go up', async () => {
  const { io } = world({ builds: [build('42.1')] })
  await assert.rejects(plan(io), /Apple already has build 42\.1, and this run would be 42\.1/)
})

test('plan stops when the setup is not ready', async () => {
  const { io } = world({ answers: { 'GET /v1/apps': { data: [] } } })
  await assert.rejects(plan(io), /Not ready to upload/)
})

test('distribute writes the text, then gives the build to the group Team only', async () => {
  const { io, sent, text } = world({
    env: { BUILD_NUMBER: '42.1' },
    builds: [build('42.1', { daysOld: 0 }), build('40.1')],
    runs: { 42: SCRIPTS_ONLY, 40: FIRST },
    groups: [
      group('g0', { name: 'Friends', isInternalGroup: true }),
      group('g1', { name: 'Team', isInternalGroup: true })
    ]
  })
  await distribute(io)
  assert.deepEqual(sent('POST /v1/betaBuildLocalizations')[0].data.attributes, {
    locale: 'en-US',
    whatsNew: `Nightly build 42.1 from commit ${SCRIPTS_ONLY.slice(0, 9)}\n\nNew since build 40.1:\n- Keep the draft`
  })
  assert.deepEqual(sent('POST /v1/builds/build-42.1/relationships/betaGroups'), [
    { data: [{ type: 'betaGroups', id: 'g1' }] }
  ])
  assert.match(text(), /no external group named "Nightly"/)
})

test('distribute does nothing twice', async () => {
  const team = group('g1', { name: 'Team', isInternalGroup: true })
  const { io, sent } = world({
    builds: [build('40.1')],
    groups: [team],
    answers: {
      'GET /v1/betaGroups': { data: [team] },
      'GET /v1/betaBuildLocalizations': {
        data: [{ id: 'l1', attributes: { locale: 'en-US', whatsNew: 'Nightly build 40.1 from x' } }]
      }
    }
  })
  await distribute(io)
  assert.deepEqual(sent('POST /v1/betaBuildLocalizations'), [])
  assert.deepEqual(sent('POST /v1/builds/build-40.1/relationships/betaGroups'), [])
})

test('distribute replaces a text that belongs to an older build', async () => {
  const { io, sent } = world({
    builds: [build('40.1')],
    groups: [group('g1', { name: 'Team', isInternalGroup: true, hasAccessToAllBuilds: true })],
    answers: {
      'GET /v1/betaBuildLocalizations': {
        data: [{ id: 'l1', attributes: { locale: 'en-US', whatsNew: 'Nightly build 39.1' } }]
      },
      'PATCH /v1/betaBuildLocalizations/l1': {}
    }
  })
  await distribute(io)
  assert.match(
    sent('PATCH /v1/betaBuildLocalizations/l1')[0].data.attributes.whatsNew,
    /^Nightly build 40\.1/
  )
  assert.deepEqual(sent('POST /v1/builds/build-40.1/relationships/betaGroups'), [])
})

test('the first distribute makes the team group and invites the Account Holder', async () => {
  const { io, sent, text } = world({ builds: [build('40.1')] })
  await distribute(io)
  assert.equal(sent('POST /v1/betaGroups')[0].data.attributes.isInternalGroup, true)
  assert.equal(sent('POST /v1/betaTesters')[0].data.attributes.email, 'owner@example.test')
  assert.equal(sent('POST /v1/builds/build-40.1/relationships/betaGroups').length, 1)
  assert.ok(!text().includes('owner@example.test'))
})

test('an existing Team without testers is left alone', async () => {
  const { io, sent } = world({
    builds: [build('40.1')],
    groups: [group('g1', { name: 'Team', isInternalGroup: true })]
  })
  await distribute(io)
  assert.deepEqual(sent('POST /v1/betaTesters'), [])
  assert.deepEqual(sent('GET /v1/users'), [])
})

test('a failed invitation does not hold back the build', async () => {
  const { io, sent, text } = world({
    builds: [build('40.1')],
    answers: { 'POST /v1/betaTesters': refuse(503, 'BUSY') }
  })
  await distribute(io)
  assert.match(text(), /its testers must be added by hand in TestFlight/)
  assert.equal(sent('POST /v1/builds/build-40.1/relationships/betaGroups').length, 1)
})

test('distribute waits while Apple processes', async () => {
  let polls = 0
  const { io, text } = world({
    env: { BUILD_NUMBER: '42.1' },
    builds: [build('42.1')],
    groups: [group('g1', { name: 'Team', isInternalGroup: true })],
    answers: {
      'GET /v1/builds': (query) => {
        if (!query.has('filter[version]')) return { data: [build('42.1')] }
        polls++
        if (polls === 1) return { data: [] }
        const processingState = polls === 2 ? 'PROCESSING' : 'VALID'
        return {
          data: [build('42.1', { processingState })],
          included: [
            {
              type: 'buildBetaDetails',
              id: 'detail1',
              attributes: { internalBuildState: 'READY_FOR_BETA_TESTING' }
            }
          ]
        }
      }
    }
  })
  await distribute(io)
  assert.equal(polls, 3)
  assert.match(text(), /Apple has processed build 42\.1/)
})

test('distribute gives up after an hour of processing', async () => {
  const { io } = world({ env: { BUILD_NUMBER: '42.1' } })
  await assert.rejects(distribute(io), /still processing build 42\.1 after an hour/)
  assert.equal(io.now() - NOW, HOUR)
})

test("distribute tells Apple's reason when it refuses an upload", async () => {
  const { io } = world({
    env: { BUILD_NUMBER: '42.1' },
    answers: {
      'GET /v1/apps/app1/buildUploads': {
        data: [
          {
            attributes: {
              state: { state: 'FAILED', errors: [{ code: '90683', description: 'No usage text' }] }
            }
          }
        ]
      }
    }
  })
  await assert.rejects(distribute(io), /Apple refused build 42\.1: 90683: No usage text/)
})

test('distribute says so when the encryption answer is missing', async () => {
  const { io } = world({
    builds: [build('40.1')],
    answers: {
      'GET /v1/builds': {
        data: [build('40.1')],
        included: [
          {
            type: 'buildBetaDetails',
            id: 'detail1',
            attributes: { internalBuildState: 'MISSING_EXPORT_COMPLIANCE' }
          }
        ]
      }
    }
  })
  await assert.rejects(distribute(io), /ITSAppUsesNonExemptEncryption/)
})

const outsiders = {
  builds: [build('40.1')],
  groups: [
    group('g1', { name: 'Team', isInternalGroup: true }),
    group('g2', {
      name: 'Nightly',
      isInternalGroup: false,
      publicLinkEnabled: true,
      publicLink: 'https://testflight.example/join/abc'
    })
  ]
}

test('with a group "Nightly" the build goes to review and to outside testers', async () => {
  const { io, sent, text } = world(outsiders)
  await distribute(io)
  assert.equal(
    sent('POST /v1/betaAppReviewSubmissions')[0].data.relationships.build.data.id,
    'build-40.1'
  )
  assert.deepEqual(
    sent('POST /v1/builds/build-40.1/relationships/betaGroups').map((body) => body.data[0].id),
    ['g1', 'g2']
  )
  assert.match(text(), /public link https:\/\/testflight\.example\/join\/abc/)
})

test('the build is sent to review only after Apple has processed it for outsiders', async () => {
  const { io, sent } = world({
    ...outsiders,
    external: ['PROCESSING', 'PROCESSING', 'PROCESSING', 'READY_FOR_BETA_SUBMISSION']
  })
  await distribute(io)
  assert.equal(io.now() - NOW, 2 * 60_000)
  assert.equal(sent('POST /v1/betaAppReviewSubmissions').length, 1)
})

test('a build in review is not sent again', async () => {
  const { io, sent } = world({ ...outsiders, external: ['IN_BETA_REVIEW'] })
  await distribute(io)
  assert.deepEqual(sent('POST /v1/betaAppReviewSubmissions'), [])
  assert.equal(sent('POST /v1/builds/build-40.1/relationships/betaGroups').length, 2)
})

for (const state of ['BETA_REJECTED', 'PROCESSING_EXCEPTION', 'MISSING_EXPORT_COMPLIANCE']) {
  test(`the run fails on ${state}, after the team has the build`, async () => {
    const { io, sent } = world({ ...outsiders, external: [state] })
    await assert.rejects(distribute(io), new RegExp(`cannot get build 40\\.1: ${state}`))
    assert.deepEqual(
      sent('POST /v1/builds/build-40.1/relationships/betaGroups').map((body) => body.data[0].id),
      ['g1']
    )
  })
}

test('a rejection of an older build fails the run until a newer build is approved', async () => {
  const rejected = world({ ...outsiders, reviews: { REJECTED: '39.1', APPROVED: '38.1' } })
  await assert.rejects(distribute(rejected.io), /review rejected build 39\.1/)
  assert.equal(rejected.sent('POST /v1/betaAppReviewSubmissions').length, 1)
  await distribute(world({ ...outsiders, reviews: { REJECTED: '9.1', APPROVED: '39.1' } }).io)
})

test('without the review contact the build is not sent, and the gaps are named', async () => {
  const { io, sent, text } = world({
    ...outsiders,
    answers: {
      'GET /v1/apps/app1/betaAppReviewDetail': {
        data: { attributes: { contactFirstName: 'O', demoAccountRequired: true } }
      }
    }
  })
  await distribute(io)
  assert.deepEqual(sent('POST /v1/betaAppReviewSubmissions'), [])
  assert.match(
    text(),
    /Still needed: contact last name, contact phone, contact email, sign-in name for the reviewer, sign-in password for the reviewer\./
  )
})

test('a build that Apple cannot review yet still reaches the team', async () => {
  const { io, sent, text } = world({
    ...outsiders,
    answers: { 'POST /v1/betaAppReviewSubmissions': refuse(422, 'ENTITY_UNPROCESSABLE', 'busy') }
  })
  await distribute(io)
  assert.equal(sent('POST /v1/builds/build-40.1/relationships/betaGroups').length, 1)
  assert.match(text(), /did not take this build for its review tonight/)
})

test('"What to Test" lists only changes a tester can see and stays under 4000 characters', () => {
  const text = (changes) =>
    whatToTest({ build: '2.1', commit: 'abcdef0123456', previousBuild: '1.1', changes })
  const subjects = (...list) => text({ changed: true, subjects: list })
  assert.equal(
    subjects('ci: x', 'feat(chat)!: new sheet (#9)', 'fix: (#12)', 'perf: fast start'),
    'Nightly build 2.1 from commit abcdef012\n\nNew since build 1.1:\n- New sheet\n- Fast start'
  )
  assert.match(subjects('ci: x'), /Only internal changes since build 1\.1/)
  assert.match(subjects(), /Only internal changes since build 1\.1/)
  assert.match(text({ changed: false, subjects: [] }), /The same app as build 1\.1/)
  assert.match(text(null), /Try the app as you normally would/)
  const long = subjects(...Array(300).fill(`fix: ${'a'.repeat(60)}`))
  assert.ok(long.length <= 4000 && long.length > 3800)
  const listed = long.split('\n- ').length - 2
  assert.match(long, new RegExp(`- And ${300 - listed} more$`))
})
