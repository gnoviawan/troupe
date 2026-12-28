/**
 * Pure helpers for the @-file mention menu. Kept free of React/store so they
 * can be unit-tested directly. Mirrors the slash-menu-model split.
 *
 * A mention token is an `@` preceded by start-of-text, whitespace, or the end
 * of a pill, plus the contiguous non-whitespace, non-`@` run after it. The
 * token is "active" while the caret sits within `(at, end]`. See ADR 0003.
 */

import { defaultFilter } from 'cmdk'
import type { CanvasRef } from '@/lib/composer/canvas-tokens'
import { basename } from '@/lib/path-basename'
import { isComposerTriggerBoundary } from '@/lib/skill-tokens'
import type { NoteColor } from '@/lib/thread-notes/note-model'
import { bestFirst, type MatchFields, rankByFields, type Scored, scoreFields } from './menu-match'

export interface MentionToken {
  /** Index of the `@` in the composer value. */
  at: number
  /** Exclusive end of the @word (one past the last token char). */
  end: number
  /** The text after `@` up to `end` (may be empty for a bare `@`). */
  query: string
}

function isTokenChar(c: string): boolean {
  return !/\s/.test(c) && c !== '@'
}

/**
 * Find the active @mention token at the given caret, or null. When several
 * `@` chars precede the caret, the nearest one that forms a valid token wins.
 */
export function activeMentionToken(value: string, caret: number): MentionToken | null {
  if (caret < 0 || caret > value.length) return null
  for (let i = caret - 1; i >= 0; i--) {
    if (value[i] !== '@') continue
    if (!isComposerTriggerBoundary(value, i)) continue
    let end = i + 1
    while (end < value.length && isTokenChar(value[end])) end++
    if (caret > i && caret <= end) {
      return { at: i, end, query: value.slice(i + 1, end) }
    }
  }
  return null
}

/** True when an active @mention token sits at the caret. */
export function isMentionTrigger(value: string, caret: number): boolean {
  return activeMentionToken(value, caret) !== null
}

/** Remove the @token from the value (the caller moves the caret to `token.at`). */
export function spliceMentionToken(value: string, token: MentionToken): string {
  return value.slice(0, token.at) + value.slice(token.end)
}

// ----- Section building ----------------------------------------------------

/**
 * A resolved file-mention candidate. `relPath`/`name` are display fields;
 * `absPath` is the absolute OS path used to build the `resource_link` URI.
 * Constructed by the composer hook from a `SearchFileHit` + the search root.
 */
export interface MentionMatch {
  relPath: string
  /**
   * Absolute OS path. Folder matches (`kind: 'dir'`) carry a trailing `/` — the
   * dir marker the file token reuses (see `isFolderTokenPath`) — so a folder and
   * a same-named file never share a key.
   */
  absPath: string
  name: string
  ignored: boolean
  /** Absent means `'file'` (old persisted recents and payloads). */
  kind?: 'file' | 'dir'
}

/** Folders render in their own section and never crowd out files. */
export const MAX_FOLDER_RESULTS = 20

export function isFolderMatch(m: MentionMatch): boolean {
  return m.kind === 'dir'
}

export type MentionPanel =
  | { kind: 'root' }
  | { kind: 'conversations' }
  | { kind: 'notes' }
  | { kind: 'explorer'; dir: string }
  | { kind: 'canvas' }

export interface ConversationMatch {
  sessionId: string
  title: string
  agentName: string | null
  lastActivityAt: number
  running: boolean
}

/** One note of the current chat, as the Notes panel of the menu lists it. */
export interface NoteMatch {
  noteId: string
  title: string
  /** "Excerpt", "Code excerpt" or "Note". */
  kindLabel: string
  author: string | null
  createdAt: number
  color: NoteColor
  /** Excerpt and note text, for the filter. */
  text: string
}

export type MentionRow =
  | { kind: 'category'; target: 'conversations' | 'notes' | 'explorer' | 'canvas' }
  | { kind: 'use-folder'; match: MentionMatch }
  | { kind: 'file'; match: MentionMatch }
  | { kind: 'dir'; match: MentionMatch }
  | { kind: 'conversation'; conversation: ConversationMatch }
  | { kind: 'note'; note: NoteMatch }
  | { kind: 'canvas-layer'; ref: CanvasRef; selection: boolean }

