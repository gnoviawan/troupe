import { type BundledLanguage, bundledLanguages, codeToTokensWithThemes } from 'shiki'
import { logFrontendError } from '@/lib/log-api'
import { getLastAppliedColorThemeId } from '@/lib/themes/apply-color-theme'
import { syntaxShikiPair } from '@/lib/themes/syntax-shiki'

/** Skip highlighting beyond these bounds; the diff renders plain instead. */
export const DIFF_HIGHLIGHT_MAX_LINES = 2000
export const DIFF_HIGHLIGHT_MAX_CHARS = 100_000

/** A single highlighted token: raw text plus per-theme colors. */
export interface DiffToken {
  content: string
  light?: string
  dark?: string
  italic?: boolean
  bold?: boolean
}

export type DiffTokenLine = DiffToken[]

// TextMate font-style bitmask (vscode-textmate FontStyle: Italic=1, Bold=2).
const FONT_STYLE_ITALIC = 1
const FONT_STYLE_BOLD = 2

const EXT_TO_LANG: Record<string, BundledLanguage> = {
  ts: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  tsx: 'tsx',
  js: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  jsx: 'jsx',
  json: 'json',
  jsonc: 'jsonc',
  css: 'css',
  scss: 'scss',
  less: 'less',
  html: 'html',
  htm: 'html',
  vue: 'vue',
  svelte: 'svelte',
  astro: 'astro',
  py: 'python',
  rb: 'ruby',
  php: 'php',
  rs: 'rust',
  go: 'go',
  java: 'java',
  c: 'c',
  h: 'c',
  cpp: 'cpp',
  hpp: 'cpp',
  cc: 'cpp',
  cxx: 'cpp',
  cs: 'csharp',
  swift: 'swift',
  kt: 'kotlin',
  kts: 'kotlin',
  scala: 'scala',
  sh: 'bash',
  bash: 'bash',
  zsh: 'bash',
  fish: 'fish',
  ps1: 'powershell',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'toml',
  ini: 'ini',
  md: 'markdown',
  mdx: 'mdx',
  sql: 'sql',
  graphql: 'graphql',
  gql: 'graphql',
  xml: 'xml',
  lua: 'lua',
  r: 'r',
  dart: 'dart',
  ex: 'elixir',
  exs: 'elixir',
  hs: 'haskell',
  clj: 'clojure',
  vim: 'vim',
  dockerfile: 'dockerfile',
  diff: 'diff',
  patch: 'diff'
}

const FILENAME_TO_LANG: Record<string, BundledLanguage> = {
  dockerfile: 'dockerfile',
  makefile: 'makefile'
}

function isBundledLanguage(lang: string): lang is BundledLanguage {
  return Object.prototype.hasOwnProperty.call(bundledLanguages, lang)
}

/** Map a file path to a Shiki language id; unknown → plaintext. */
export function resolveDiffLanguage(filePath: string): BundledLanguage | 'plaintext' {
  const base = filePath.split('/').pop() ?? filePath
  const lower = base.toLowerCase()
  if (FILENAME_TO_LANG[lower]) return FILENAME_TO_LANG[lower]
  const dot = lower.lastIndexOf('.')
  if (dot < 0) return 'plaintext'
  return EXT_TO_LANG[lower.slice(dot + 1)] ?? 'plaintext'
}

/**
 * Highlight whole text to per-line tokens (dual theme). The whole text is
 * tokenized in one pass so multi-line constructs (block comments, template
 * literals) keep correct colors on every line. Returns null when over
 * budget or on any failure — the caller renders plain text instead.
 */
export function highlightDiffText(
  text: string,
  lang: string,
  themeId: string = getLastAppliedColorThemeId()
): Promise<DiffTokenLine[] | null> {
  if (!isHighlightable(text, lang)) return Promise.resolve(null)
  const variant = variantKey(lang, themeId)
  const entry = touchCacheEntry(text, variant)
  if (entry) return entry.promise
  const tokens = whenIdle().then(() => tokenize(text, lang, themeId))
  const created: HighlightCacheEntry = {
    promise: tokens.then((value) => (value === FAILED ? null : value)),
    value: undefined
  }
  storeCacheEntry(text, variant, created)
  void tokens.then((value) => {
    if (value === FAILED) dropCacheEntry(text, variant, created)
    else created.value = value
  })
  return created.promise
}

/**
 * The finished result of an earlier {@link highlightDiffText} call, read
 * synchronously: tokens or null (plain text: over budget, unknown language),
 * or undefined while not yet highlighted. A card that remounts (scrolled back
 * into view, its tab shown again) paints in color on its first frame instead
 * of flashing plain text and re-running Shiki.
 */
