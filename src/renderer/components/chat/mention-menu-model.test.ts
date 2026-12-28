import { describe, expect, it } from 'vitest'
import { commandToken, fileToken, SKILL_PAD_CHAR, skillToken } from '@/lib/skill-tokens'
import {
  activeMentionToken,
  buildMentionSections,
  type CanvasListing,
  type DirListing,
  isMentionTrigger,
  MAX_FOLDER_RESULTS,
  type MentionMatch,
  type MentionMenuInput,
  type MentionPanel,
  mentionPanelHeader,
  type NoteMatch,
  relativeDir,
  spliceMentionToken
} from './mention-menu-model'

describe('activeMentionToken', () => {
  it('opens on a bare @ at the start', () => {
    expect(activeMentionToken('@', 1)).toEqual({ at: 0, end: 1, query: '' })
  })

  it('opens on a leading @word with the caret at the end', () => {
    expect(activeMentionToken('@auth', 5)).toEqual({ at: 0, end: 5, query: 'auth' })
  })

  it('opens mid-text when @ is preceded by whitespace', () => {
    expect(activeMentionToken('look at @auth', 13)).toEqual({ at: 8, end: 13, query: 'auth' })
  })

  it('does NOT open when @ is preceded by a word char (email@host)', () => {
    expect(activeMentionToken('email@host', 10)).toBeNull()
  })

  it('does NOT open when there is no @', () => {
    expect(activeMentionToken('no mention here', 15)).toBeNull()
  })

  it('does NOT open on an empty input', () => {
    expect(activeMentionToken('', 0)).toBeNull()
  })

  it('closes the token at the first whitespace after @', () => {
    // caret right after `auth` (before the space) → still open
    expect(activeMentionToken('@auth foo', 5)).toEqual({ at: 0, end: 5, query: 'auth' })
    // caret after the space → closed
    expect(activeMentionToken('@auth foo', 6)).toBeNull()
    // caret at end of text → closed
    expect(activeMentionToken('@auth foo', 9)).toBeNull()
  })

  it('resolves to the nearest valid @ token when several exist', () => {
    expect(activeMentionToken('@a @b', 5)).toEqual({ at: 3, end: 5, query: 'b' })
    expect(activeMentionToken('@a @b', 2)).toEqual({ at: 0, end: 2, query: 'a' })
  })

  it('treats a second @ as a token boundary, not part of the query', () => {
    // @a@b with caret at end: the second @ is invalid (prev='a'), and the
    // first @'s word ends at the second @, so the caret is outside it → null.
    expect(activeMentionToken('@a@b', 4)).toBeNull()
  })

  it('uses the full @word as the query when the caret is mid-word', () => {
    // `@au|th` → the word is `auth`; splice will replace the whole word.
    expect(activeMentionToken('@auth', 3)).toEqual({ at: 0, end: 5, query: 'auth' })
  })

  it('rejects an out-of-range caret', () => {
    expect(activeMentionToken('@auth', -1)).toBeNull()
    expect(activeMentionToken('@auth', 99)).toBeNull()
  })

  it('opens when @ is glued to a pill', () => {
    const skill = skillToken('design', SKILL_PAD_CHAR)
    const skillValue = `${skill}@auth`
    expect(activeMentionToken(skillValue, skillValue.length)).toEqual({
      at: skill.length,
      end: skillValue.length,
      query: 'auth'
    })
    const command = commandToken('compact')
    const commandValue = `${command}@auth`
    expect(activeMentionToken(commandValue, commandValue.length)).toEqual({
      at: command.length,
      end: commandValue.length,
      query: 'auth'
    })
    const file = fileToken('a.ts', '/work/a.ts')
    const fileValue = `${file}@b`
    expect(activeMentionToken(fileValue, fileValue.length)).toEqual({
      at: file.length,
      end: fileValue.length,
      query: 'b'
    })
  })
})

describe('isMentionTrigger', () => {
  it('mirrors activeMentionToken presence', () => {
    expect(isMentionTrigger('@auth', 5)).toBe(true)
    expect(isMentionTrigger('email@host', 10)).toBe(false)
    expect(isMentionTrigger('', 0)).toBe(false)
  })
})

