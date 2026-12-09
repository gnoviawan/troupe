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
