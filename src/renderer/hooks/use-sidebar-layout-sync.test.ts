import { beforeEach, describe, expect, it } from 'vitest'
import { useProjectStore } from '@/stores/project-store'
import type { Project } from '@/types/project'
import { applyArrangementToProjectStore, readProjectStoreView } from './use-sidebar-layout-sync'

const project = (id: string, extra: Partial<Project> = {}): Project => ({
  id,
  name: id.toUpperCase(),
  color: 'blue',
  ...extra
})

describe('the project store as the sidebar layout sync sees it', () => {
  beforeEach(() => {
    useProjectStore.setState({ projects: [], groups: [], activeProjectId: '', isLoaded: false })
  })

  it('has no view before the first project list', () => {
    expect(readProjectStoreView()).toBeNull()
  })

  it('reads the groups and the order, archived projects included', () => {
    useProjectStore.setState({
      isLoaded: true,
      projects: [project('a'), project('b', { isArchived: true }), project('c')],
      groups: [
        { id: 'g', name: 'Work', projectIds: ['c', 'gone'], isCollapsed: false, color: 'red' }
      ]
    })
    expect(readProjectStoreView()).toEqual({
      projectIds: ['a', 'b', 'c'],
      arrangement: {
        groups: [{ id: 'g', name: 'Work', color: 'red', collapsed: false, projectIds: ['c'] }],
        ungrouped: ['a', 'b']
      }
    })
  })

  it('applies an arrangement: groups replaced, projects reordered, unknown ones kept after', () => {
    const projects = [project('a'), project('b'), project('c'), project('d')]
    useProjectStore.setState({
      isLoaded: true,
      activeProjectId: 'b',
      projects,
      groups: [{ id: 'old', name: 'Old', projectIds: ['a'] }]
    })
    applyArrangementToProjectStore({
      groups: [{ id: 'g', name: 'Work', collapsed: true, projectIds: ['a'] }],
      ungrouped: ['c', 'b', 'missing']
    })
    const state = useProjectStore.getState()
    expect(state.groups).toEqual([{ id: 'g', name: 'Work', projectIds: ['a'], isCollapsed: true }])
    expect(state.projects.map((p) => p.id)).toEqual(['c', 'b', 'a', 'd'])
    expect(state.projects[1]).toBe(projects[1])
    expect(state.activeProjectId).toBe('b')
    expect(readProjectStoreView()?.arrangement).toEqual({
      groups: [{ id: 'g', name: 'Work', collapsed: true, projectIds: ['a'] }],
      ungrouped: ['c', 'b', 'd']
    })
  })
})
