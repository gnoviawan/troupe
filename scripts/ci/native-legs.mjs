// Decides whether a CI run needs its macOS and Windows legs.
//
//   node scripts/ci/native-legs.mjs --base <sha> <path>...
//
// Prints `all` when the diff from <sha> to HEAD under the given paths changes
// code that behaves differently per OS, and `linux` when it does not. The legs
// a PR skips run on dev after the merge. A base that cannot be read prints
// `all`: a run that cannot tell pays for the legs.
import { execFileSync } from 'node:child_process'
import { pathToFileURL } from 'node:url'

const PLATFORM_LINE =
  /target_os|target_family|target_vendor|\bcfg(_attr)?!?\s*\(.*\b(windows|unix|macos)\b|windows_sys|\bobjc2?\b|std::os::|MAIN_SEPARATOR/

// Dependency and pin bumps, build scripts, workflows, files named for one OS, and
// the browser code, which drives a different webview engine on each OS.
const PLATFORM_FILE = new RegExp(
  [
    '(^|/)(Cargo\\.(toml|lock)|rune\\.pin|build\\.rs)$',
    '^\\.github/',
    'windows|win32|macos|darwin|conpty|appkit',
    'webview|webkit|browser_(automation|host|tab|conformance|fixture)'
  ].join('|'),
  'i'
)

export function needsAllLegs(files, diff) {
  if (files.some((file) => PLATFORM_FILE.test(file))) return true
  return diff.split('\n').some((line) => /^[+-](?![+-]{2} )/.test(line) && PLATFORM_LINE.test(line))
}

function git(...args) {
  return execFileSync('git', ['-c', 'core.quotePath=false', ...args], {
    encoding: 'utf8',
    maxBuffer: 512 * 1024 * 1024
  })
}

function main([flag, base, ...paths]) {
  if (flag !== '--base' || paths.length === 0) {
    throw new Error('usage: native-legs.mjs --base <sha> <path>...')
  }
  try {
    const range = [`${base}...HEAD`, '--', ...paths]
    const files = git('diff', '--name-only', '--no-renames', '-z', ...range).split('\0')
    return needsAllLegs(files.filter(Boolean), git('diff', '-U0', '--no-renames', ...range))
      ? 'all'
      : 'linux'
  } catch (error) {
    console.error(`native-legs: cannot read the diff from "${base}": ${error.message}`)
    return 'all'
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  console.log(main(process.argv.slice(2)))
}