describe('spliceMentionToken', () => {
  it('removes the @token from a leading mention', () => {
    const token = activeMentionToken('@auth', 5)!
    expect(spliceMentionToken('@auth', token)).toBe('')
  })

  it('removes only the @token, preserving surrounding text', () => {
    // caret 13 = right after `@auth`, before the trailing space.
    const token = activeMentionToken('look at @auth now', 13)!
    expect(spliceMentionToken('look at @auth now', token)).toBe('look at  now')
  })

  it('removes the nearest token when several exist', () => {
    const token = activeMentionToken('@a @b', 5)!
    expect(spliceMentionToken('@a @b', token)).toBe('@a ')
  })

  it('removes the whole @word when the caret was mid-word', () => {
    const token = activeMentionToken('@auth', 3)!
    expect(spliceMentionToken('@auth', token)).toBe('')
  })
})

const ROOT = '/root/termul'

const match = (relPath: string, ignored = false): MentionMatch => ({
  relPath,
  absPath: `${ROOT}/${relPath}`,
  name: relPath.split('/').pop() ?? relPath,
  ignored
})

const dirMatch = (relPath: string, ignored = false): MentionMatch => ({
  relPath,
  absPath: `${ROOT}/${relPath}/`,
  name: relPath.split('/').pop() ?? relPath,
  ignored,
  kind: 'dir'
})

const ROOT_PANEL: MentionPanel = { kind: 'root' }
const explorer = (dir: string): MentionPanel => ({ kind: 'explorer', dir })

function sections(input: Partial<MentionMenuInput>) {
  return buildMentionSections({
    panel: ROOT_PANEL,
    root: ROOT,
    filter: '',
    matches: [],
    recents: [],
    conversations: [],
    ...input
  })
}

const conversation = (sessionId: string, title: string, agentName: string | null = 'Claude') => ({
  sessionId,
  title,
  agentName,
  lastActivityAt: 0,
  running: false
})

function shown(input: Partial<MentionMenuInput>) {
  return sections(input).map((s) => ({
    id: s.id,
    heading: s.heading,
    notice: s.notice,
    rows: s.items.map((i) => `${i.row.kind}:${i.label}`)
  }))
}

describe('buildMentionSections: root panel', () => {
  it('shows the Conversations and Explorer categories on a bare @, even with recents', () => {
    const [section] = sections({
      recents: [match('README.md')],
      conversations: [conversation('a', 'One'), conversation('b', 'Two')]
    })
    expect(section.items).toEqual([
      {
        key: 'category:conversations',
        label: 'Conversations',
        description: '2 in this project',
        ignored: false,
        row: { kind: 'category', target: 'conversations' }
      },
      {
        key: 'category:explorer',
        label: 'Explorer',
        description: 'Files and folders in termul/',
        ignored: false,
        row: { kind: 'category', target: 'explorer' }
      }
    ])
  })

  it('lists Files then Folders for a query, folder rows drilling', () => {
    expect(
      shown({ filter: 'comp', matches: [dirMatch('src/components'), match('src/comp.ts')] })
    ).toEqual([
      { id: 'files', heading: 'Files', notice: undefined, rows: ['file:comp.ts'] },
      { id: 'folders', heading: 'Folders', notice: undefined, rows: ['dir:components'] }
    ])
  })

  it('lists matching conversations (at most 5) above Files and Folders for a query', () => {
    const conversations = Array.from({ length: 7 }, (_, i) => conversation(`c${i}`, `comp ${i}`))
    expect(
      shown({
        filter: 'comp',
        conversations: [conversation('x', 'unrelated'), ...conversations],
        matches: [match('src/comp.ts')]
      })
    ).toEqual([
      {
        id: 'conversations',
        heading: 'Conversations',
        notice: undefined,
        rows: [0, 1, 2, 3, 4].map((i) => `conversation:comp ${i}`)
      },
      { id: 'files', heading: 'Files', notice: undefined, rows: ['file:comp.ts'] }
    ])
  })

  it('returns no sections when a query matches nothing', () => {
    expect(sections({ filter: 'zzz', recents: [match('a.ts')] })).toEqual([])
  })

  it('dedupes matches by absolute path and keeps a same-named folder and file apart', () => {
    expect(
      shown({
        filter: 'search',
        matches: [match('src/search'), match('src/search'), dirMatch('src/search')]
      }).flatMap((s) => s.rows)
    ).toEqual(['file:search', 'dir:search'])
  })

  it('caps the Folders section at MAX_FOLDER_RESULTS', () => {
    const matches = Array.from({ length: MAX_FOLDER_RESULTS + 10 }, (_, i) => dirMatch(`d/f${i}`))
    expect(sections({ filter: 'f', matches })[0].items).toHaveLength(MAX_FOLDER_RESULTS)
  })

  it('carries the relative path and ignored flag on search rows', () => {
    const item = sections({
      filter: 'index',
      matches: [match('node_modules/pkg/index.js', true)]
    })[0].items[0]
    expect(item).toMatchObject({
      key: `${ROOT}/node_modules/pkg/index.js`,
      label: 'index.js',
      description: 'node_modules/pkg/index.js',
      ignored: true
    })
  })
})

