import { beforeEach, describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { mockSessionIndexEntry } from '@/lib/test-utils/acp'
import type { Project, ProjectGroup } from '@/types/project'
import { railFilterHits, useRailFilterStore } from './rail-filter'

const project = (id: string, name: string): Project =>
  ({ id, name, color: 'blue', path: `/${id}` }) as Project
const chat = (id: string, projectId: string, title: string, lastActivityAt: number) =>
  mockSessionIndexEntry({
    id,
    title,
    cwd: `/${projectId}`,
    projectId,
    status: 'active',
    lastActivityAt
  })

const projects = [project('a', 'Alpha'), project('b', 'Beta'), project('c', 'Gamma')]
const groups = [{ id: 'g', name: 'Work', projectIds: ['c'] } as ProjectGroup]
const index = [
  chat('a1', 'a', 'Fix the Rail drag', 3),
  chat('a2', 'a', 'Release notes', 2),
  chat('b1', 'b', 'Rail spec', 1)
]

describe('rail filter', () => {
  beforeEach(() => useRailFilterStore.setState({ open: false, query: '' }))

  it('keeps nothing while the query is blank', () => {
    expect(railFilterHits('  ', projects, groups, index, {}, null)).toBeNull()
  })

  it('keeps a project by its name or group, and the others for their matching chats', () => {
    const hits = railFilterHits('rail', projects, groups, index, {}, null)
    expect(Object.fromEntries(hits ?? [])).toEqual({
      a: { all: false, chatIds: ['a1'], folderIds: [] },
      b: { all: false, chatIds: ['b1'], folderIds: [] }
    })
    expect(
      Object.fromEntries(railFilterHits('WORK', projects, groups, index, {}, null) ?? [])
    ).toEqual({
      c: { all: true, chatIds: [], folderIds: [] }
    })
    expect(railFilterHits('alp', projects, groups, index, {}, null)?.get('a')).toEqual({
      all: true,
      chatIds: [],
      folderIds: []
    })
  })

  it('matches a chat by its folder, and leaves archived chats out', () => {
    let layout = emptySidebarLayout()
    layout = applySidebarOp(layout, {
      op: 'addFolder',
      id: 'f',
      projectId: 'a',
      name: 'Docs',
      before: null,
      after: null
    })
    layout = applySidebarOp(layout, { op: 'fileChat', id: 'a2', folderId: 'f' })
    expect(railFilterHits('docs', projects, groups, index, {}, layout)?.get('a')).toEqual({
      all: false,
      chatIds: ['a2'],
      folderIds: ['f']
    })
    layout = applySidebarOp(layout, { op: 'setArchived', id: 'a2', archived: true, at: 5 })
    // The archived chat leaves; the folder still matches by its own name.
    expect(railFilterHits('docs', projects, groups, index, {}, layout)?.get('a')).toEqual({
      all: false,
      chatIds: [],
      folderIds: ['f']
    })
    expect(railFilterHits('release', projects, groups, index, {}, layout)?.size).toBe(0)
  })

  it('keeps a project for an empty folder whose name matches', () => {
    const layout = applySidebarOp(emptySidebarLayout(), {
      op: 'addFolder',
      id: 'specs',
      projectId: 'a',
      name: 'Specs',
      before: null,
      after: null
    })
    expect(
      Object.fromEntries(railFilterHits('specs', projects, groups, index, {}, layout) ?? [])
    ).toEqual({
      a: { all: false, chatIds: [], folderIds: ['specs'] }
    })
  })

  it('toggles open with an empty query and closes clearing it', () => {
    useRailFilterStore.getState().toggle()
    useRailFilterStore.getState().setQuery('x')
    expect(useRailFilterStore.getState()).toMatchObject({ open: true, query: 'x' })
    useRailFilterStore.getState().close()
    expect(useRailFilterStore.getState()).toMatchObject({ open: false, query: '' })
  })
})