export type DirListing =
  | { status: 'loading' }
  | { status: 'ready'; entries: MentionMatch[] }
  | { status: 'error' }

export interface MentionItem {
  key: string
  label: string
  description: string | null
  ignored: boolean
  row: MentionRow
}

export interface MentionSection {
  id: string
  heading?: string
  notice?: string
  items: MentionItem[]
}

/** One layer the canvas panel lists (ids as decimal text). */
export interface CanvasLayerItem {
  id: string
  name: string
  /** `FRAME · 320×480`-style detail line. */
  detail: string
}

export type CanvasListing =
  | { status: 'loading' }
  | {
      status: 'ready'
      pageName: string | null
      /** The selection as one ref, null when nothing is selected. */
      selection: { ref: CanvasRef; detail: string } | null
      layers: CanvasLayerItem[]
    }
  | { status: 'error' }

export interface MentionMenuInput {
  panel: MentionPanel
  root: string
  filter: string
  matches: MentionMatch[]
  recents: MentionMatch[]
  conversations: ConversationMatch[]
  /** The current chat's notes; the root lists a Notes category when there are any. */
  notes?: NoteMatch[]
  listing?: DirListing
  /** True when the project's canvas is open: the root lists a Canvas category. */
  canvasAvailable?: boolean
  canvas?: CanvasListing
}

export const MAX_ROOT_CONVERSATION_RESULTS = 5

export const CONVERSATIONS_EMPTY_LABEL = 'No other chats in this project yet.'
export const CONVERSATIONS_NO_MATCH_LABEL = 'No chats match. Try another title.'

export const MAX_ROOT_NOTE_RESULTS = 5

export const NOTES_EMPTY_LABEL = 'No notes in this chat yet.'
export const NOTES_NO_MATCH_LABEL = 'No notes match. Try other words.'

export const CANVAS_EMPTY_LABEL = 'Nothing on this canvas page yet.'
export const CANVAS_NO_MATCH_LABEL = 'No layers match. Try another name.'
export const CANVAS_ERROR_LABEL = "Couldn't read the canvas"

export const LISTING_LOADING_LABEL = 'Loading…'
export const LISTING_ERROR_LABEL = "Couldn't list this folder"
export const LISTING_EMPTY_LABEL = 'This folder is empty'

export const MAX_LISTING_ENTRIES = 200

export function relativeDir(root: string, dir: string): string {
  if (dir === root || !dir.startsWith(`${root}/`)) return ''
  return `${dir.slice(root.length + 1)}/`
}

export function folderDir(m: MentionMatch): string {
  return m.absPath.replace(/\/$/, '')
}

function matchItem(m: MentionMatch, description: string | null): MentionItem {
  return {
    key: m.absPath,
    label: m.name,
    description,
    ignored: m.ignored,
    row: isFolderMatch(m) ? { kind: 'dir', match: m } : { kind: 'file', match: m }
  }
}

function dedupByPath(matches: MentionMatch[]): MentionMatch[] {
  const seen = new Set<string>()
  const out: MentionMatch[] = []
  for (const m of matches) {
    if (seen.has(m.absPath)) continue
    seen.add(m.absPath)
    out.push(m)
  }
  return out
}

function searchSections(matches: MentionMatch[]): MentionSection[] {
  const deduped = dedupByPath(matches)
  const files = deduped.filter((m) => !isFolderMatch(m)).map((m) => matchItem(m, m.relPath))
  const folders = deduped
    .filter(isFolderMatch)
    .slice(0, MAX_FOLDER_RESULTS)
    .map((m) => matchItem(m, m.relPath))
  const sections: MentionSection[] = []
  if (files.length > 0) sections.push({ id: 'files', heading: 'Files', items: files })
  if (folders.length > 0) sections.push({ id: 'folders', heading: 'Folders', items: folders })
  return sections
}

function listingNotice(listing: DirListing | undefined): string | undefined {
  if (!listing || listing.status === 'loading') return LISTING_LOADING_LABEL
  if (listing.status === 'error') return LISTING_ERROR_LABEL
  return listing.entries.length === 0 ? LISTING_EMPTY_LABEL : undefined
}

