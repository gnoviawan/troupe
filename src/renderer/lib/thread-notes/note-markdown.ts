/**
 * The small Markdown subset a note body renders: paragraphs (single line
 * breaks kept), fenced code, bullet and numbered lists, quotes, checklists
 * (`- [ ] item`, `- [x] item` and the shorthand `[] item`), and inline code,
 * bold, italic and links. Pure parsing, no HTML: the card renders the tree
 * with React, so nothing in a note can inject markup.
 */

export type NoteInline =
  | { kind: 'text'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'strong'; children: NoteInline[] }
  | { kind: 'em'; children: NoteInline[] }
  | { kind: 'link'; href: string; children: NoteInline[] }

export interface NoteCheckItem {
  checked: boolean
  /** Index of the item's line in the note body, for toggling it in place. */
  line: number
  content: NoteInline[]
}

export type NoteBlock =
  | { kind: 'paragraph'; lines: NoteInline[][] }
  | { kind: 'code'; language: string; text: string }
  | { kind: 'list'; ordered: boolean; start: number; items: NoteInline[][] }
  | { kind: 'checklist'; items: NoteCheckItem[] }
  | { kind: 'quote'; lines: NoteInline[][] }

const FENCE_RE = /^\s*(`{3,}|~{3,})\s*([\w+#.-]*)\s*$/
/** `- [ ] x`, `* [x] x`, `[ ] x`, `[] x`, `[x] x`. */
const CHECK_RE = /^(\s*(?:[-*+]\s+)?)\[( |x|X)?\](?:\s+(.*))?$/
const BULLET_RE = /^\s*[-*+]\s+(.*)$/
const ORDERED_RE = /^\s*(\d{1,9})[.)]\s+(.*)$/
const QUOTE_RE = /^\s*>\s?(.*)$/

const CLOSING_FENCE_RE = /^\s*(`{3,}|~{3,})[ \t]*$/

/**
 * A line that closes a fence opened with `marker`: the same character, at
 * least as long, and nothing after it but spaces or tabs (CommonMark). A
 * line like "```ts" inside the block is code, not the end of it.
 */
function isClosingFence(line: string, marker: string): boolean {
  const run = CLOSING_FENCE_RE.exec(line)?.[1]
  return run !== undefined && run[0] === marker[0] && run.length >= marker.length
}

export function parseNoteMarkdown(source: string): NoteBlock[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n')
  const blocks: NoteBlock[] = []
  let i = 0
  while (i < lines.length) {
    const line = lines[i] ?? ''
    if (line.trim() === '') {
      i++
      continue
    }
    const fence = FENCE_RE.exec(line)
    if (fence) {
      const marker = fence[1] ?? '```'
      const body: string[] = []
      i++
      while (i < lines.length && !isClosingFence(lines[i] ?? '', marker)) {
        body.push(lines[i] ?? '')
        i++
      }
      i++ // the closing fence (or past the end)
      blocks.push({ kind: 'code', language: fence[2] ?? '', text: body.join('\n') })
      continue
    }
    if (CHECK_RE.test(line)) {
      const items: NoteCheckItem[] = []
      let match = CHECK_RE.exec(lines[i] ?? '')
      while (i < lines.length && match) {
        items.push({
          checked: (match[2] ?? '').toLowerCase() === 'x',
          line: i,
          content: parseInline(match[3] ?? '')
        })
        i++
        match = CHECK_RE.exec(lines[i] ?? '')
      }
      blocks.push({ kind: 'checklist', items })
      continue
    }
    const ordered = ORDERED_RE.exec(line)
    if (ordered || BULLET_RE.test(line)) {
      const re = ordered ? ORDERED_RE : BULLET_RE
      const items: NoteInline[][] = []
      while (i < lines.length && !CHECK_RE.test(lines[i] ?? '')) {
        const match = re.exec(lines[i] ?? '')
        if (!match) break
        items.push(parseInline((ordered ? match[2] : match[1]) ?? ''))
        i++
      }
      blocks.push({
        kind: 'list',
        ordered: Boolean(ordered),
        start: ordered ? Number(ordered[1]) : 1,
        items
      })
      continue
    }
    if (QUOTE_RE.test(line)) {
      const quoted: NoteInline[][] = []
      let match = QUOTE_RE.exec(line)
      while (i < lines.length && match) {
        quoted.push(parseInline(match[1] ?? ''))
        i++
        match = QUOTE_RE.exec(lines[i] ?? '')
      }
      blocks.push({ kind: 'quote', lines: quoted })
      continue
    }
    const paragraph: NoteInline[][] = []
    while (i < lines.length && startsParagraphLine(lines[i] ?? '')) {
      paragraph.push(parseInline(lines[i] ?? ''))
      i++
    }
    blocks.push({ kind: 'paragraph', lines: paragraph })
  }
  return blocks
}

function startsParagraphLine(line: string): boolean {
  return (
    line.trim() !== '' &&
    !FENCE_RE.test(line) &&
    !CHECK_RE.test(line) &&
    !BULLET_RE.test(line) &&
    !ORDERED_RE.test(line) &&
    !QUOTE_RE.test(line)
  )
}

