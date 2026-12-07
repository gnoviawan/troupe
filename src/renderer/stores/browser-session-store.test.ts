import { beforeEach, describe, expect, it } from 'vitest'
import { useBrowserSessionStore } from './browser-session-store'

const TAB = 'tab-0b7c2d1e-5f60-4a1b-9c2d-3e4f5a6b7c8d'

describe('browser-session-store', () => {
  beforeEach(() => {
    useBrowserSessionStore.setState({ tabs: new Map() })
  })

  it('creates a tab with default values', () => {
    const tab = useBrowserSessionStore.getState().createTab(TAB, 'https://example.com')
    expect(tab).toEqual({
      id: TAB,
      url: 'https://example.com',
      title: '',
      loading: true,
      canGoBack: false,
      canGoForward: false,
      zoomFactor: 1,
      viewportPreset: 'desktop',
      viewportOrientation: 'portrait',
      annotateMode: false,
      annotateTool: 'comment',
      rulerAxis: 'vertical',
      animationsPaused: false,
      pinsHidden: false,
      pendingAnnotations: [],
      rulerGuides: [],
      loadError: null
    })
  })

  it('updates rulerAxis independently per tab', () => {
    const store = useBrowserSessionStore.getState()
    store.createTab(TAB, 'https://example.com')
    expect(store.getTab(TAB)?.rulerAxis).toBe('vertical')
    store.setRulerAxis(TAB, 'horizontal')
    expect(useBrowserSessionStore.getState().getTab(TAB)?.rulerAxis).toBe('horizontal')
  })

  it('mirrors the host registry view of a tab it knows', () => {
    const store = useBrowserSessionStore.getState()
    store.createTab(TAB, 'https://example.com')
    store.applyView({
      tabId: TAB,
      url: 'https://example.com/clicked',
      title: 'Clicked',
      loading: false,
      agentControlled: true,
      epoch: 2
    })
    expect(useBrowserSessionStore.getState().getTab(TAB)).toMatchObject({
      url: 'https://example.com/clicked',
      title: 'Clicked',
      loading: false,
      agentControlled: true
    })
  })

  it('keeps ruler guides across same-document views and drops them on a new document', () => {
    const store = useBrowserSessionStore.getState()
    store.createTab(TAB, 'https://example.com/a')
    const view = (url: string, epoch: number) =>
      useBrowserSessionStore.getState().applyView({
        tabId: TAB,
        url,
        title: '',
        loading: false,
        agentControlled: false,
        epoch
      })
    view('https://example.com/a', 1)
    store.setRulerGuides(TAB, [{ id: 'g1', axis: 'vertical', positionPx: 10, commented: false }])
    view('https://example.com/a#section', 1)
    expect(useBrowserSessionStore.getState().getTab(TAB)?.rulerGuides).toHaveLength(1)
    view('https://example.com/a', 2)
    expect(useBrowserSessionStore.getState().getTab(TAB)?.rulerGuides).toEqual([])
  })

  it('ignores a view of a tab this window does not show', () => {
    useBrowserSessionStore.getState().applyView({
      tabId: TAB,
      url: 'https://example.com',
      title: '',
      loading: false,
      agentControlled: false,
      epoch: 1
    })
    expect(useBrowserSessionStore.getState().tabs.size).toBe(0)
  })
})
