import { describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { JSDOM } from 'jsdom'
import { validatePort } from '../run'
import { isExcludedBugReportSubmit, normalizeRoute, snapshotUi } from '../snapshot'
import { convertTraceJsonl, formatAction, isKnownConsoleViolation } from '../states'
import { fingerprint, isUiState, type UiControl, type UiState } from '../ui-state'

const FIXTURES_DIR = path.join(import.meta.dir, 'fixtures')

function loadFixture(file: string, url: string): UiState {
  const html = readFileSync(path.join(FIXTURES_DIR, file), 'utf8')
  const dom = new JSDOM(html, { url })
  return snapshotUi(dom.window.document, dom.window)
}

function ctrl(role: string, name: string, overrides: Partial<UiControl['state']> = {}): UiControl {
  return {
    role,
    name,
    state: {
      selected: false,
      expanded: null,
      checked: null,
      disabled: false,
      ...overrides
    }
  }
}

describe('snapshotUi', () => {
  test('parses real saved React alpha-chat DOM into literal UiState and normalizes (active)', () => {
    const state = loadFixture('react-alpha-chat.dom', 'http://127.0.0.1:8196/#/c/chat-2647487-1')

    const expected: UiState = {
      client: 'react',
      route: '#/c/:chat',
      dialog: null,
      focus: null,
      controls: [
        ctrl('button', 'Add project or folder group', { expanded: false }),
        ctrl('button', 'Add to chat', { expanded: false }),
        ctrl('button', 'Changes'),
        ctrl('button', 'Close tab'),
        ctrl('button', 'Color themes'),
        ctrl('button', 'Connected'),
        ctrl('button', 'Connectors, 0 on', { expanded: false }),
        ctrl('button', 'Copy'),
        ctrl('button', 'Copy'),
        ctrl('button', 'Copy Code'),
        ctrl('button', 'Copy table'),
        ctrl('button', 'Download diagram'),
        ctrl('button', 'Download table'),
        ctrl('button', 'Edit'),
        ctrl('button', 'Expand or collapse projects', { selected: true }),
        ctrl('button', 'Explorer'),
        ctrl('button', 'GitHub'),
        ctrl('button', 'Hide chats in alpha', { expanded: true }),
        ctrl('button', 'How does the web client decide which routes rend…', { selected: true }),
        ctrl('button', 'More actions for How does the web client decide which routes rend…'),
        ctrl('button', 'More actions for alpha'),
        ctrl('button', 'More actions for beta'),
        ctrl('button', 'More actions for delta'),
        ctrl('button', 'More actions for gamma'),
        ctrl('button', 'New chat'),
        ctrl('button', 'New chat in alpha'),
        ctrl('button', 'New chat in beta'),
        ctrl('button', 'New chat in delta'),
        ctrl('button', 'New chat in gamma'),
        ctrl('button', 'New quick chat'),
        ctrl('button', 'New tab', { expanded: false }),
        ctrl('button', 'New terminal'),
        ctrl('button', 'Open automations'),
        ctrl('button', 'Open canvas'),
        ctrl('button', 'Open keyboard shortcuts menu', { expanded: false }),
        ctrl('button', 'Project: alpha', { selected: true }),
        ctrl('button', 'Project: beta'),
        ctrl('button', 'Project: delta'),
        ctrl('button', 'Project: gamma'),
        ctrl('button', 'Report a bug'),
        ctrl('button', 'Retry'),
        ctrl('button', 'Search'),
        ctrl('button', 'Send message', { disabled: true }),
        ctrl('button', 'Settings'),
        ctrl('button', 'Settings for alpha'),
        ctrl('button', 'Settings for beta'),
        ctrl('button', 'Settings for delta'),
        ctrl('button', 'Settings for gamma'),
        ctrl('button', 'Show server QR code', { expanded: false }),
        ctrl('button', 'Switch agent. Currently Chat Scenario Agent', {
          expanded: false,
          disabled: true
        }),
        ctrl('button', 'View fullscreen'),
        ctrl('button', 'View fullscreen'),
        ctrl('button', 'Worked for 1s', { expanded: false }),
        ctrl('link', 'createHashRouter'),
        ctrl('tab', 'How does the web client decide which routes rend…', { selected: true }),
        ctrl('textbox', 'Ask anything… (/ for commands, @ for files and chats)')
      ]
    }

    expect(state).toEqual(expected)
    expect(isUiState(state)).toBe(true)
  })

  test('parses real saved Rune alpha-chat mirror DOM into literal UiState', () => {
    const state = loadFixture(
      'rune-alpha-chat.dom',
      'http://127.0.0.1:8196/rune/#/c/chat-2647487-1'
    )

    const expected: UiState = {
      client: 'rune',
      route: '#/c/:chat',
      dialog: null,
      focus: null,
      controls: [
        ctrl('button', 'Add project or folder group', { expanded: false }),
        ctrl('button', 'Add to chat', { expanded: false }),
        ctrl('button', 'Agent and model. Currently Chat Scenario Agent', { expanded: false }),
        ctrl('button', 'Automations'),
        ctrl('button', 'Changes'),
        ctrl('button', 'Close tab'),
        ctrl('button', 'Color themes'),
        ctrl('button', 'Connectors, 0 on'),
        ctrl('button', 'Copy'),
        ctrl('button', 'Copy'),
        ctrl('button', 'Copy'),
        ctrl('button', 'Copy table'),
        ctrl('button', 'Download'),
        ctrl('button', 'Download table'),
        ctrl('button', 'Edit'),
        ctrl('button', 'Expand or collapse projects'),
        ctrl('button', 'Explorer'),
        ctrl('button', 'GitHub'),
        ctrl('button', 'Message'),
        ctrl('button', 'New chat'),
        ctrl('button', 'New chat'),
        ctrl('button', 'New chat in alpha'),
        ctrl('button', 'New quick chat'),
        ctrl('button', 'New tab', { expanded: false }),
        ctrl('button', 'New terminal'),
        ctrl('button', 'Open canvas'),
        ctrl('button', 'Open keyboard shortcuts menu'),
        ctrl('button', 'Project: beta'),
        ctrl('button', 'Project: delta'),
        ctrl('button', 'Project: gamma'),
        ctrl('button', 'Report a bug'),
        ctrl('button', 'Resume chat'),
        ctrl('button', 'Retry'),
        ctrl('button', 'Search'),
        ctrl('button', 'Send message'),
        ctrl('button', 'Settings'),
        ctrl('button', 'View fullscreen'),
        ctrl('button', 'Worked for 1s'),
        ctrl('tab', 'How does the web client decide which routes rend…', { selected: true })
      ]
    }

    expect(state).toEqual(expected)
    expect(isUiState(state)).toBe(true)
  })

  test('pins the literal cross-client diff of the real alpha-chat captures', () => {
    const reactState = loadFixture(
      'react-alpha-chat.dom',
      'http://127.0.0.1:8196/#/c/chat-2647487-1'
    )
    const runeState = loadFixture(
      'rune-alpha-chat.dom',
      'http://127.0.0.1:8196/rune/#/c/chat-2647487-1'
    )
    const key = (c: Pick<UiControl, 'role' | 'name'>) => `${c.role}|${c.name}`
    const reactKeys = new Set(reactState.controls.map(key))
    const runeKeys = new Set(runeState.controls.map(key))

    const reactOnly = [...reactKeys].filter((k) => !runeKeys.has(k))
    const runeOnly = [...runeKeys].filter((k) => !reactKeys.has(k))
    expect(reactOnly).toEqual([
      'button|Connected',
      'button|Copy Code',
      'button|Download diagram',
      'button|Hide chats in alpha',
      'button|How does the web client decide which routes rend…',
      'button|More actions for How does the web client decide which routes rend…',
      'button|More actions for alpha',
      'button|More actions for beta',
      'button|More actions for delta',
      'button|More actions for gamma',
      'button|New chat in beta',
      'button|New chat in delta',
      'button|New chat in gamma',
      'button|Open automations',
      'button|Project: alpha',
      'button|Settings for alpha',
      'button|Settings for beta',
      'button|Settings for delta',
      'button|Settings for gamma',
      'button|Show server QR code',
      'button|Switch agent. Currently Chat Scenario Agent',
      'link|createHashRouter',
      'textbox|Ask anything… (/ for commands, @ for files and chats)'
    ])
    expect(runeOnly).toEqual([
      'button|Agent and model. Currently Chat Scenario Agent',
      'button|Automations',
      'button|Download',
      'button|Message',
      'button|Resume chat'
    ])

    // Shared pairs that appear a different number of times on each client.
    const counts = (state: UiState) => {
      const m = new Map<string, number>()
      for (const c of state.controls) m.set(key(c), (m.get(key(c)) ?? 0) + 1)
      return m
    }
    const reactCounts = counts(reactState)
    const runeCounts = counts(runeState)
    const countDiff = [...reactCounts]
      .filter(([k, n]) => runeCounts.has(k) && runeCounts.get(k) !== n)
      .map(([k, n]) => [k, n, runeCounts.get(k)])
    expect(countDiff).toEqual([
      ['button|Copy', 2, 3],
      ['button|New chat', 1, 2],
      ['button|View fullscreen', 2, 1]
    ])

    expect(fingerprint(reactState)).toBe('78f6ae68787480dc')
    expect(fingerprint(runeState)).toBe('254e7257d00c1a80')

    // The fingerprints differ for exactly those pairs: drop them and de-duplicate, and they match.
    const diff = new Set([...reactOnly, ...runeOnly])
    const sharedOnly = (state: UiState): UiState => {
      const seen = new Set<string>()
      return {
        ...state,
        controls: state.controls.filter((c) => {
          const k = key(c)
          if (diff.has(k) || seen.has(k)) return false
          seen.add(k)
          return true
        })
      }
    }
    expect(fingerprint(sharedOnly(reactState))).toBe(fingerprint(sharedOnly(runeState)))
  })

  test('normalization unit case: hand-minimized (not captured) React and Rune DOMs share one fingerprint', () => {
    const reactState = loadFixture(
      'react-normalization-minimal.dom',
      'http://127.0.0.1:8196/#/c/chat-999-a'
    )
    const runeState = loadFixture(
      'rune-normalization-minimal.dom',
      'http://127.0.0.1:8196/rune/#/c/chat-111-b'
    )

    expect(reactState.client).toBe('react')
    expect(runeState.client).toBe('rune')
    expect(reactState.route).toBe('#/c/:chat')
    expect(runeState.route).toBe('#/c/:chat')
    expect(reactState.controls.find((c) => c.name === 'Project: alpha')?.state.selected).toBe(true)
    expect(runeState.controls.find((c) => c.name === 'Password input')).toBeUndefined()
    expect(fingerprint(reactState)).toBe(fingerprint(runeState))
  })
})

describe('guards and helpers', () => {
  test('normalizeRoute strips ids and token hashes', () => {
    expect(normalizeRoute('')).toBe('#/')
    expect(normalizeRoute('#/')).toBe('#/')
    expect(normalizeRoute('#token=secret')).toBe('#/')
    expect(normalizeRoute('#/c/chat-12345')).toBe('#/c/:chat')
    expect(normalizeRoute('#/snapshots')).toBe('#/snapshots')
  })

  test('isExcludedBugReportSubmit blocks report submission controls', () => {
    expect(isExcludedBugReportSubmit('Submit report', 'Report a bug')).toBe(true)
    expect(isExcludedBugReportSubmit('Submit report', null)).toBe(true)
    expect(isExcludedBugReportSubmit('Submitting…', 'Report a bug')).toBe(true)
    expect(isExcludedBugReportSubmit('Submit', 'Report a bug')).toBe(true)
    expect(isExcludedBugReportSubmit('Cancel', 'Report a bug')).toBe(false)
    expect(isExcludedBugReportSubmit('Submit', 'New project')).toBe(false)
  })

  test('validatePort enforces 8190-8199', () => {
    expect(() => validatePort(8190)).not.toThrow()
    expect(() => validatePort(8199)).not.toThrow()
    expect(() => validatePort(8080)).toThrow()
    expect(() => validatePort(8189)).toThrow()
    expect(() => validatePort(8200)).toThrow()
  })

  test('states converter formats pressByName and skips truncated trailing line', () => {
    const sampleState: UiState = {
      client: 'rune',
      route: '#/',
      dialog: 'New project',
      controls: [ctrl('button', 'Cancel'), ctrl('button', 'Create')],
      focus: null
    }
    const traceLine = JSON.stringify({
      index: 4,
      metadata: {
        timestamp: 1700000000000,
        action: { Custom: { name: 'pressByName', arguments: ['button', 'New project'] } },
        snapshots: [{ name: 'uiState', value: sampleState }],
        violations: []
      }
    })
    const res = convertTraceJsonl(`${traceLine}\n{"index":5,"metadata":{"trun`, 'partial.jsonl')
    expect(res.written).toBe(1)
    expect(res.skipped).toBe(1)
    expect(res.records[0]?.action).toBe('pressByName(button, "New project")')
    expect(res.records[0]?.dialog).toBe('New project')
    expect(isUiState(res.records[0])).toBe(true)
    expect(formatAction({ PressKey: { code: 27 } })).toBe('PressKey(Escape)')
  })
})

test('known console classification requires every captured message to match README', () => {
  const violation = (messages: string[]) => ({
    name: 'noConsoleErrors',
    violation: {
      snapshots: [{ name: 'consoleErrors', value: messages.map((message) => ({ message })) }]
    }
  })
  const known = 'Failed to load terminal layout: Key not found: terminals/example'
  expect(isKnownConsoleViolation(violation([known]))).toBe(true)
  expect(isKnownConsoleViolation(violation([known, 'Unexpected failure']))).toBe(false)
  expect(isKnownConsoleViolation(violation([]))).toBe(false)
  expect(isKnownConsoleViolation({ name: 'escapeClosesDialog' })).toBe(false)
})
