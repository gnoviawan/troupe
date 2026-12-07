/**
 * Records `computeGraphLayout` (src/renderer/lib/git-graph-layout.ts) on the cases of its
 * own test file and on seeded random histories, for the Rune port's replay
 * (apps/rune/crates/model/src/git/graph_tests.rs).
 *
 *   bun tools/parity/vectors/record-git-graph.ts
 */
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { computeGraphLayout } from '../../../src/renderer/lib/git-graph-layout'

const SOURCE = 'src/renderer/lib/git-graph-layout.ts'
const root = join(import.meta.dir, '../../..')

type Input = Array<[string, string[]]>

const named: Array<{ name: string; commits: Input }> = [
  { name: 'empty', commits: [] },
  {
    name: 'linear',
    commits: [
      ['B', ['A']],
      ['A', []]
    ]
  },
  {
    name: 'merge fan-out',
    commits: [
      ['M', ['P1', 'P2']],
      ['P1', ['Base']],
      ['P2', ['Base']],
      ['Base', []]
    ]
  },
  {
    name: 'diverging tips',
    commits: [
      ['TipA', ['Base']],
      ['TipB', ['Base']],
      ['Base', []]
    ]
  },
  {
    name: 'reclaimed lane',
    commits: [
      ['TipA', []],
      ['TipB', ['Base']],
      ['Base', []]
    ]
  },
  {
    name: 'parent outside the window',
    commits: [
      ['Tip', ['Older']],
      ['Other', []]
    ]
  },
  {
    name: 'octopus merge',
    commits: [
      ['M', ['P1', 'P2', 'P3']],
      ['P1', ['Base']],
      ['P2', ['Base']],
      ['P3', ['Base']],
      ['Base', []]
    ]
  },
  {
    name: 'out-of-window first merge parent',
    commits: [
      ['M', ['Older', 'P2']],
      ['P2', ['Base']],
      ['Base', []]
    ]
  }
]

/** A small deterministic generator (mulberry32), so the vectors never change on re-record. */
function rng(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

/** A random newest-first history: parents point at older commits, some past the window. */
function randomHistory(seed: number): Input {
  const next = rng(seed)
  const count = 4 + Math.floor(next() * 36)
  const hashes = Array.from({ length: count }, (_, i) => `c${seed}-${i}`)
  return hashes.map((hash, i) => {
    const roll = next()
    const parentCount = roll < 0.08 ? 0 : roll < 0.75 ? 1 : roll < 0.95 ? 2 : 3
    const parents: string[] = []
    for (let p = 0; p < parentCount; p++) {
      const pick = i + 1 + Math.floor(next() * 6)
      const parent = pick < count ? hashes[pick] : `out${seed}-${pick}`
      if (!parents.includes(parent)) parents.push(parent)
    }
    return [hash, parents]
  })
}

const cases = [
  ...named,
  ...Array.from({ length: 40 }, (_, i) => ({
    name: `random ${i + 1}`,
    commits: randomHistory(i + 1)
  }))
].map(({ name, commits }) => {
  const layout = computeGraphLayout(
    commits.map(([hash, parents]) => ({
      hash,
      shortHash: hash.slice(0, 7),
      parents,
      refs: [],
      author: 'Test',
      date: '2026-05-30T12:00:00+00:00',
      subject: hash
    }))
  )
  return {
    name,
    commits,
    layout: {
      rows: layout.rows.map((row) => ({
        hash: row.commit.hash,
        row: row.row,
        lane: row.lane,
        parentEdges: row.parentEdges
      })),
      laneCount: layout.laneCount
    }
  }
})

const text = readFileSync(join(root, SOURCE), 'utf8').replace(/\r\n/g, '\n')
const sha1 = createHash('sha1').update(text).digest('hex')
const out = join(root, 'tools/parity/vectors/out/git-graph/layout.json')
mkdirSync(join(out, '..'), { recursive: true })
// One case per line keeps the file small and its diffs readable.
const body = cases.map((c) => `    ${JSON.stringify(c)}`).join(',\n')
writeFileSync(
  out,
  `{\n  "source": ${JSON.stringify(SOURCE)},\n  "sha1": "${sha1}",\n  "cases": [\n${body}\n  ]\n}\n`
)
console.log(`wrote ${cases.length} cases`)
