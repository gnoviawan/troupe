import { describe, expect, it } from 'vitest'
import { searchSettings } from '@/lib/settings-search'
import { appPrefCategories, appPrefSearchIndex } from './categories'

const APP_PREF_SEARCH_INDEX = appPrefSearchIndex()

describe('appPrefCategories', () => {
  it('lists the Settings pages in rail order', () => {
    expect(appPrefCategories().map((category) => category.id)).toEqual([
      'preferences',
      'terminal',
      'terminal-profiles',
      'provider',
      'ai-agents',
      'subagents',
      'skills',
      'mcp-servers',
      'browser',
      'comu',
      'remote-access',
      'privacy',
      'troupe-mcp',
      'shortcuts',
      'experimental',
      'about'
    ])
  })

  it('points every search entry at a page that exists', () => {
    const ids = new Set(appPrefCategories().map((category) => category.id))
    for (const entry of APP_PREF_SEARCH_INDEX) {
      expect(ids.has(entry.categoryId)).toBe(true)
    }
  })
})

// L-28: the screen reader switch is reachable from the settings search box.
describe('APP_PREF_SEARCH_INDEX screen reader mode (L-28)', () => {
  it.each([
    'screen reader',
    'talkback',
    'voiceover',
    'a11y',
    'accessibility'
  ])('ranks "Screen reader mode" first on the Terminal page for "%s"', (query) => {
    const results = searchSettings(query, APP_PREF_SEARCH_INDEX)

    expect(results[0]).toEqual(
      expect.objectContaining({ categoryId: 'terminal', label: 'Screen reader mode' })
    )
  })

  it.each(['ACP v2', 'acp v2 (preview)', 'v2'])('finds the agents with "%s"', (query) => {
    expect(searchSettings(query, APP_PREF_SEARCH_INDEX)[0]).toEqual(
      expect.objectContaining({ categoryId: 'ai-agents', label: 'Available agents' })
    )
  })

  it('has exactly one Screen reader mode entry, on the Terminal page', () => {
    const entries = APP_PREF_SEARCH_INDEX.filter((entry) => entry.label === 'Screen reader mode')

    expect(entries).toHaveLength(1)
    expect(entries[0]?.categoryId).toBe('terminal')
    expect(entries[0]?.description).toBe('Make terminal output readable by screen readers.')
    expect(entries[0]?.keywords).toEqual(
      expect.arrayContaining(['accessibility', 'a11y', 'talkback', 'voiceover', 'nvda'])
    )
  })
})

describe('APP_PREF_SEARCH_INDEX sub-agent profiles', () => {
  it.each([
    ['sub-agent profile', 'Sub-agent profiles'],
    ['thinking', 'Sub-agent profiles'],
    ['effort', 'Sub-agent profiles'],
    ['bypass', 'Sub-agent approvals'],
    ['approvals', 'Sub-agent approvals']
  ])('finds "%s" on the Sub-agents page as %s', (query, label) => {
    const results = searchSettings(query, APP_PREF_SEARCH_INDEX)

    expect(results[0]).toEqual(
      expect.objectContaining({
        categoryId: 'subagents',
        label,
        anchorId: 'setting-subagent-profiles'
      })
    )
  })
})

// #2840: Troupe Connect, tunnel and pairing rows all live on Remote access now.
describe('APP_PREF_SEARCH_INDEX remote access', () => {
  const remoteEntries = APP_PREF_SEARCH_INDEX.filter((e) => e.categoryId === 'remote-access')

  it('has a Remote access page in the App group, in the spec words', () => {
    const page = appPrefCategories().find((c) => c.id === 'remote-access')
    expect(page).toEqual(
      expect.objectContaining({
        group: 'App',
        label: 'Remote access',
        description:
          'Open this computer from your phone or another computer, and choose what those devices can do.'
      })
    )
    expect(appPrefCategories().some((c) => c.id === 'troupe-connect')).toBe(false)
  })

  it('has an entry for every row, each on a remote-access anchor', () => {
    expect(remoteEntries.map((e) => e.anchorId)).toEqual([
      'remote-access-status',
      'remote-access-account',
      'remote-access-name',
      'remote-access-reachable',
      'remote-access-device-writes',
      'remote-access-devices',
      'remote-access-device-approval',
      'remote-access-devices',
      'remote-access-computers',
      'remote-access-e2ee-only',
      'remote-access-web-address',
      'remote-access-lan',
      'remote-access-server-url',
      'remote-access-token-sign-in',
      'remote-access-workspace-folder'
    ])
  })

  it.each([
    ['troupe connect', 'remote-access'],
    ['include this computer', 'remote-access'],
    ['allow full control', 'remote-access'],
    ['paired devices', 'remote-access'],
    ['pair a device', 'remote-access'],
    ['tunnel address', 'remote-access'],
    ['end-to-end encrypted relay only', 'remote-access'],
    ['rename', 'remote-access']
  ])('old or new words "%s" land on %s', (query, page) => {
    const results = searchSettings(query, APP_PREF_SEARCH_INDEX)
    expect(results[0]?.categoryId).toBe(page)
  })

  it('no About entry still points at a row that moved', () => {
    const about = APP_PREF_SEARCH_INDEX.filter((e) => e.categoryId === 'about').map((e) => e.label)
    expect(about).not.toContain('Paired devices')
    expect(about).not.toContain('Tunnel address')
    expect(about).not.toContain('Connect another device')
  })
})
