import { describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { JSDOM } from 'jsdom'
import {
  activeDialogControlKeys,
  composerHiddenByMenu,
  controlKey,
  hasVisibleComposer,
  loadingIndicatorVisible,
  namedPressKeys,
  openMenuControlKeys,
  snapshotUi
} from '../snapshot'

const FIXTURES_DIR = path.join(import.meta.dir, 'fixtures')

function dom(html: string, url = 'http://127.0.0.1:8196/#/c/chat-1') {
  const { window } = new JSDOM(html, { url })
  return { document: window.document, window }
}

/**
 * The seeded alpha chat (a real capture) with the New tab menu open, as in
 * receipts/q2-fix3/superseded/f48b7fc10-final-react states 466-470, where the
 * snapshot held the three menu items and no composer.
 */
function alphaWithNewTabMenu(opts: { modal: boolean; composer: boolean }) {
  const p = dom(readFileSync(path.join(FIXTURES_DIR, 'react-alpha-chat.dom'), 'utf8'))
  const app = p.document.body.firstElementChild!
  if (opts.modal) app.setAttribute('aria-hidden', 'true')
  if (!opts.composer) p.document.querySelector('[data-composer-editor="true"]')!.remove()
  const menu = p.document.createElement('div')
  menu.setAttribute('role', 'menu')
  menu.innerHTML = ['New chat', 'New terminal', 'New terminal with']
    .map((name) => `<div role="menuitem">${name}</div>`)
    .join('')
  p.document.body.append(menu)
  return p
}

describe('chatRouteHasComposer exempts only a composer hidden under a modal menu', () => {
  test('f48b7fc10 states 466-470: the modal New tab menu hides the composer from the snapshot', () => {
    const p = alphaWithNewTabMenu({ modal: true, composer: true })
    const state = snapshotUi(p.document, p.window)
    expect(state.controls.filter((c) => c.role === 'menuitem').map((c) => c.name)).toEqual([
      'New chat',
      'New terminal',
      'New terminal with'
    ])
    expect(hasVisibleComposer(p.document, p.window)).toBe(false)
    expect(composerHiddenByMenu(p.document, p.window)).toBe(true)
  })

  test('a menu open while the composer is gone, or not hidden, does not exempt the route', () => {
    const gone = alphaWithNewTabMenu({ modal: true, composer: false })
    expect(composerHiddenByMenu(gone.document, gone.window)).toBe(false)
    const nonModal = alphaWithNewTabMenu({ modal: false, composer: true })
    expect(composerHiddenByMenu(nonModal.document, nonModal.window)).toBe(false)
    expect(hasVisibleComposer(nonModal.document, nonModal.window)).toBe(true)
    // aria-hidden composer with no menu open: not exempt either.
    const p = dom(readFileSync(path.join(FIXTURES_DIR, 'react-alpha-chat.dom'), 'utf8'))
    p.document.body.firstElementChild!.setAttribute('aria-hidden', 'true')
    expect(composerHiddenByMenu(p.document, p.window)).toBe(false)
  })
})

describe('named presses with a popup menu open choose among its items only', () => {
  const control = (role: string, name: string) => ({
    role,
    name,
    state: { selected: false, expanded: null, checked: null, disabled: false }
  })

  test('Rune lane 4: the project menu offers only its three items, unpressed ones first', () => {
    // receipts/v3-2285/modal/runs/lane4 state 3: "Add project or folder group" opened this menu.
    // The Rune mirror lays the items out with no menu container (receipts/q2-fix4/live2-rune110).
    const p = dom(
      '<div data-rune-a11y=""><button aria-expanded="true">Add project or folder group</button>' +
        '<button>Settings</button>' +
        '<button role="menuitem">Import chats</button><button role="menuitem">New folder group</button>' +
        '<button role="menuitem">New project</button></div>',
      'http://127.0.0.1:8197/rune/#/'
    )
    const menu = openMenuControlKeys(p.document, p.window)
    const items = ['Import chats', 'New folder group', 'New project'].map((name) =>
      controlKey('menuitem', name)
    )
    expect(menu).toEqual(items)
    const state = snapshotUi(p.document, p.window)
    expect(state.controls.length).toBe(5)
    const scope = { menu, dialog: null, pressedMenuItems: [] as string[] }
    expect(namedPressKeys(state, scope)).toEqual(items)
    expect(namedPressKeys(state, { ...scope, pressedMenuItems: [items[1]!] })).toEqual([
      items[0]!,
      items[2]!
    ])
    expect(namedPressKeys(state, { ...scope, pressedMenuItems: items })).toEqual(items)
  })

  test('React: the items of the topmost menu container only', () => {
    const p = dom(
      '<div role="menu"><div role="menuitem">Rename</div></div>' +
        '<div role="menu"><div role="menuitem">New chat</div><div role="menuitem" aria-disabled="true">New terminal</div></div>'
    )
    expect(openMenuControlKeys(p.document, p.window)).toEqual([controlKey('menuitem', 'New chat')])
  })

  test('with no menu open a dialog narrows presses, and Report a bug Submit is never offered', () => {
    const state = {
      dialog: 'Report a bug',
      controls: [
        control('button', 'Cancel'),
        control('button', 'Submit report'),
        control('button', 'Settings')
      ]
    }
    const inDialog = [controlKey('button', 'Cancel'), controlKey('button', 'Submit report')]
    expect(namedPressKeys(state, { menu: null, dialog: inDialog, pressedMenuItems: [] })).toEqual([
      controlKey('button', 'Cancel')
    ])
    expect(
      namedPressKeys(state, {
        menu: [controlKey('menuitem', 'Submit report')],
        dialog: null,
        pressedMenuItems: []
      })
    ).toEqual([])
    const p = dom(
      '<div role="dialog" aria-label="Report a bug"><button>Cancel</button></div><button>Settings</button>'
    )
    expect(activeDialogControlKeys(p.document, p.window)).toEqual([controlKey('button', 'Cancel')])
    expect(openMenuControlKeys(p.document, p.window)).toBe(null)
  })
})

describe('loadingNeverStuck sees the agent startup overlay', () => {
  test("React's Starting <agent>… overlay and Rune's Starting canvas… notice are loading", () => {
    // PaneContent.tsx agent loading overlay: an icon and "Starting {agentName}…", no status role.
    const react = dom(
      '<div class="absolute inset-0"><span><svg></svg></span>\n<span>Starting Codex…</span>\n</div>'
    )
    expect(loadingIndicatorVisible(react.document)).toBe(true)
    const rune = dom('<div data-rune-a11y=""><p>Starting canvas…</p>\n</div>')
    expect(loadingIndicatorVisible(rune.document)).toBe(true)
    expect(loadingIndicatorVisible(dom('<p>Loading…</p>').document)).toBe(true)
  })

  test('a busy button or a sentence that mentions starting is not a loading notice', () => {
    expect(loadingIndicatorVisible(dom('<button>Starting…</button>').document)).toBe(false)
    expect(
      loadingIndicatorVisible(dom('<p>Starting a chat is easy, then press Send.</p>').document)
    ).toBe(false)
    expect(loadingIndicatorVisible(dom('<p>Ready</p>').document)).toBe(false)
  })
})
