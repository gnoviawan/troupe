import { describe, expect, it } from 'vitest'
import {
  _resetDiffHighlightCacheForTesting,
  DIFF_HIGHLIGHT_MAX_CHARS,
  DIFF_HIGHLIGHT_MAX_LINES,
  highlightDiffText,
  peekDiffHighlight,
  resolveDiffLanguage
} from './diff-highlight'

describe('resolveDiffLanguage', () => {
  it.each([
    ['src/app.ts', 'typescript'],
    ['src/App.TSX', 'tsx'],
    ['lib/util.js', 'javascript'],
    ['a.jsx', 'jsx'],
    ['data.json', 'json'],
    ['style.css', 'css'],
    ['page.html', 'html'],
    ['src/ContactAvatar.astro', 'astro'],
    ['main.py', 'python'],
    ['lib.rs', 'rust'],
    ['main.go', 'go'],
    ['a.java', 'java'],
    ['a.cpp', 'cpp'],
    ['run.sh', 'bash'],
    ['config.yaml', 'yaml'],
    ['Cargo.toml', 'toml'],
    ['README.md', 'markdown'],
    ['query.sql', 'sql'],
    ['Dockerfile', 'dockerfile'],
    ['docker/Dockerfile', 'dockerfile'],
    ['Makefile', 'makefile']
  ])('maps %s to %s', (path, expected) => {
    expect(resolveDiffLanguage(path)).toBe(expected)
  })

  it('falls back to plaintext for unknown or missing extensions', () => {
    expect(resolveDiffLanguage('notes.zzzunknown')).toBe('plaintext')
    expect(resolveDiffLanguage('LICENSE')).toBe('plaintext')
    expect(resolveDiffLanguage('')).toBe('plaintext')
  })
})

describe('highlightDiffText', () => {
  it('tokenizes losslessly: joined tokens equal each source line', async () => {
    const text = 'const x = 1\n// hello\nexport default x'
    const lines = await highlightDiffText(text, 'typescript')
    expect(lines).not.toBeNull()
    expect(lines?.length).toBe(3)
    for (const [i, line] of text.split('\n').entries()) {
      expect(lines?.[i].map((t) => t.content).join('')).toBe(line)
    }
  })

  it('carries both light and dark colors', async () => {
    const lines = await highlightDiffText('const x = 1', 'typescript')
    const colored = lines?.[0].filter((t) => t.light && t.dark) ?? []
    expect(colored.length).toBeGreaterThan(0)
  })

  it('paints termul keywords and strings in the bright palette', async () => {
    const lines = await highlightDiffText('const name = "ada"', 'typescript')
    const tokens = lines?.[0] ?? []
    const keyword = tokens.find((token) => token.content === 'const')
    const string = tokens.find((token) => token.content.includes('ada'))
    expect(keyword?.dark?.toLowerCase()).toBe('#f75f8f')
    expect(keyword?.light?.toLowerCase()).toBe('#c41562')
    expect(string?.dark?.toLowerCase()).toBe('#62c073')
    expect(string?.light?.toLowerCase()).toBe('#107d32')
  })

  it('keeps multi-line block comments one color across lines', async () => {
    const text = '/* line one\nline two */\nconst x = 1'
    const lines = await highlightDiffText(text, 'css')
    expect(lines?.length).toBe(3)
    const opener = lines?.[0].find((t) => t.content.includes('/*'))
    const middle = lines?.[1][0]
    expect(opener?.dark).toBeDefined()
    // Whole-text tokenizing keeps the continued comment on the same color.
    expect(middle?.dark).toBe(opener?.dark)
  })

  it('returns null past the line cap', async () => {
    const text = Array.from({ length: DIFF_HIGHLIGHT_MAX_LINES + 1 }, () => 'x').join('\n')
    await expect(highlightDiffText(text, 'typescript')).resolves.toBeNull()
  })

  it('returns null past the char cap', async () => {
    const text = `const x = '${'y'.repeat(DIFF_HIGHLIGHT_MAX_CHARS)}'`
    await expect(highlightDiffText(text, 'typescript')).resolves.toBeNull()
  })

  it('returns null for an unknown language without throwing', async () => {
    await expect(highlightDiffText('hello', 'not-a-real-lang')).resolves.toBeNull()
  })

  it('colors an Astro component with the bundled grammar', async () => {
    const text = '---\nconst name = "Faiz"\n---\n<div class="a"></div>'
    const lines = await highlightDiffText(text, 'astro')
    expect(lines).not.toBeNull()
    const tokens = lines!.flat()
    expect(tokens.find((token) => token.content === 'const')?.dark).toBeTruthy()
    expect(tokens.find((token) => token.content === 'div')?.dark).toBeTruthy()
    expect(tokens.find((token) => token.content === '"Faiz"')?.dark).toBeTruthy()
  })

  it('strips carriage returns to align with diff line splitting', async () => {
    const lines = await highlightDiffText('const x = 1\r\nconst y = 2\r\n', 'typescript')
    expect(lines?.[0].map((t) => t.content).join('')).toBe('const x = 1')
    expect(lines?.[1].map((t) => t.content).join('')).toBe('const y = 2')
  })
})

describe('highlight cache', () => {
  it('reuses one result per text, language and theme, and serves it synchronously', async () => {
    _resetDiffHighlightCacheForTesting()
    const text = 'const cached = 1\nexport { cached }'
    expect(peekDiffHighlight(text, 'typescript', 'termul')).toBeUndefined()
    const first = highlightDiffText(text, 'typescript', 'termul')
    expect(highlightDiffText(text, 'typescript', 'termul')).toBe(first)
    const lines = await first
    expect(lines).not.toBeNull()
    expect(peekDiffHighlight(text, 'typescript', 'termul')).toBe(lines)
    // Another theme is its own entry.
    expect(peekDiffHighlight(text, 'typescript', 'other-theme')).toBeUndefined()
  })

  it('answers plain text synchronously without caching it', () => {
    expect(peekDiffHighlight('hello', 'plaintext')).toBeNull()
    expect(peekDiffHighlight('hello', 'not-a-real-lang')).toBeNull()
  })

  it('evicts the least recently used texts past its bound', async () => {
    _resetDiffHighlightCacheForTesting()
    const texts = Array.from({ length: 100 }, (_, i) => `const v${i} = ${i}`)
    await Promise.all(texts.map((text) => highlightDiffText(text, 'typescript', 'termul')))
    expect(peekDiffHighlight(texts[0], 'typescript', 'termul')).toBeUndefined()
    expect(peekDiffHighlight(texts[99], 'typescript', 'termul')).not.toBeUndefined()
  })

  it('keeps a text that is read synchronously ahead of texts nobody reads', async () => {
    _resetDiffHighlightCacheForTesting()
    const texts = Array.from({ length: 96 }, (_, i) => `const r${i} = ${i}`)
    await Promise.all(texts.map((text) => highlightDiffText(text, 'typescript', 'termul')))
    // The oldest text is shown again (a remount reads it synchronously).
    expect(peekDiffHighlight(texts[0], 'typescript', 'termul')).not.toBeUndefined()
    await highlightDiffText('const extra = 1', 'typescript', 'termul')
    expect(peekDiffHighlight(texts[0], 'typescript', 'termul')).not.toBeUndefined()
    expect(peekDiffHighlight(texts[1], 'typescript', 'termul')).toBeUndefined()
  })
})