function explorerSections(
  dir: string,
  root: string,
  recents: MentionMatch[],
  listing: DirListing | undefined
): MentionSection[] {
  const all = listing?.status === 'ready' ? listing.entries : []
  const entries = all.slice(0, MAX_LISTING_ENTRIES).map((m) => matchItem(m, null))
  const notice = listingNotice(listing)
  const hidden = all.length - entries.length
  const hiddenNotice: MentionSection[] =
    hidden > 0
      ? [
          {
            id: 'listing-hidden',
            notice: `${hidden} more not shown. Type a name to search.`,
            items: []
          }
        ]
      : []
  if (dir === root) {
    const sections: MentionSection[] = []
    if (recents.length > 0) {
      sections.push({
        id: 'recents',
        heading: 'Recent',
        items: recents.map((m) => matchItem(m, m.relPath))
      })
    }
    sections.push({ id: 'listing', heading: `${basename(root)}/`, notice, items: entries })
    return sections.concat(hiddenNotice)
  }
  const rel = relativeDir(root, dir)
  const folder: MentionMatch = {
    relPath: rel.replace(/\/$/, ''),
    absPath: `${dir}/`,
    name: basename(dir),
    ignored: false,
    kind: 'dir'
  }
  const useFolder: MentionItem = {
    key: `use:${folder.absPath}`,
    label: 'Use this folder',
    description: rel,
    ignored: false,
    row: { kind: 'use-folder', match: folder }
  }
  return [
    { id: 'this-folder', items: [useFolder] },
    { id: 'listing', notice, items: entries },
    ...hiddenNotice
  ]
}

function conversationItem(c: ConversationMatch): MentionItem {
  return {
    key: `conversation:${c.sessionId}`,
    label: c.title,
    description: null,
    ignored: false,
    row: { kind: 'conversation', conversation: c }
  }
}

function conversationFields(c: ConversationMatch): MatchFields {
  return { names: [c.title], details: [c.agentName] }
}

function noteItem(n: NoteMatch): MentionItem {
  return {
    key: `note:${n.noteId}`,
    label: n.title,
    description: n.kindLabel,
    ignored: false,
    row: { kind: 'note', note: n }
  }
}

function noteFields(n: NoteMatch): MatchFields {
  return { names: [n.title], details: [n.text, n.author] }
}

function canvasSections(canvas: CanvasListing | undefined, filter: string): MentionSection[] {
  if (!canvas || canvas.status === 'loading') {
    return [{ id: 'canvas-status', notice: LISTING_LOADING_LABEL, items: [] }]
  }
  if (canvas.status === 'error') {
    return [{ id: 'canvas-status', notice: CANVAS_ERROR_LABEL, items: [] }]
  }
  const sections: MentionSection[] = []
  const { selection } = canvas
  if (
    selection &&
    scoreFields(filter, { names: [selection.ref.label, 'selection'], details: [] }) !== null
  ) {
    sections.push({
      id: 'canvas-selection',
      heading: 'Selection',
      items: [
        {
          key: `canvas-selection:${selection.ref.ids.join(',')}`,
          label: selection.ref.label,
          description: selection.detail,
          ignored: false,
          row: { kind: 'canvas-layer', ref: selection.ref, selection: true }
        }
      ]
    })
  }
  const layers = rankByFields(canvas.layers, filter, (layer) => ({
    names: [layer.name],
    details: []
  })).map(
    ({ value: layer }): MentionItem => ({
      key: `canvas-layer:${layer.id}`,
      label: layer.name,
      description: layer.detail,
      ignored: false,
      row: {
        kind: 'canvas-layer',
        ref: { label: layer.name, ids: [layer.id] },
        selection: false
      }
    })
  )
  if (layers.length > 0) {
    sections.push({ id: 'canvas-layers', heading: canvas.pageName ?? 'Page', items: layers })
  }
  return sections
}

function categorySection(
  root: string,
  conversationCount: number,
  canvasAvailable: boolean,
  noteCount: number
): MentionSection {
  const notes: MentionItem[] =
    noteCount > 0
      ? [
          {
            key: 'category:notes',
            label: 'Notes',
            description: `${noteCount} in this chat`,
            ignored: false,
            row: { kind: 'category', target: 'notes' }
          }
        ]
      : []
  const canvas: MentionItem[] = canvasAvailable
    ? [
        {
          key: 'category:canvas',
          label: 'Canvas',
          description: 'Selection and layers on the current page',
          ignored: false,
          row: { kind: 'category', target: 'canvas' }
        }
      ]
    : []
  return {
    id: 'categories',
    items: [
      {
        key: 'category:conversations',
        label: 'Conversations',
        description: `${conversationCount} in this project`,
        ignored: false,
        row: { kind: 'category', target: 'conversations' }
      },
      ...notes,
      {
        key: 'category:explorer',
        label: 'Explorer',
        description: `Files and folders in ${basename(root)}/`,
        ignored: false,
        row: { kind: 'category', target: 'explorer' }
      },
      ...canvas
    ]
  }
}

