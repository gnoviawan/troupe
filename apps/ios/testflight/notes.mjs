import { execFileSync } from 'node:child_process'

// Apple's limit for "What to Test".
const MAX_LENGTH = 4000
const SHOWN = /^(feat|fix|perf)(\([^)]*\))?!?:\s*/

const APP_PATHS = ['--', ':/apps/ios', ':/apps/android', ':(top,exclude)apps/ios/testflight']

/**
 * What happened to the app between two commits: whether its files differ, and the subjects of the
 * commits, newest first. A merge can change files that no listed commit changed.
 */
export function appChanges(from, to, git = runGit) {
  return {
    changed: git(['diff', '--name-only', '--no-renames', from, to, ...APP_PATHS]) !== '',
    subjects: git(['log', '--no-merges', '--format=%s', `${from}..${to}`, ...APP_PATHS])
      .split('\n')
      .filter(Boolean)
  }
}

/** Whether the checkout has the commit. A rewritten branch can lose it. */
export function hasCommit(sha, git = runGit) {
  try {
    git(['cat-file', '-e', `${sha}^{commit}`])
    return true
  } catch {
    return false
  }
}

function runGit(args) {
  return execFileSync('git', args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
}

/** The first line of the text. A build whose text has it is one we already described. */
export function notesTitle(build) {
  return `Nightly build ${build}`
}

/** `changes` comes from appChanges, or is null when the previous build's commit is not known. */
export function whatToTest({ build, commit, previousBuild, changes }) {
  const title = `${notesTitle(build)}${commit ? ` from commit ${commit.slice(0, 9)}` : ''}`
  if (!changes) return `${title}\n\nTry the app as you normally would and tell us what goes wrong.`
  if (!changes.changed) {
    return `${title}\n\nThe same app as build ${previousBuild}, uploaded again before that one expires.`
  }
  const lines = changes.subjects
    .filter((subject) => SHOWN.test(subject))
    .map((subject) => subject.replace(SHOWN, '').replace(/\s*\(#\d+\)$/, ''))
    .filter(Boolean)
    .map((subject) => `- ${subject[0].toUpperCase()}${subject.slice(1)}`)
  if (lines.length === 0) {
    return `${title}\n\nOnly internal changes since build ${previousBuild}.`
  }
  let text = `${title}\n\nNew since build ${previousBuild}:`
  for (const [index, line] of lines.entries()) {
    const rest = `\n- And ${lines.length - index} more`
    if (text.length + 1 + line.length + rest.length > MAX_LENGTH) return text + rest
    text += `\n${line}`
  }
  return text
}
