// Checks the archived app and signs it so that Apple's export keeps its entitlements.
//   node bundle.mjs inspect <xcarchive> <build settings.json> <build number> <declared.json>
//   node bundle.mjs sign <xcarchive> <declared.json>        needs APPLE_TEAM_ID
//   node bundle.mjs verify <folder with the .app> <declared.json>   needs APPLE_TEAM_ID
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, extname, join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { isDeepStrictEqual } from 'node:util'

const BUNDLE_ID = 'dev.usetroupe.ios'
const SIGNED = ['.framework', '.dylib', '.appex', '.app']
const WITH_ENTITLEMENTS = ['.appex', '.app']
// Only the upload knows the team, so these stay in the declared entitlements until then.
const TEAM_PREFIX = /\$[({](AppIdentifierPrefix|TeamIdentifierPrefix)[)}]/g
const VARIABLE = /\$[({](\w+)[)}]/g
// Entitlements that Apple adds to every app it signs for distribution.
const ADDED_BY_APPLE = [
  'application-identifier',
  'beta-reports-active',
  'com.apple.developer.team-identifier',
  'get-task-allow'
]

export function infoProblems(info, buildNumber) {
  const problems = []
  if (info.CFBundleIdentifier !== BUNDLE_ID) {
    problems.push(`the bundle id is ${info.CFBundleIdentifier}, not ${BUNDLE_ID}`)
  }
  if (info.CFBundleVersion !== buildNumber) {
    problems.push(`the build number is ${info.CFBundleVersion}, not ${buildNumber}`)
  }
  if (typeof info.ITSAppUsesNonExemptEncryption !== 'boolean') {
    problems.push(
      'Info.plist has no ITSAppUsesNonExemptEncryption, so TestFlight would hold the build'
    )
  }
  return problems
}

/** Everything in the app that carries a signature, from the inside out. The app is last. */
export function signedParts(folder) {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name)
    return [
      ...(entry.isDirectory() ? signedParts(path) : []),
      ...(SIGNED.includes(extname(entry.name)) ? [path] : [])
    ]
  })
}

function mapStrings(value, change) {
  if (typeof value === 'string') return change(value)
  if (Array.isArray(value)) return value.map((item) => mapStrings(item, change))
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.entries(value).map(([key, item]) => [key, mapStrings(item, change)])
    )
  }
  return value
}

