import { expect, test } from 'bun:test'
import { cssMirrorName } from '../drivers/css-name'

test('a has-text selector names its control by a part of its text', () => {
  expect(cssMirrorName('[role="dialog"] button:has-text("Reset settings")')).toEqual({
    name: 'Reset settings',
    exact: false
  })
  expect(cssMirrorName('[role="menuitem"]:has-text("Delete")')).toEqual({
    name: 'Delete',
    exact: false
  })
})

test('an aria-label or title names its control whole', () => {
  expect(cssMirrorName('button[title="Choose icon"]')).toEqual({
    name: 'Choose icon',
    exact: true
  })
  expect(
    cssMirrorName('[data-streamdown="table-toolbar"] button[aria-label="View fullscreen"]')
  ).toEqual({ name: 'View fullscreen', exact: true })
  expect(cssMirrorName('button[aria-label^="More actions for How does"]')).toEqual({
    name: 'More actions for How does',
    exact: false
  })
})

test('a role selector with a case-sensitive name matches it whole', () => {
  expect(cssMirrorName('[role="dialog"] >> role=button[name="Install"s]')).toEqual({
    name: 'Install',
    exact: true
  })
})

test('nth picks a match in reading order', () => {
  expect(cssMirrorName('button[aria-label="Actions for Default" i] >> nth=1')).toEqual({
    name: 'Actions for Default',
    exact: true,
    nth: 1
  })
})

test('a selector that names no control gives nothing', () => {
  expect(cssMirrorName('[data-testid="rf__node-fetch"]')).toBeNull()
  expect(cssMirrorName('input[value="beta"]')).toBeNull()
  expect(cssMirrorName('a[href^="https://reactrouter.com"]')).toBeNull()
})
