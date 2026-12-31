import { execFileSync } from 'node:child_process'

// Apple's limit for "What to Test".
const MAX_LENGTH = 4000
const SHOWN = /^(feat|fix|perf)(\([^)]*\))?!?:\s*/

/** Subjects of the commits that changed the app between two commits, newest first. */
export function appCommits(from, to, git = runGit) {
  return git([
    'log',
    '--no-merges',
    '--format=%s',
    `${from}..${to}`,
    '--',
    ':/apps/ios',
    ':/apps/android',
    ':(top,exclude)apps/ios/testflight'
  ])
    .split('\n')
    .filter(Boolean)
}

function runGit(args) {
  return execFileSync('git', args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
}

/** The first line of the text. A build whose text has it is one we already described. */
export function notesTitle(build) {
  return `Nightly build ${build}`
}

/** `commits` is null when the previous build or its commit is not known. */
export function whatToTest({ build, commit, previousBuild, commits }) {
  const title = `${notesTitle(build)}${commit ? ` from commit ${commit.slice(0, 9)}` : ''}`
  if (!commits) return `${title}\n\nTry the app as you normally would and tell us what goes wrong.`
  if (commits.length === 0) {
    return `${title}\n\nThe same app as build ${previousBuild}, uploaded again before that one expires.`
  }
  const changes = commits
    .filter((subject) => SHOWN.test(subject))
    .map((subject) => subject.replace(SHOWN, '').replace(/\s*\(#\d+\)$/, ''))
    .map((subject) => `- ${subject[0].toUpperCase()}${subject.slice(1)}`)
  if (changes.length === 0) {
    return `${title}\n\nOnly internal changes since build ${previousBuild}.`
  }
  let text = `${title}\n\nNew since build ${previousBuild}:`
  for (const [index, change] of changes.entries()) {
    const rest = `\n- And ${changes.length - index} more`
    if (text.length + 1 + change.length + rest.length > MAX_LENGTH) return text + rest
    text += `\n${change}`
  }
  return text
}
