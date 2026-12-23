// Decides whether a CI run needs its macOS and Windows legs.
//
//   node scripts/ci/native-legs.mjs --base <sha> <path>...
//
// Prints `all` when a file changed since <sha> under the given paths holds code
// that differs per OS, and `linux` when none does. It reads the whole file and
// not the changed lines, because an edit inside a `#[cfg(windows)]` block does
// not show the attribute in the diff. The legs a PR skips run on dev after the
// merge. A base that cannot be read prints `all`: a run that cannot tell pays
// for the legs.
import { execFileSync } from 'node:child_process'
import { pathToFileURL } from 'node:url'

const PLATFORM_CODE =
  /\bcfg(_attr)?!?\s*\([^\]]*?\b(windows|unix|macos|target_os|target_family|target_vendor)\b|windows_sys|\bobjc2?\b|std::os::|MAIN_SEPARATOR/

// Dependency and pin bumps, build settings, workflows, files named for one OS,
// and the browser code, which drives a different webview engine on each OS.
const PLATFORM_FILE = new RegExp(
  [
    '(^|/)(Cargo\\.(toml|lock)|rune\\.pin|build\\.rs)$',
    '(^|/)\\.cargo/',
    '^\\.github/',
    'windows|win32|macos|darwin|conpty|appkit',
    'webview|webkit|browser_(automation|host|tab|conformance|fixture)'
  ].join('|'),
  'i'
)

function git(...args) {
  return execFileSync('git', args, {
    encoding: 'utf8',
    maxBuffer: 512 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'pipe']
  })
}

// `--no-renames` lists a moved file as one deleted and one added path. Status
// says which side has the file, so a failed read is an error and not "absent".
function changedFiles(base, paths) {
  const fields = git('diff', '--name-status', '--no-renames', '-z', base, 'HEAD', '--', ...paths)
  const parts = fields.split('\0').filter(Boolean)
  return Array.from({ length: parts.length / 2 }, (_, i) => ({
    status: parts[2 * i],
    path: parts[2 * i + 1]
  }))
}

function legs(base, paths) {
  const from = git('merge-base', base, 'HEAD').trim()
  const files = changedFiles(from, paths)
  if (files.some(({ path }) => PLATFORM_FILE.test(path))) return 'all'
  for (const { status, path } of files) {
    if (!path.endsWith('.rs')) continue
    if (status !== 'A' && PLATFORM_CODE.test(git('show', `${from}:${path}`))) return 'all'
    if (status !== 'D' && PLATFORM_CODE.test(git('show', `HEAD:${path}`))) return 'all'
  }
  return 'linux'
}

function main([flag, base, ...paths]) {
  if (flag !== '--base' || paths.length === 0) {
    throw new Error('usage: native-legs.mjs --base <sha> <path>...')
  }
  try {
    return legs(base, paths)
  } catch (error) {
    console.error(`native-legs: cannot read the changes since "${base}": ${error.message}`)
    return 'all'
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  console.log(main(process.argv.slice(2)))
}
