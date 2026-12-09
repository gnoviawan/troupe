import { expect, test } from 'bun:test'
import { JSDOM } from 'jsdom'
import { readMirrorText } from '../drivers/mirror-text'

function read(html: string): string {
  const dom = new JSDOM(`<body><div data-rune-a11y>${html}</div></body>`)
  const previous = globalThis.document
  globalThis.document = dom.window.document
  try {
    return readMirrorText()
  } finally {
    globalThis.document = previous
  }
}

test('a list label that is not leaf text is exposed with the row text', () => {
  const text = read('<ul aria-label="Recents"><li>Today</li><li>Import chats</li></ul>')
  expect(text).toContain('Recents')
  expect(text).toContain('Today')
  expect(text).toContain('Import chats')
  expect(text.indexOf('Recents')).toBeLessThan(text.indexOf('Today'))
})

test('an empty field exposes its label and its placeholder', () => {
  const text = read('<input aria-label="Search chats" aria-placeholder="Search chats..." value="">')
  expect(text).toContain('Search chats')
  expect(text).toContain('Search chats...')
})

test('a filled field keeps the label and drops the placeholder', () => {
  const text = read('<input aria-label="Search chats" placeholder="Search chats..." value="notes">')
  expect(text).toContain('Search chats')
  expect(text).not.toContain('Search chats...')
})

test('a name already in the leaf text is not added again', () => {
  const text = read('<button aria-label="Import chats">Import chats</button>')
  expect(text.match(/Import chats/g)?.length).toBe(1)
})

test('a label named by another node is exposed', () => {
  const text = read(
    '<h2 id="recents">Recents</h2><ul aria-labelledby="recents"><li>Today</li></ul>'
  )
  expect(text).toContain('Recents')
  expect(text).toContain('Today')
})

test('a screen-reader-only description is exposed, as innerText reads a sr-only node', () => {
  const text = read(
    '<div role="dialog" aria-label="alpha" aria-description="Browse project files"><p>Project files</p></div>'
  )
  expect(text).toContain('Browse project files')
  expect(text).toContain('Project files')
})

test('a multi-line draft is read, a single-line value is not', () => {
  const dom = new JSDOM(
    '<body><div data-rune-a11y><textarea aria-label="Message"></textarea><input aria-label="Name"></div></body>'
  )
  const previous = globalThis.document
  globalThis.document = dom.window.document
  try {
    ;(dom.window.document.querySelector('textarea') as HTMLTextAreaElement).value = 'Hello'
    ;(dom.window.document.querySelector('input') as HTMLInputElement).value = 'beta'
    const text = readMirrorText()
    expect(text).toContain('Hello')
    expect(text).not.toContain('beta')
  } finally {
    globalThis.document = previous
  }
})

test("the focused field's draft in Rune's input bridge is read", () => {
  const dom = new JSDOM(
    '<body><div data-rune-a11y><p>What should we do?</p></div><textarea aria-label="Message"></textarea></body>'
  )
  const previous = globalThis.document
  globalThis.document = dom.window.document
  try {
    const bridge = dom.window.document.querySelector('textarea') as HTMLTextAreaElement
    bridge.value = 'Hello'
    expect(readMirrorText()).not.toContain('Hello')
    bridge.focus()
    expect(readMirrorText()).toContain('Hello')
  } finally {
    globalThis.document = previous
  }
})

test("a control's description (its tooltip) is not read", () => {
  expect(
    read('<button aria-label="Open automations" aria-description="Automations"></button>')
  ).not.toContain('Automations')
})

test("the focused bridge field's hint is read while it is empty", () => {
  const dom = new JSDOM(
    '<body><div data-rune-a11y><p>Go to line</p></div><textarea aria-label="Go to line" aria-placeholder="Line or line:column"></textarea></body>'
  )
  const previous = globalThis.document
  globalThis.document = dom.window.document
  try {
    ;(dom.window.document.querySelector('textarea') as HTMLTextAreaElement).focus()
    expect(readMirrorText()).toContain('Line or line:column')
  } finally {
    globalThis.document = previous
  }
})