function refuseVariables(text) {
  if (/\$[({]/.test(text)) throw new Error(`The entitlement value "${text}" cannot be expanded.`)
  return text
}

/** Fills in the build settings, as Xcode does when it signs. Refuses what it does not know. */
export function expand(entitlements, settings) {
  return mapStrings(entitlements, (text) => {
    const filled = text.replace(VARIABLE, (whole, name) =>
      whole.match(TEAM_PREFIX) ? whole : settings[name] || whole
    )
    refuseVariables(filled.replace(TEAM_PREFIX, ''))
    return filled
  })
}

export function withTeam(entitlements, team) {
  return mapStrings(entitlements, (text) => refuseVariables(text.replace(TEAM_PREFIX, `${team}.`)))
}

/** What differs between the entitlements the project declares and those in Apple's signature. */
export function entitlementProblems(declared, signed) {
  // Apple signs every distributed app for its production push service.
  const expected = declared['aps-environment']
    ? { ...declared, 'aps-environment': 'production' }
    : declared
  const unordered = (value) => (Array.isArray(value) ? [...value].sort() : value)
  const problems = []
  for (const [key, value] of Object.entries(expected)) {
    if (!(key in signed)) problems.push(`${key} is missing`)
    else if (!isDeepStrictEqual(unordered(signed[key]), unordered(value))) {
      problems.push(`${key} has another value`)
    }
  }
  for (const key of Object.keys(signed)) {
    if (!(key in expected) && !ADDED_BY_APPLE.includes(key)) problems.push(`${key} is not declared`)
  }
  if (signed['get-task-allow']) problems.push('get-task-allow is on, so this is no release build')
  return problems
}

/** The declared entitlements of every app and extension, by path below `folder`. */
export function declaredEntitlements(folder, targets, readPlist) {
  return Object.fromEntries(
    signedParts(folder)
      .filter((path) => WITH_ENTITLEMENTS.includes(extname(path)))
      .map((path) => {
        const settings = targets
          .map((target) => target.buildSettings)
          .find((candidate) => candidate.WRAPPER_NAME === basename(path))
        if (!settings) throw new Error(`No target of the project makes ${basename(path)}.`)
        const file = settings.CODE_SIGN_ENTITLEMENTS
        const entitlements = file ? readPlist(resolve(settings.SRCROOT, file)) : {}
        return [path.slice(folder.length + 1), expand(entitlements, settings)]
      })
  )
}

/** Signs without a certificate, only to carry the entitlements into the export. */
export function sign(folder, declared, team, codesign) {
  for (const path of signedParts(folder)) {
    codesign(path, withTeam(declared[path.slice(folder.length + 1)] ?? {}, team))
  }
}

export function verify(folder, declared, team, readEntitlements) {
  const paths = signedParts(folder)
    .filter((path) => WITH_ENTITLEMENTS.includes(extname(path)))
    .map((path) => path.slice(folder.length + 1))
  const lost = Object.keys(declared).filter((path) => !paths.includes(path))
  return [
    ...lost.map((path) => `${path}: is not in the signed app`),
    ...paths.flatMap((path) =>
      entitlementProblems(
        withTeam(declared[path] ?? {}, team),
        readEntitlements(join(folder, path))
      ).map((problem) => `${path}: ${problem}`)
    )
  ]
}

function readPlist(file) {
  return JSON.parse(execFileSync('plutil', ['-convert', 'json', '-o', '-', file]))
}

function readEntitlements(path) {
  const xml = execFileSync('codesign', ['-d', '--entitlements', '-', '--xml', path], {
    stdio: ['ignore', 'pipe', 'ignore']
  })
  if (xml.length === 0) return {}
  return JSON.parse(execFileSync('plutil', ['-convert', 'json', '-o', '-', '-'], { input: xml }))
}

function codesign(path, entitlements) {
  const options = ['--force', '--sign', '-']
  if (Object.keys(entitlements).length === 0) {
    execFileSync('codesign', [...options, path])
    return
  }
  const folder = mkdtempSync(join(tmpdir(), 'entitlements-'))
  try {
    const file = join(folder, 'entitlements.plist')
    writeFileSync(file, JSON.stringify(entitlements))
    execFileSync('plutil', ['-convert', 'xml1', file])
    execFileSync('codesign', [
      ...options,
      '--generate-entitlement-der',
      '--entitlements',
      file,
      path
    ])
  } finally {
    rmSync(folder, { recursive: true })
  }
}

function main([command, target, file, ...rest]) {
  const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'))
  const applications = join(target, 'Products', 'Applications')
  const team = (process.env.APPLE_TEAM_ID ?? '').trim()
  if (command !== 'inspect' && !team) throw new Error('APPLE_TEAM_ID is not set.')
  let problems = []
  switch (command) {
    case 'inspect': {
      const [buildNumber, out] = rest
      problems = infoProblems(readPlist(join(applications, 'Troupe.app/Info.plist')), buildNumber)
      const declared = declaredEntitlements(applications, readJson(file), readPlist)
      writeFileSync(out, JSON.stringify(declared, null, 2))
      break
    }
    case 'sign':
      sign(applications, readJson(file), team, codesign)
      break
    case 'verify':
      problems = verify(target, readJson(file), team, readEntitlements)
      break
    default:
      throw new Error('Usage: bundle.mjs inspect | sign | verify')
  }
  if (problems.length) throw new Error(`Not fit for TestFlight:\n- ${problems.join('\n- ')}`)
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  try {
    main(process.argv.slice(2))
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
