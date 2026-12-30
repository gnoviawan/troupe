#!/usr/bin/env node
// Writes the manifest of the Rune archives in a release: rune-nightly.json on the moving
// `nightly` release, or rune-stable.json on each `v<version>` release (with `defaultClient`,
// the fleet-wide kill switch). The Tauri updater reads nightly.json/latest-stable.json only,
// so it never sees these. Every archive must sit in <dir> with its minisign `.sig` (from
// `tauri signer sign`) beside it.
//
//   node scripts/rune/rune-nightly-manifest.mjs --version <v> --base-url <release download url>
//     --dir <archives dir> [--commit <sha>] [--name rune-stable.json]
//     [--default-client rune|react] [--out <file>]
//
// {
//   "schema": 1, "version": "0.6.42", "pub_date": "<ISO 8601>", "commit": "<sha>",
//   "platforms": { "linux-x64": <asset>, "windows-x64": <asset>, "macos-aarch64": <asset>,
//                  "macos-x64": <asset> },
//   "web": <asset>,
//   "defaultClient": "rune"            // stable only, optional
// }
// <asset> = { "file", "url", "sha256", "size", "signature" }; `signature` is the `.sig` text.

import { createHash } from 'node:crypto'
import { readFile, stat, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'

export const SCHEMA = 1
export const TARGETS = ['linux-x64', 'windows-x64', 'macos-aarch64', 'macos-x64']
/** The manifest a nightly publish writes; stable releases pass `--name rune-stable.json`. */
export const DEFAULT_MANIFEST = 'rune-nightly.json'
/** The values `defaultClient` may carry: the default, or the fleet-wide kill switch. */
export const CLIENTS = ['rune', 'react']
const NAME = /^[A-Za-z0-9._-]+\.json$/
const VERSION = /^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$/
const SHA256 = /^[0-9a-f]{64}$/
const INVALID_CLIENT = `defaultClient must be ${CLIENTS.join(' or ')}`

function checkName(name) {
  if (!NAME.test(name ?? '')) throw new Error(`not a manifest file name: ${name}`)
}

export const desktopArchive = (version, target) =>
  `troupe-rune-${version}-${target}.${target.startsWith('windows-') ? 'zip' : 'tar.gz'}`
export const webArchive = (version) => `troupe-rune-web-${version}.tar.gz`

async function asset(dir, file, baseUrl) {
  const full = path.join(dir, file)
  const bytes = await readFile(full).catch(() => {
    throw new Error(`missing archive ${file}`)
  })
  const signature = (
    await readFile(`${full}.sig`, 'utf8').catch(() => {
      throw new Error(`missing signature ${file}.sig`)
    })
  ).trim()
  if (!signature) throw new Error(`empty signature ${file}.sig`)
  return {
    file,
    url: `${baseUrl.replace(/\/+$/, '')}/${file}`,
    sha256: createHash('sha256').update(bytes).digest('hex'),
    size: (await stat(full)).size,
    signature
  }
}

/** The manifest for `version`, from the archives and signatures in `dir`. */
export async function buildManifest({
  version,
  baseUrl,
  dir,
  commit,
  pubDate = new Date(),
  name = DEFAULT_MANIFEST,
  defaultClient
}) {
  checkName(name)
  if (!VERSION.test(version ?? '')) throw new Error(`not a semver version: ${version}`)
  if (!/^https:\/\//.test(baseUrl ?? '')) throw new Error(`not an https base url: ${baseUrl}`)
  if (defaultClient !== undefined && !CLIENTS.includes(defaultClient))
    throw new Error(`${name}: ${INVALID_CLIENT}`)
  const platforms = {}
  for (const target of TARGETS) {
    platforms[target] = await asset(dir, desktopArchive(version, target), baseUrl)
  }
  const manifest = {
    schema: SCHEMA,
    version,
    pub_date: pubDate.toISOString(),
    ...(commit ? { commit } : {}),
    ...(defaultClient === undefined ? {} : { defaultClient }),
    platforms,
    web: await asset(dir, webArchive(version), baseUrl)
  }
  validateManifest(manifest, name)
  return manifest
}

/** Throws unless `m` is a well-formed `<name>` manifest. */
export function validateManifest(m, name = DEFAULT_MANIFEST) {
  checkName(name)
  const fail = (why) => {
    throw new Error(`${name}: ${why}`)
  }
  if (!m || typeof m !== 'object') fail('not an object')
  if (m.schema !== SCHEMA) fail(`schema must be ${SCHEMA}`)
  if (!VERSION.test(m.version ?? '')) fail('version is not semver')
  if (Number.isNaN(Date.parse(m.pub_date ?? ''))) fail('pub_date is not a date')
  if (m.commit !== undefined && !/^[0-9a-f]{7,40}$/.test(m.commit)) fail('commit is not a sha')
  if (m.defaultClient !== undefined && !CLIENTS.includes(m.defaultClient)) fail(INVALID_CLIENT)
  const keys = Object.keys(m.platforms ?? {}).sort()
  if (keys.join() !== [...TARGETS].sort().join())
    fail(`platforms must be exactly ${TARGETS.join(', ')}`)
  const check = (where, a, file) => {
    if (!a || typeof a !== 'object') fail(`${where} is missing`)
    if (a.file !== file) fail(`${where}.file must be ${file}`)
    if (!a.url?.startsWith('https://') || !a.url.endsWith(`/${file}`))
      fail(`${where}.url must end in /${file}`)
    if (!SHA256.test(a.sha256 ?? '')) fail(`${where}.sha256 is not a sha256`)
    if (!Number.isInteger(a.size) || a.size <= 0) fail(`${where}.size must be positive`)
    if (typeof a.signature !== 'string' || !a.signature) fail(`${where}.signature is empty`)
  }
  for (const target of TARGETS)
    check(`platforms.${target}`, m.platforms[target], desktopArchive(m.version, target))
  check('web', m.web, webArchive(m.version))
  return m
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({
    options: {
      version: { type: 'string' },
      'base-url': { type: 'string' },
      dir: { type: 'string' },
      commit: { type: 'string' },
      name: { type: 'string', default: DEFAULT_MANIFEST },
      'default-client': { type: 'string' },
      out: { type: 'string' }
    }
  })
  if (!values.dir) {
    console.error(
      'usage: rune-nightly-manifest.mjs --version V --base-url URL --dir DIR [--commit SHA] ' +
        '[--name rune-stable.json] [--default-client rune|react] [--out FILE]'
    )
    process.exit(2)
  }
  const out = values.out ?? path.join(values.dir, values.name)
  try {
    const manifest = await buildManifest({
      version: values.version,
      baseUrl: values['base-url'],
      dir: values.dir,
      commit: values.commit,
      name: values.name,
      defaultClient: values['default-client']
    })
    await writeFile(out, `${JSON.stringify(manifest, null, 2)}\n`)
    console.log(`wrote ${out} for ${manifest.version}`)
  } catch (error) {
    console.error(error.message)
    process.exit(1)
  }
}
