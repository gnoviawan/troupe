import { describe, expect, it } from 'vitest'
import {
  fromPersistedSessionSummary,
  olderChats,
  quickSessions,
  type SessionIndexEntry
} from '@/lib/acp-history-persistence'
import { mergeSessionIndexEntries } from './helpers'
import { persistSession } from './shared-state'
import type { AcpSession } from './types'

const NOW = 1_700_000_000_000

/** A crew member's home chat as the host lists it: `crew`, and no project. */
function listed(kind: 'crew' | 'quick' = 'crew'): SessionIndexEntry {
  return fromPersistedSessionSummary({
    storageKey: 'opaque',
    sessionId: 's-ada',
    stableAgentNamespace: 'config:claude',
    cwd: '/state/crew/members/ada',
    title: 'Ada',
    createdAt: NOW,
    lastActivityAt: NOW,
    status: 'active',
    messageCount: 2,
    toolCount: 0,
    lastSeq: 4,
    resumeEligible: true,
    kind,
    ...(kind === 'quick' ? { projectId: '__unassigned__' } : {})
  })
}

const ids = (entries: SessionIndexEntry[]): string[] => entries.map((entry) => entry.id)

/** The index after the open chat's next local save. The host opens it as a quick chat. */
function savedWhileOpen(
  sessionIndex: SessionIndexEntry[],
  opened: Pick<AcpSession, 'crew'> = {}
): SessionIndexEntry[] {
  const session = {
    id: 's-ada',
    agentId: 'a1',
    title: 'Ada',
    cwd: '/state/crew/members/ada',
    projectId: '__unassigned__',
    createdAt: NOW,
    status: 'active',
    kind: 'quick',
    ...opened
  } as unknown as AcpSession
  let written: SessionIndexEntry[] = []
  persistSession(
    {
      sessions: { 's-ada': session },
      messages: {
        's-ada': [{ id: 'm1', role: 'user', blocks: [], streaming: false, timestamp: NOW + 10 }]
      },
      toolCalls: {},
      sessionIndex,
      configToLiveAgent: {}
    },
    's-ada',
    (entries) => {
      written = entries
    }
  )
  return written
}

describe('a crew member chat in the chat lists', () => {
  it('is neither a quick chat nor an older chat', () => {
    expect(listed().kind).toBe('crew')
    expect(quickSessions([listed()])).toEqual([])
    expect(olderChats([listed()])).toEqual([])
  })

  it('stays out of both lists while it is open and used here', () => {
    const saved = savedWhileOpen([listed()])
    expect(ids(saved)).toEqual(['s-ada'])
    expect(quickSessions(saved)).toEqual([])
    expect(olderChats(saved)).toEqual([])
    const refetched = mergeSessionIndexEntries(saved, [listed()], new Set(['s-ada']))
    expect(ids(refetched)).toEqual(['s-ada'])
    expect(quickSessions(refetched)).toEqual([])
    expect(olderChats(refetched)).toEqual([])
  })

  it('stays out of both lists when it is used before the first list arrives', () => {
    const saved = savedWhileOpen([], { crew: true })
    expect(ids(saved)).toEqual(['s-ada'])
    expect(quickSessions(saved)).toEqual([])
    expect(olderChats(saved)).toEqual([])
    expect(ids(quickSessions(savedWhileOpen([])))).toEqual(['s-ada'])
  })

  it('is a quick chat again when the member is let go while it is open', () => {
    const saved = savedWhileOpen([listed('quick')], { crew: true })
    expect(ids(quickSessions(saved))).toEqual(['s-ada'])
  })

  it('becomes a quick chat once the host lists it as one', () => {
    const saved = savedWhileOpen([listed()])
    const refetched = mergeSessionIndexEntries(saved, [listed('quick')], new Set(['s-ada']))
    expect(ids(quickSessions(refetched))).toEqual(['s-ada'])
  })
})
