/**
 * DOM helpers that tie an excerpt to the text of its chat bubble
 * (`[data-chat-message-id]`, set by `ChatMessage`). Offsets count
 * non-whitespace characters, because a selection's text and the bubble's
 * `textContent` disagree on line breaks and spacing but never on the rest.
 */

const MESSAGE_BUBBLE_SELECTOR = '[data-chat-message-id]'

export interface ExcerptSource {
  messageId: string
  role: 'user' | 'agent'
  offset?: { start: number; end: number }
}

const WS_RE = /\s/

function countNonWhitespace(text: string): number {
  // UTF-16 units, like the index below, so an emoji counts the same on both sides.
  let count = 0
  for (let i = 0; i < text.length; i++) if (!WS_RE.test(text[i])) count += 1
  return count
}

function bubbleOf(node: Node): HTMLElement | null {
  const element = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement
  return (element?.closest(MESSAGE_BUBBLE_SELECTOR) as HTMLElement | null) ?? null
}

/** Non-whitespace characters of `bubble` before the point (`node`, `offset`). */
function offsetWithin(bubble: HTMLElement, node: Node, offset: number): number {
  const range = document.createRange()
  range.setStart(bubble, 0)
  range.setEnd(node, offset)
  return countNonWhitespace(range.toString())
}

/** The bubble a selection starts in, and where the selection sits when it stays inside it. */
export function excerptSourceOf(range: Range): ExcerptSource | null {
  const bubble = bubbleOf(range.startContainer)
  const messageId = bubble?.dataset.chatMessageId
  if (!bubble || !messageId) return null
  const role = bubble.dataset.chatMessageRole === 'user' ? 'user' : 'agent'
  if (bubbleOf(range.endContainer) !== bubble) return { messageId, role }
  try {
    const start = offsetWithin(bubble, range.startContainer, range.startOffset)
    const end = start + countNonWhitespace(range.toString())
    return { messageId, role, offset: { start, end } }
  } catch {
    return { messageId, role }
  }
}

interface TextIndex {
  /** The bubble's non-whitespace characters, in order. */
  chars: string
  /** For each of them: its text node and offset in that node. */
  at: Array<{ node: Text; offset: number }>
}

function indexText(root: HTMLElement): TextIndex {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  let chars = ''
  const at: TextIndex['at'] = []
  for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
    const value = node.data
    for (let i = 0; i < value.length; i++) {
      const char = value[i]
      if (WS_RE.test(char)) continue
      chars += char
      at.push({ node, offset: i })
    }
  }
  return { chars, at }
}

/**
 * The range of `excerpt` inside `bubble`: the occurrence at the saved offset
 * when it still matches, else the occurrence nearest to it, else null (the
 * caller falls back to the whole bubble).
 */
export function findExcerptRange(
  bubble: HTMLElement,
  excerpt: string,
  offset?: { start: number; end: number }
): Range | null {
  const target = excerpt.replace(/\s+/g, '')
  if (target === '') return null
  const { chars, at } = indexText(bubble)
  let start = -1
  if (offset && chars.slice(offset.start, offset.start + target.length) === target) {
    start = offset.start
  } else {
    const want = offset?.start ?? 0
    for (let i = chars.indexOf(target); i !== -1; i = chars.indexOf(target, i + 1)) {
      if (start === -1 || Math.abs(i - want) < Math.abs(start - want)) start = i
      if (i > want) break
    }
  }
  if (start === -1) return null
  const first = at[start]
  const last = at[start + target.length - 1]
  if (!first || !last) return null
  const range = document.createRange()
  range.setStart(first.node, first.offset)
  range.setEnd(last.node, last.offset + 1)
  return range
}

/** What the chat hands the Notes store for one saved selection. */
export interface ExcerptPayload {
  text: string
  isCode: boolean
  source: ExcerptSource | null
}