export function peekDiffHighlight(
  text: string,
  lang: string,
  themeId: string = getLastAppliedColorThemeId()
): DiffTokenLine[] | null | undefined {
  if (!isHighlightable(text, lang)) return null
  const variant = variantKey(lang, themeId)
  const value = highlightCache.get(text)?.get(variant)?.value
  // A used result counts as recent, so a card that keeps remounting keeps its
  // colors instead of being evicted ahead of texts nobody shows.
  if (value !== undefined) touchCacheEntry(text, variant)
  return value
}

function isHighlightable(text: string, lang: string): boolean {
  if (lang === 'plaintext' || !isBundledLanguage(lang)) return false
  if (text.length > DIFF_HIGHLIGHT_MAX_CHARS) return false
  let lines = 1
  for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) {
    if (++lines > DIFF_HIGHLIGHT_MAX_LINES) return false
  }
  return true
}

/*
 * Results cache. Keyed by the text itself (the store's own string, so the
 * lookup hash is computed once per string) and then by language and theme.
 * Least recently used texts go first once either bound is passed. A failed
 * highlight is dropped, so a later mount tries again.
 */
const HIGHLIGHT_CACHE_MAX_TEXTS = 96
const HIGHLIGHT_CACHE_MAX_CHARS = 1_000_000
const FAILED = Symbol('highlight-failed')

interface HighlightCacheEntry {
  promise: Promise<DiffTokenLine[] | null>
  /** Set once the promise settles successfully. */
  value: DiffTokenLine[] | undefined
}

const highlightCache = new Map<string, Map<string, HighlightCacheEntry>>()
let highlightCacheChars = 0

function variantKey(lang: string, themeId: string): string {
  return `${themeId}\u0000${lang}`
}

function touchCacheEntry(text: string, variant: string): HighlightCacheEntry | undefined {
  const variants = highlightCache.get(text)
  const entry = variants?.get(variant)
  if (!variants || !entry) return undefined
  highlightCache.delete(text)
  highlightCache.set(text, variants)
  return entry
}

function storeCacheEntry(text: string, variant: string, entry: HighlightCacheEntry): void {
  let variants = highlightCache.get(text)
  if (variants) {
    highlightCache.delete(text)
  } else {
    variants = new Map()
    highlightCacheChars += text.length
  }
  variants.set(variant, entry)
  highlightCache.set(text, variants)
  for (const [oldest] of highlightCache) {
    if (
      highlightCache.size <= HIGHLIGHT_CACHE_MAX_TEXTS &&
      highlightCacheChars <= HIGHLIGHT_CACHE_MAX_CHARS
    ) {
      break
    }
    if (oldest === text) break
    highlightCache.delete(oldest)
    highlightCacheChars -= oldest.length
  }
}

function dropCacheEntry(text: string, variant: string, entry: HighlightCacheEntry): void {
  const variants = highlightCache.get(text)
  if (variants?.get(variant) !== entry) return
  variants.delete(variant)
  if (variants.size === 0) {
    highlightCache.delete(text)
    highlightCacheChars -= text.length
  }
}

/** Test seam: forget every cached result. */
export function _resetDiffHighlightCacheForTesting(): void {
  highlightCache.clear()
  highlightCacheChars = 0
}

/**
 * Resolves when the main thread is idle (or after a short cap), so a chat
 * that mounts many diff cards at once paints them first and tokenizes them
 * one idle slice at a time instead of in one long task.
 */
function whenIdle(): Promise<void> {
  return new Promise((resolve) => {
    if (typeof window !== 'undefined' && typeof window.requestIdleCallback === 'function') {
      window.requestIdleCallback(() => resolve(), { timeout: 300 })
    } else {
      setTimeout(resolve, 0)
    }
  })
}

async function tokenize(
  text: string,
  lang: string,
  themeId: string
): Promise<DiffTokenLine[] | typeof FAILED> {
  if (!isBundledLanguage(lang)) return FAILED
  // Strip CRs so token streams align 1:1 with diffLines() (which trims a
  // trailing CR per line). Line count is unchanged by this.
  const clean = text.replace(/\r/g, '')
  try {
    const [light, dark] = syntaxShikiPair(themeId)
    const lines = await codeToTokensWithThemes(clean, {
      lang,
      themes: { light, dark }
    })
    return lines.map((tokens) =>
      tokens.map((token) => {
        const style = token.variants.light ?? token.variants.dark
        const fontStyle = style?.fontStyle ?? 0
        return {
          content: token.content,
          light: token.variants.light?.color,
          dark: token.variants.dark?.color,
          italic: (fontStyle & FONT_STYLE_ITALIC) !== 0 ? true : undefined,
          bold: (fontStyle & FONT_STYLE_BOLD) !== 0 ? true : undefined
        } satisfies DiffToken
      })
    )
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: 'diff-highlight.highlightDiffText',
      message: `highlight failed for lang '${lang}': ${error instanceof Error ? error.message : String(error)}`
    })
    return FAILED
  }
}
