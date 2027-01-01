import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

const root = resolve(__dirname, '..')
const register = readFileSync(join(root, 'docs/quality/invariants.md'), 'utf8')
const rows = register
  .split('\n')
  .filter((line) => /^\| (?!Statement|-)/.test(line))
  .map((line) => line.split('|').map((cell) => cell.trim()))

/** `test`, `test` in `path`; `test` in `path` */
function missingTests(cell: string): string[] {
  return cell.split('; ').flatMap((part) => {
    const [names, path] = part.split(' in ').map((text) => text.replaceAll('`', ''))
    const file = join(root, path ?? '')
    if (!path || !existsSync(file)) return [part]
    const source = readFileSync(file, 'utf8')
    return names.split(', ').filter((name) => !source.includes(`fn ${name}(`))
  })
}

describe('the invariant register', () => {
  it('names code that exists', () => {
    const missing = rows.filter(([, , where]) => !existsSync(join(root, where.replaceAll('`', ''))))
    expect(missing.map(([, statement]) => statement)).toEqual([])
  })

  it('names tests that exist', () => {
    expect(rows.length).toBeGreaterThan(100)
    expect(rows.flatMap(([, , , , , tests]) => (tests ? missingTests(tests) : []))).toEqual([])
  })

  it('has a test or an argument for each label but open', () => {
    const bare = rows.filter(([, , , , label, tests]) => !tests && !/^(open: |argued)/.test(label))
    expect(bare.map(([, statement]) => statement)).toEqual([])
  })
})