const SAFE_HREF_RE = /^(?:https?:\/\/|mailto:)/i
/** Trailing punctuation that ends a sentence, not a bare URL. */
const URL_TAIL_RE = /[.,:;!?'")\]]+$/

/**
 * Inline code first (its content is literal), then links, bold, italic and
 * bare URLs. Emphasis needs non-space just inside its markers, and `_` only
 * counts at word edges, so `snake_case` and `2 * 3` stay text.
 */
export function parseInline(text: string): NoteInline[] {
  const out: NoteInline[] = []
  let plain = ''
  const flush = (): void => {
    if (plain) out.push({ kind: 'text', text: plain })
    plain = ''
  }
  let i = 0
  while (i < text.length) {
    const rest = text.slice(i)
    const ch = text[i]
    if (ch === '`') {
      const end = text.indexOf('`', i + 1)
      if (end > i + 1) {
        flush()
        out.push({ kind: 'code', text: text.slice(i + 1, end) })
        i = end + 1
        continue
      }
    }
    if (ch === '[') {
      const link = /^\[([^\]\n]+)\]\(([^\s)]+)\)/.exec(rest)
      if (link?.[1] && link[2] && SAFE_HREF_RE.test(link[2])) {
        flush()
        out.push({ kind: 'link', href: link[2], children: parseInline(link[1]) })
        i += link[0].length
        continue
      }
    }
    if ((ch === '*' || ch === '_') && text[i + 1] === ch) {
      const marker = ch + ch
      const end = findClosing(text, marker, i + 2)
      if (end > 0 && (ch === '*' || isWordEdge(text, i, end + 2))) {
        flush()
        out.push({ kind: 'strong', children: parseInline(text.slice(i + 2, end)) })
        i = end + 2
        continue
      }
    }
    if ((ch === '*' || ch === '_') && text[i + 1] !== ch && !isWordChar(text[i - 1])) {
      const end = findClosing(text, ch, i + 1)
      if (end > 0 && !isWordChar(text[end + 1]) && (ch === '*' || isWordEdge(text, i, end + 1))) {
        flush()
        out.push({ kind: 'em', children: parseInline(text.slice(i + 1, end)) })
        i = end + 1
        continue
      }
    }
    if ((ch === 'h' || ch === 'H') && !isWordChar(text[i - 1])) {
      const url = /^https?:\/\/[^\s<>]+/i.exec(rest)
      if (url) {
        const href = url[0].replace(URL_TAIL_RE, '')
        if (href.length > 'https://'.length) {
          flush()
          out.push({ kind: 'link', href, children: [{ kind: 'text', text: href }] })
          i += href.length
          continue
        }
      }
    }
    plain += ch
    i++
  }
  flush()
  return out
}

/** Index of `marker` closing a span whose content starts at `from`, with non-space at both ends. */
function findClosing(text: string, marker: string, from: number): number {
  if (from >= text.length || /\s/.test(text[from] ?? '')) return -1
  let at = text.indexOf(marker, from)
  while (at !== -1) {
    if (at > from && !/\s/.test(text[at - 1] ?? '')) return at
    at = text.indexOf(marker, at + 1)
  }
  return -1
}

function isWordChar(ch: string | undefined): boolean {
  return ch !== undefined && /[\p{L}\p{N}_]/u.test(ch)
}

/** `_` emphasis must not sit inside a word on either side. */
function isWordEdge(text: string, open: number, closeEnd: number): boolean {
  return !isWordChar(text[open - 1]) && !isWordChar(text[closeEnd])
}

/** Flip the checklist item on `line` between `[ ]` and `[x]`; other text is untouched. */
export function toggleChecklistLine(source: string, line: number): string {
  const lines = source.split('\n')
  const current = lines[line]
  if (current === undefined) return source
  const match = CHECK_RE.exec(current.replace(/\r$/, ''))
  if (!match) return source
  const checked = (match[2] ?? '').toLowerCase() === 'x'
  const prefix = match[1] ?? ''
  const tail = current.slice(current.indexOf(']', prefix.length) + 1)
  lines[line] = `${prefix}[${checked ? ' ' : 'x'}]${tail}`
  return lines.join('\n')
}

const CHECK_PREFIX = '- [ ] '

/**
 * Start a checklist item at the caret: on the caret's line when it is empty,
 * else on a new line after it. Returns the new value and caret.
 */
export function insertChecklistPrefix(
  value: string,
  caret: number
): { value: string; caret: number } {
  const at = Math.max(0, Math.min(caret, value.length))
  // At 0 there is no line before the caret (`lastIndexOf('\n', -1)` would
  // still match a leading newline).
  const lineStart = at === 0 ? 0 : value.lastIndexOf('\n', at - 1) + 1
  const nextBreak = value.indexOf('\n', at)
  const lineEnd = nextBreak === -1 ? value.length : nextBreak
  const line = value.slice(lineStart, lineEnd)
  if (line.trim() === '') {
    const next = value.slice(0, lineStart) + CHECK_PREFIX + value.slice(lineEnd)
    return { value: next, caret: lineStart + CHECK_PREFIX.length }
  }
  const insert = `\n${CHECK_PREFIX}`
  return {
    value: value.slice(0, lineEnd) + insert + value.slice(lineEnd),
    caret: lineEnd + insert.length
  }
}