describe('buildMentionSections: explorer panel', () => {
  const listing = (entries: MentionMatch[]): DirListing => ({ status: 'ready', entries })

  it('puts Recent above the root listing, folders drilling and ignored rows dimmed', () => {
    const result = sections({
      panel: explorer(ROOT),
      recents: [match('AGENTS.md')],
      listing: listing([dirMatch('src'), dirMatch('node_modules', true), match('README.md')])
    })
    expect(result.map((s) => [s.id, s.heading])).toEqual([
      ['recents', 'Recent'],
      ['listing', 'termul/']
    ])
    expect(result[1].items.map((i) => [i.row.kind, i.label, i.ignored])).toEqual([
      ['dir', 'src', false],
      ['dir', 'node_modules', true],
      ['file', 'README.md', false]
    ])
  })

  it('offers "Use this folder" only below the root', () => {
    expect(shown({ panel: explorer(ROOT), listing: listing([]) })[0].rows).not.toContain(
      'use-folder:Use this folder'
    )
    const [useFolder] = sections({
      panel: explorer(`${ROOT}/src/renderer`),
      listing: listing([match('src/renderer/App.tsx')])
    })
    expect(useFolder.items).toEqual([
      {
        key: `use:${ROOT}/src/renderer/`,
        label: 'Use this folder',
        description: 'src/renderer/',
        ignored: false,
        row: {
          kind: 'use-folder',
          match: {
            relPath: 'src/renderer',
            absPath: `${ROOT}/src/renderer/`,
            name: 'renderer',
            ignored: false,
            kind: 'dir'
          }
        }
      }
    ])
  })

  it('shows a notice while loading, on failure, and for an empty folder', () => {
    const notice = (l: DirListing) =>
      shown({ panel: explorer(`${ROOT}/src`), listing: l }).find((s) => s.id === 'listing')?.notice
    expect(notice({ status: 'loading' })).toBe('Loading…')
    expect(notice({ status: 'error' })).toBe("Couldn't list this folder")
    expect(notice(listing([]))).toBe('This folder is empty')
    expect(notice(listing([match('src/a.ts')]))).toBeUndefined()
  })

  it('lists the first 200 entries and says how many more a search would find', () => {
    const entries = Array.from({ length: 250 }, (_, i) => match(`f${i}.ts`))
    const result = shown({ panel: explorer(ROOT), listing: listing(entries) })
    expect(result.map((s) => [s.id, s.rows.length, s.notice])).toEqual([
      ['listing', 200, undefined],
      ['listing-hidden', 0, '50 more not shown. Type a name to search.']
    ])
    expect(result[0].rows.at(-1)).toBe('file:f199.ts')
    expect(
      shown({ panel: explorer(ROOT), listing: listing(entries.slice(0, 200)) }).map((s) => s.id)
    ).toEqual(['listing'])
  })

  it('searches globally when a query is typed in the explorer', () => {
    expect(
      shown({ panel: explorer(`${ROOT}/src`), filter: 'a', matches: [match('lib/a.ts')] })
    ).toEqual([{ id: 'files', heading: 'Files', notice: undefined, rows: ['file:a.ts'] }])
  })
})