/** `[data-chat-message-id="…"]` for one message, escaped. */
export function messageBubbleSelector(messageId: string): string {
  const escaped =
    typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
      ? CSS.escape(messageId)
      : messageId.replace(/["\\]/g, '\\$&')
  return `[data-chat-message-id="${escaped}"]`
}

/**
 * A whole message as an excerpt: the touch path's "Save to Notes", where the
 * message's actions sheet stands in for a pointer selection. Reads the
 * rendered text (not the Markdown source), so the excerpt matches the bubble
 * and tints in it like a selection would. Null when the message has no
 * mounted bubble or no text.
 */
export function messageExcerpt(
  messageId: string,
  root: ParentNode = document
): ExcerptPayload | null {
  const bubble = root.querySelector<HTMLElement>(messageBubbleSelector(messageId))
  if (!bubble) return null
  const text = (bubble.innerText || bubble.textContent || '').replace(/\r\n?/g, '\n').trim()
  if (!text) return null
  const range = document.createRange()
  range.selectNodeContents(bubble)
  const only = bubble.querySelectorAll('[data-streamdown="code-block-body"]')
  // A message that is one code block and nothing else saves as code.
  const isCode =
    only.length === 1 && (only[0]?.textContent ?? '').trim() === bubble.textContent?.trim()
  return { text, isCode, source: excerptSourceOf(range) }
}

/** Payload of a selection dragged from the chat towards the Notes panel. */
export interface DraggedExcerpt extends ExcerptPayload {
  chatId: string
  author?: string
}

/** The drag data type the Notes panel accepts. */
const NOTE_EXCERPT_MIME = 'application/x-troupe-note-excerpt'

const GHOST_MAX_CHARS = 140

/** True when a drag carries a chat excerpt the Notes panel can take. */
export function isExcerptDrag(dataTransfer: DataTransfer | null): boolean {
  return dataTransfer?.types.includes(NOTE_EXCERPT_MIME) ?? false
}

/** The excerpt a drop carries, or null for anything else (or a malformed payload). */
export function readExcerptDrag(dataTransfer: DataTransfer | null): DraggedExcerpt | null {
  const raw = dataTransfer?.getData(NOTE_EXCERPT_MIME)
  if (!raw) return null
  try {
    const value = JSON.parse(raw) as Partial<DraggedExcerpt>
    if (typeof value.chatId !== 'string' || typeof value.text !== 'string' || !value.text.trim()) {
      return null
    }
    const source = value.source
    return {
      chatId: value.chatId,
      text: value.text,
      isCode: value.isCode === true,
      author: typeof value.author === 'string' ? value.author : undefined,
      source:
        source && typeof source.messageId === 'string'
          ? {
              messageId: source.messageId,
              role: source.role === 'user' ? 'user' : 'agent',
              offset: source.offset
            }
          : null
    }
  } catch {
    return null
  }
}

/**
 * Put the excerpt on the drag and replace the browser's text snapshot with a
 * small card ghost. The ghost has to be in the document when `setDragImage`
 * runs; it is removed on the next frame, once the browser has captured it.
 */
export function startExcerptDrag(dataTransfer: DataTransfer, excerpt: DraggedExcerpt): void {
  dataTransfer.setData(NOTE_EXCERPT_MIME, JSON.stringify(excerpt))
  dataTransfer.effectAllowed = 'copy'
  const ghost = document.createElement('div')
  ghost.className =
    'pointer-events-none fixed -left-[9999px] top-0 w-56 rounded-lg border-[0.5px] border-border bg-card p-2 text-xs leading-4 text-foreground shadow-md'
  const text =
    excerpt.text.length > GHOST_MAX_CHARS
      ? `${excerpt.text.slice(0, GHOST_MAX_CHARS).trimEnd()}…`
      : excerpt.text
  const well = document.createElement('div')
  well.className = excerpt.isCode
    ? 'line-clamp-3 whitespace-pre-wrap break-all rounded-md border-[0.5px] border-border bg-background px-2 py-1 font-mono'
    : 'line-clamp-3 rounded-md border-[0.5px] border-border bg-background px-2 py-1'
  well.textContent = text
  ghost.append(well)
  document.body.append(ghost)
  if (typeof dataTransfer.setDragImage === 'function') dataTransfer.setDragImage(ghost, 16, 16)
  requestAnimationFrame(() => ghost.remove())
}
