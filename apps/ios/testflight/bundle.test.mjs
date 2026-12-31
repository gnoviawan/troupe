import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { after, test } from 'node:test'
import {
  declaredEntitlements,
  entitlementProblems,
  expand,
  infoProblems,
  sign,
  verify
} from './bundle.mjs'

const folder = mkdtempSync(join(tmpdir(), 'bundle-'))
after(() => rmSync(folder, { recursive: true }))
for (const file of [
  'Troupe.app/Info.plist',
  'Troupe.app/Frameworks/Core.framework/Core',
  'Troupe.app/Frameworks/libx.dylib',
  'Troupe.app/PlugIns/Share.appex/Share',
  'Troupe.app/PlugIns/Share.appex/Frameworks/Inner.framework/Inner'
]) {
  mkdirSync(dirname(join(folder, file)), { recursive: true })
  writeFileSync(join(folder, file), '')
}

const targets = [
  {
    buildSettings: {
      WRAPPER_NAME: 'Troupe.app',
      SRCROOT: '/project',
      CODE_SIGN_ENTITLEMENTS: 'App/App.entitlements',
      APS_ENVIRONMENT: 'development',
      PRODUCT_BUNDLE_IDENTIFIER: 'dev.usetroupe.ios'
    }
  },
  { buildSettings: { WRAPPER_NAME: 'Share.appex', SRCROOT: '/project' } }
]
const plists = {
  '/project/App/App.entitlements': {
    'aps-environment': '$(APS_ENVIRONMENT)',
    'keychain-access-groups': ['$(AppIdentifierPrefix)$(PRODUCT_BUNDLE_IDENTIFIER)']
  }
}
const declared = declaredEntitlements(folder, targets, (file) => plists[file])
const good = {
  'application-identifier': 'TEAM.dev.usetroupe.ios',
  'com.apple.developer.team-identifier': 'TEAM',
  'beta-reports-active': true,
  'get-task-allow': false,
  'aps-environment': 'production',
  'keychain-access-groups': ['TEAM.dev.usetroupe.ios']
}

const info = {
  CFBundleIdentifier: 'dev.usetroupe.ios',
  CFBundleVersion: '42.1',
  ITSAppUsesNonExemptEncryption: false
}

test('an app with the right Info.plist passes', () => {
  assert.deepEqual(infoProblems(info, '42.1'), [])
})

test('a missing encryption answer stops the build', () => {
  const { ITSAppUsesNonExemptEncryption: _, ...without } = info
  assert.deepEqual(infoProblems(without, '42.1'), [
    'Info.plist has no ITSAppUsesNonExemptEncryption, so TestFlight would hold the build'
  ])
})

test('a wrong bundle id and build number stop the build', () => {
  assert.equal(
    infoProblems({ ...info, CFBundleIdentifier: 'x', CFBundleVersion: '1' }, '42.1').length,
    2
  )
})

test('entitlements are declared per bundle, with only the team left open', () => {
  assert.deepEqual(declared, {
    'Troupe.app/PlugIns/Share.appex': {},
    'Troupe.app': {
      'aps-environment': 'development',
      'keychain-access-groups': ['$(AppIdentifierPrefix)dev.usetroupe.ios']
    }
  })
})

for (const value of ['$(NOT_SET)', '$(EMPTY)', '$(NAME:lower)', `\${OTHER}`]) {
  test(`the variable ${value} is refused`, () => {
    assert.throws(() => expand({ groups: [value] }, { EMPTY: '', NAME: 'x' }), /cannot be expanded/)
  })
}

test('an extension that no target makes is refused', () => {
  assert.throws(() => declaredEntitlements(folder, targets.slice(0, 1), (f) => plists[f]), /Share/)
})

test('inner parts are signed before what holds them, each with its own entitlements', () => {
  const signed = []
  sign(folder, declared, 'TEAM', (path, entitlements) =>
    signed.push([path.slice(folder.length + 1), entitlements])
  )
  const at = (path) => signed.findIndex(([name]) => name === path)
  assert.equal(signed.length, 5)
  assert.ok(
    at('Troupe.app/PlugIns/Share.appex/Frameworks/Inner.framework') <
      at('Troupe.app/PlugIns/Share.appex')
  )
  assert.deepEqual(signed.at(-1), [
    'Troupe.app',
    {
      'aps-environment': 'development',
      'keychain-access-groups': ['TEAM.dev.usetroupe.ios']
    }
  ])
  assert.deepEqual(signed[at('Troupe.app/Frameworks/Core.framework')][1], {})
})

const signedApp = (entitlements) => (path) => (path.endsWith('.app') ? entitlements : {})

test("Apple's signature with the declared entitlements passes", () => {
  assert.deepEqual(verify(folder, declared, 'TEAM', signedApp(good)), [])
})

for (const [name, change, problem] of [
  ['changed', { 'keychain-access-groups': ['TEAM.*'] }, 'keychain-access-groups has another value'],
  [
    'unexpanded',
    { 'keychain-access-groups': ['$(AppIdentifierPrefix)dev.usetroupe.ios'] },
    'keychain-access-groups has another value'
  ],
  ['undeclared', { 'com.apple.developer.nfc': true }, 'com.apple.developer.nfc is not declared'],
  ['development', { 'get-task-allow': true }, 'get-task-allow is on, so this is no release build']
]) {
  test(`a signature with a ${name} entitlement stops the upload`, () => {
    assert.deepEqual(verify(folder, declared, 'TEAM', signedApp({ ...good, ...change })), [
      `Troupe.app: ${problem}`
    ])
  })
}

test('an app signed without any entitlements stops the upload', () => {
  assert.deepEqual(entitlementProblems({ 'aps-environment': 'development' }, {}), [
    'aps-environment is missing'
  ])
})

test('an extension that the export dropped stops the upload', () => {
  const more = { ...declared, 'Troupe.app/PlugIns/Gone.appex': {} }
  assert.deepEqual(verify(folder, more, 'TEAM', signedApp(good)), [
    'Troupe.app/PlugIns/Gone.appex: is not in the signed app'
  ])
})