describe('buildMentionSections: conversations panel', () => {
  const conversations = [
    conversation('a', 'Fix web reconnect'),
    conversation('b', 'GPUIX parity', 'Gemini'),
    conversation('c', 'Status pill tabs', null)
  ]

  it('lists every conversation with no query and never searches files', () => {
    expect(
      shown({ panel: { kind: 'conversations' }, conversations, matches: [match('a.ts')] })
    ).toEqual([
      {
        id: 'conversations',
        heading: undefined,
        notice: undefined,
        rows: [
          'conversation:Fix web reconnect',
          'conversation:GPUIX parity',
          'conversation:Status pill tabs'
        ]
      }
    ])
  })

  it('filters by title or agent name', () => {
    const rows = (filter: string) =>
      shown({ panel: { kind: 'conversations' }, conversations, filter }).flatMap((s) => s.rows)
    expect(rows('pill')).toEqual(['conversation:Status pill tabs'])
    expect(rows('gemini')).toEqual(['conversation:GPUIX parity'])
    expect(rows('zzz')).toEqual([])
  })
})

describe('mentionPanelHeader / relativeDir', () => {
  it('has no header at the root and a crumb below the explorer root', () => {
    expect(mentionPanelHeader(ROOT_PANEL, ROOT)).toBeNull()
    expect(mentionPanelHeader({ kind: 'conversations' }, ROOT)).toEqual({
      title: 'Conversations',
      crumb: ''
    })
    expect(mentionPanelHeader(explorer(ROOT), ROOT)).toEqual({ title: 'Explorer', crumb: '' })
    expect(mentionPanelHeader(explorer(`${ROOT}/src/lib`), ROOT)).toEqual({
      title: 'Explorer',
      crumb: 'src/lib/'
    })
  })

  it('does not treat a sibling with a shared prefix as inside the root', () => {
    expect(relativeDir(ROOT, `${ROOT}-other/src`)).toBe('')
  })
})

describe('canvas mentions', () => {
  const canvasInput = (over: Partial<MentionMenuInput>): MentionMenuInput => ({
    panel: { kind: 'root' },
    root: '/w/app',
    filter: '',
    matches: [],
    recents: [],
    conversations: [],
    ...over
  })
  const ready: CanvasListing = {
    status: 'ready',
    pageName: 'ds4a',
    selection: { ref: { label: 'Card +1', ids: ['12', '13'] }, detail: '2 selected layers' },
    layers: [
      { id: '1', name: 'ds4a / Foundation', detail: 'FRAME · 265×700' },
      { id: '2', name: 'ds4a / Components', detail: 'SECTION · 80×400' }
    ]
  }

  it('lists the Canvas category only while the canvas is open', () => {
    const keys = (available: boolean): string[] =>
      buildMentionSections(canvasInput({ canvasAvailable: available }))[0].items.map((i) => i.key)
    expect(keys(false)).toEqual(['category:conversations', 'category:explorer'])
    expect(keys(true)).toEqual(['category:conversations', 'category:explorer', 'category:canvas'])
  })

  it('shows the selection first, then the page layers under the page name', () => {
    const sections = buildMentionSections(canvasInput({ panel: { kind: 'canvas' }, canvas: ready }))
    expect(sections.map((s) => [s.heading, s.items.map((i) => i.label)])).toEqual([
      ['Selection', ['Card +1']],
      ['ds4a', ['ds4a / Foundation', 'ds4a / Components']]
    ])
    expect(sections[1].items[0].row).toEqual({
      kind: 'canvas-layer',
      ref: { label: 'ds4a / Foundation', ids: ['1'] },
      selection: false
    })
    expect(mentionPanelHeader({ kind: 'canvas' }, '/w/app')).toEqual({ title: 'Canvas', crumb: '' })
  })

  it('filters layers by name and keeps the selection for "sel"', () => {
    const labels = (filter: string): string[] =>
      buildMentionSections(
        canvasInput({ panel: { kind: 'canvas' }, canvas: ready, filter })
      ).flatMap((s) => s.items.map((i) => i.label))
    expect(labels('compo')).toEqual(['ds4a / Components'])
    expect(labels('sel')).toEqual(['Card +1'])
    expect(labels('zzz')).toEqual([])
  })

  it('shows loading and error notices while the canvas is read', () => {
    const notice = (canvas: CanvasListing | undefined): string | undefined =>
      buildMentionSections(canvasInput({ panel: { kind: 'canvas' }, canvas }))[0]?.notice
    expect(notice(undefined)).toBe('Loading…')
    expect(notice({ status: 'error' })).toBe("Couldn't read the canvas")
  })
})