/**
 * The best name score among a search section's host-ranked files or folders,
 * scored on what the host scored: the name, or the relative path when the
 * query spans folders.
 */
function bestMatchScore(section: MentionSection, filter: string): number {
  const spansFolders = /[\\/]/.test(filter)
  return Math.max(
    0,
    ...section.items.map((item) =>
      item.row.kind === 'file' || item.row.kind === 'dir'
        ? defaultFilter(spansFolders ? item.row.match.relPath : item.row.match.name, filter)
        : 0
    )
  )
}

/**
 * The root's search: each list keeps its best rows (the caps apply after
 * ranking), then the sections order by their best row, ties in list order, so
 * a weak fuzzy chat title never takes the highlight from an exact file name.
 */
function rootSearchSections(
  filter: string,
  conversations: ConversationMatch[],
  notes: NoteMatch[],
  matches: MentionMatch[]
): MentionSection[] {
  const sections: Scored<MentionSection>[] = []
  const chats = rankByFields(conversations, filter, conversationFields).slice(
    0,
    MAX_ROOT_CONVERSATION_RESULTS
  )
  if (chats.length > 0) {
    const items = chats.map((s) => conversationItem(s.value))
    sections.push({
      value: { id: 'conversations', heading: 'Conversations', items },
      score: chats[0].score
    })
  }
  const noteHits = rankByFields(notes, filter, noteFields).slice(0, MAX_ROOT_NOTE_RESULTS)
  if (noteHits.length > 0) {
    const items = noteHits.map((s) => noteItem(s.value))
    sections.push({ value: { id: 'notes', heading: 'Notes', items }, score: noteHits[0].score })
  }
  for (const section of searchSections(matches)) {
    sections.push({ value: section, score: bestMatchScore(section, filter) })
  }
  return bestFirst(sections)
}

export function buildMentionSections(input: MentionMenuInput): MentionSection[] {
  const { panel, root, recents, conversations, matches, listing } = input
  const filter = input.filter.trim()
  const notes = input.notes ?? []
  if (panel.kind === 'canvas') return canvasSections(input.canvas, filter)
  if (panel.kind === 'notes') {
    const items = rankByFields(notes, filter, noteFields).map((s) => noteItem(s.value))
    return items.length > 0 ? [{ id: 'notes', items }] : []
  }
  if (panel.kind === 'conversations') {
    const items = rankByFields(conversations, filter, conversationFields).map((s) =>
      conversationItem(s.value)
    )
    return items.length > 0 ? [{ id: 'conversations', items }] : []
  }
  const searching = filter !== ''
  if (searching && panel.kind === 'root') {
    return rootSearchSections(filter, conversations, notes, matches)
  }
  if (searching) return searchSections(matches)
  if (panel.kind === 'explorer') return explorerSections(panel.dir, root, recents, listing)
  return [categorySection(root, conversations.length, input.canvasAvailable ?? false, notes.length)]
}

/** "1 note" / "3 notes". */
export function noteCountLabel(count: number): string {
  return count === 1 ? '1 note' : `${count} notes`
}

export function mentionPanelHeader(
  panel: MentionPanel,
  root: string,
  noteCount = 0
): { title: string; crumb: string } | null {
  if (panel.kind === 'root') return null
  if (panel.kind === 'conversations') return { title: 'Conversations', crumb: '' }
  if (panel.kind === 'notes') return { title: 'Notes', crumb: `· ${noteCountLabel(noteCount)}` }
  if (panel.kind === 'canvas') return { title: 'Canvas', crumb: '' }
  return { title: 'Explorer', crumb: relativeDir(root, panel.dir) }
}

export interface MentionMenuView {
  panelKey: string
  header: { title: string; crumb: string } | null
  enter: 'forward' | 'back' | 'none'
  sections: MentionSection[]
  emptyLabel: string
}