describe('note mentions', () => {
  const note = (noteId: string, title: string, text = title): NoteMatch => ({
    noteId,
    title,
    kindLabel: 'Excerpt',
    author: 'Claude',
    createdAt: 0,
    color: 'amber',
    text
  })
  const notes = [
    note('n1', 'Retry backs off', 'retry backs off\ncap at 30s'),
    note('n2', 'Ship list')
  ]
  const input = (over: Partial<MentionMenuInput>): MentionMenuInput => ({
    panel: { kind: 'root' },
    root: '/w/app',
    filter: '',
    matches: [],
    recents: [],
    conversations: [],
    ...over
  })

  it('lists the Notes category after Conversations only when the chat has notes', () => {
    const keys = (list: NoteMatch[]): string[] =>
      buildMentionSections(input({ notes: list }))[0].items.map((i) => i.key)
    expect(keys([])).toEqual(['category:conversations', 'category:explorer'])
    expect(keys(notes)).toEqual(['category:conversations', 'category:notes', 'category:explorer'])
    expect(buildMentionSections(input({ notes }))[0].items[1].description).toBe('2 in this chat')
  })

  it('filters the Notes panel by title and text, and finds notes from the root search', () => {
    const labels = (over: Partial<MentionMenuInput>) =>
      buildMentionSections(input({ notes, ...over })).map((s) => [
        s.heading,
        s.items.map((i) => i.label)
      ])
    expect(labels({ panel: { kind: 'notes' } })).toEqual([
      [undefined, ['Retry backs off', 'Ship list']]
    ])
    expect(labels({ panel: { kind: 'notes' }, filter: '30s' })).toEqual([
      [undefined, ['Retry backs off']]
    ])
    expect(labels({ filter: 'ship' })).toEqual([['Notes', ['Ship list']]])
    expect(mentionPanelHeader({ kind: 'notes' }, '/w/app', 3)).toEqual({
      title: 'Notes',
      crumb: '· 3 notes'
    })
    expect(mentionPanelHeader({ kind: 'notes' }, '/w/app', 1)).toEqual({
      title: 'Notes',
      crumb: '· 1 note'
    })
  })
})

describe('fuzzy mention matching', () => {
  const rows = (input: Partial<MentionMenuInput>) =>
    shown(input).map((s) => [s.id, s.rows] as const)

  it('finds a chat by a fuzzy title, from the root and in the Conversations panel', () => {
    const conversations = [
      conversation('a', 'Fix sidebar'),
      conversation('b', 'Fuzzy slash command search')
    ]
    expect(rows({ filter: 'fuzzyslash', conversations })).toEqual([
      ['conversations', ['conversation:Fuzzy slash command search']]
    ])
    expect(rows({ panel: { kind: 'conversations' }, filter: 'fuzzyslash', conversations })).toEqual(
      [['conversations', ['conversation:Fuzzy slash command search']]]
    )
  })

  it('ranks a title hit above an agent-name-only hit', () => {
    const conversations = [
      conversation('a', 'Unrelated', 'Claude'),
      conversation('b', 'Claude mention fix', 'Gemini')
    ]
    expect(rows({ panel: { kind: 'conversations' }, filter: 'claude', conversations })).toEqual([
      ['conversations', ['conversation:Claude mention fix', 'conversation:Unrelated']]
    ])
  })

  it('keeps the best five chats at the root, not the first five', () => {
    const agentOnly = Array.from({ length: 6 }, (_, i) =>
      conversation(`d${i}`, `Chat ${i}`, 'comp')
    )
    const [section] = sections({
      filter: 'comp',
      conversations: [...agentOnly, conversation('t', 'Compare runs', null)]
    })
    expect(section.items.map((i) => i.label)).toEqual([
      'Compare runs',
      'Chat 0',
      'Chat 1',
      'Chat 2',
      'Chat 3'
    ])
  })

  it('orders the root sections by their best row so a strong file name leads', () => {
    expect(
      rows({
        filter: 'usechat',
        conversations: [conversation('a', 'Pause the chat')],
        matches: [match('src/use-chat.ts')]
      })
    ).toEqual([
      ['files', ['file:use-chat.ts']],
      ['conversations', ['conversation:Pause the chat']]
    ])
  })

  it('leaves the lists in their own order with no filter', () => {
    const conversations = [conversation('a', 'Zeta'), conversation('b', 'Alpha')]
    expect(rows({ panel: { kind: 'conversations' }, conversations })).toEqual([
      ['conversations', ['conversation:Zeta', 'conversation:Alpha']]
    ])
  })
})
