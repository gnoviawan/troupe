import { always, eventually, now, weighted } from '@antithesishq/bombadil'
import { isAction } from '@antithesishq/bombadil/actions'
import {
  type ActionTemplate,
  actions,
  extract,
  registerCustomAction
} from '@antithesishq/bombadil/browser'
import {
  noConsoleErrors,
  noUncaughtExceptions,
  noUnhandledPromiseRejections
} from '@antithesishq/bombadil/browser/defaults'
import { clicks, inputs, scroll, waitOnce } from '@antithesishq/bombadil/browser/defaults/actions'
import { ESCAPE_PROBE_KEY, type EscapeProbeRecord, runEscapeProbe } from './escape-probe.ts'
import {
  activeDialogControlKeys,
  composerHiddenByMenu,
  controlKey,
  type DefaultActionView,
  excludedSubmitRects,
  findControlElement,
  hasVisibleComposer,
  isDefaultActionAllowed,
  loadingIndicatorVisible,
  namedPressKeys,
  nonChatSurfaceActive,
  openMenuControlKeys,
  RUNE_MENU_SELECTOR,
  RUNE_MIRROR_SELECTOR,
  snapshotUi,
  splitControlKey
} from './snapshot.ts'

export { noConsoleErrors, noUncaughtExceptions, noUnhandledPromiseRejections }

const BOMBADIL_DEVICE_ID = 'bombadil-device'
const FIRST_ACTION_KEY = 'bombadil.firstAction'
const FIRST_ACTION_DONE_KEY = 'bombadil.firstActionDone'
const PRESSED_MENU_ITEMS_KEY = 'bombadil.pressedMenuItems'

function parseFirstActionSpec(raw: string | null): { role: string; name: string } | null {
  if (!raw) return null
  const sep = raw.indexOf(':')
  if (sep <= 0) return { role: 'button', name: raw.trim() }
  const role = raw.slice(0, sep).trim()
  const name = raw.slice(sep + 1).trim()
  if (!role || !name) return null
  return { role, name }
}

const uiState = extract((state) => snapshotUi(state.document, state.window))

const needsDeviceSeed = extract((state) => {
  const storage = state.window.localStorage
  const device = storage.getItem('termul.deviceId')
  const token = storage.getItem('termul.webAuthToken')
  const hashHasToken = state.window.location.hash.startsWith('#token=')
  return device !== BOMBADIL_DEVICE_ID || !token || hashHasToken
})

const RUNE_MIRROR_READY_SELECTOR = `${RUNE_MIRROR_SELECTOR} *`

const loadingVisible = extract((state) => loadingIndicatorVisible(state.document))

const readyToExplore = extract((state) => {
  const storage = state.window.localStorage
  if (storage.getItem('termul.deviceId') !== BOMBADIL_DEVICE_ID) return false
  if (!storage.getItem('termul.webAuthToken')) return false
  if (state.window.location.hash.startsWith('#token=')) return false
  const isRune = state.window.location.pathname.startsWith('/rune')
  if (isRune) {
    if (!state.document.querySelector(RUNE_MIRROR_READY_SELECTOR)) return false
    const statusEl = state.document.querySelector('#status')
    if (statusEl && /loading/i.test(statusEl.textContent ?? '')) return false
    return true
  }
  return Boolean(state.document.querySelector('button, a[href], [role="button"]'))
})

const pendingFirstAction = extract((state) => {
  if (state.window.sessionStorage.getItem(FIRST_ACTION_DONE_KEY) === '1') return null
  const fromStorage = state.window.sessionStorage.getItem(FIRST_ACTION_KEY)
  if (fromStorage) return parseFirstActionSpec(fromStorage)
  const fromQuery = new URLSearchParams(state.window.location.search).get('bombadil_first_action')
  return parseFirstActionSpec(fromQuery)
})

const blockedSubmitRects = extract((state) => excludedSubmitRects(state.document, state.window))

const dialogControlKeys = extract((state) => activeDialogControlKeys(state.document, state.window))

const composerControl = extract((state) => hasVisibleComposer(state.document, state.window))

const composerUnderMenu = extract((state) => composerHiddenByMenu(state.document, state.window))

const menuControlKeys = extract((state) => openMenuControlKeys(state.document, state.window))

function readPressedMenuItems(storage: Storage): string[] {
  try {
    const parsed: unknown = JSON.parse(storage.getItem(PRESSED_MENU_ITEMS_KEY) ?? '[]')
    return Array.isArray(parsed) ? parsed.filter((key) => typeof key === 'string') : []
  } catch {
    return []
  }
}

const pressedMenuItems = extract((state) => readPressedMenuItems(state.window.sessionStorage))

const nonChatTabActive = extract((state) => nonChatSurfaceActive(state.document, state.window))

type ProbeWindow = Window & { [ESCAPE_PROBE_KEY]?: EscapeProbeRecord }

/**
 * The last Escape probe record rides on every state as the `escapeProbe`
 * snapshot; `states.ts` reads it from the trace and no property does. Named
 * explicitly because Bombadil rejects an exported extractor and a const that
 * nothing reads fails the typecheck.
 */
;(
  extract(
    (state): EscapeProbeRecord | null => (state.window as ProbeWindow)[ESCAPE_PROBE_KEY] ?? null
  ) as ReturnType<typeof extract> & { named(name: string): unknown }
).named('escapeProbe')

const seedDevice = registerCustomAction('seedBombadilDevice', async (_document, window) => {
  window.localStorage.setItem('termul.deviceId', BOMBADIL_DEVICE_ID)
  const hash = window.location.hash
  if (hash.startsWith('#token=')) {
    window.localStorage.setItem(
      'termul.webAuthToken',
      decodeURIComponent(hash.slice('#token='.length))
    )
  }
  const params = new URLSearchParams(window.location.search)
  const firstAction = params.get('bombadil_first_action')
  if (firstAction) {
    window.sessionStorage.setItem(FIRST_ACTION_KEY, firstAction)
    params.delete('bombadil_first_action')
  }
  const cleanSearch = params.toString() ? `?${params.toString()}` : ''
  const nextHash = hash.startsWith('#token=') || !hash ? '#/' : hash
  window.history.replaceState(null, '', `${window.location.pathname}${cleanSearch}${nextHash}`)
  window.location.reload()
})

const waitForBoot = registerCustomAction('waitForTroupeBoot', async () => {
  await new Promise((resolve) => setTimeout(resolve, 2_000))
})

const pressEscapeAndWait = registerCustomAction('escapeProbe', async (document, window) => {
  await runEscapeProbe(document, window)
})

const pressByName = registerCustomAction(
  'pressByName',
  async (document, window, role: string, name: string) => {
    const first = parseFirstActionSpec(window.sessionStorage.getItem(FIRST_ACTION_KEY))
    if (first && first.role === role && first.name === name) {
      window.sessionStorage.setItem(FIRST_ACTION_DONE_KEY, '1')
    }
    if (role.startsWith('menuitem')) {
      const pressed = new Set(readPressedMenuItems(window.sessionStorage))
      pressed.add(controlKey(role, name))
      window.sessionStorage.setItem(PRESSED_MENU_ITEMS_KEY, JSON.stringify([...pressed]))
    }
    const el = findControlElement(document, window, role, name)
    if (!el) return
    // A pointer press takes keyboard focus out of an embedded frame (the FigCraft canvas
    // iframe): Rune's canvas or the pressed React control gets it. el.click() alone does not.
    if (document.activeElement?.tagName === 'IFRAME') {
      const rune = el.closest(`${RUNE_MIRROR_SELECTOR}, ${RUNE_MENU_SELECTOR}`)
      const target = rune ? document.querySelector('canvas') : el
      target?.focus({ preventScroll: true })
    }
    el.click()
  }
)

export const pinBombadilDevice = actions(() => (needsDeviceSeed.current ? [seedDevice()] : []))

export const waitWhileBooting = actions(() => {
  if (needsDeviceSeed.current) return []
  if (
    !readyToExplore.current ||
    (uiState.current.controls.length === 0 && uiState.current.dialog === null)
  ) {
    return [waitForBoot()]
  }
  return []
})

function hasPendingForcedAction(): boolean {
  const forced = pendingFirstAction.current
  if (!forced) return false
  return uiState.current.controls.some(
    (c) => c.role === forced.role && c.name === forced.name && !c.state.disabled
  )
}

export const forcedFirstAction = actions(() => {
  if (!readyToExplore.current) return []
  const forced = pendingFirstAction.current
  if (!forced) return []
  const present = uiState.current.controls.some(
    (c) => c.role === forced.role && c.name === forced.name && !c.state.disabled
  )
  return present ? [pressByName(forced.role, forced.name)] : []
})

/** Named presses, scoped to an open popup menu or dialog (see `namedPressKeys`). */
const pressNamedControls = actions(() =>
  namedPressKeys(uiState.current, {
    menu: menuControlKeys.current,
    dialog: dialogControlKeys.current,
    pressedMenuItems: pressedMenuItems.current
  }).map((key) => {
    const { role, name } = splitControlKey(key)
    return pressByName(role, name)
  })
)

const probeEscapeOnDialog = actions(() =>
  uiState.current.dialog !== null ? [pressEscapeAndWait()] : []
)

function toDefaultActionView(action: ActionTemplate): DefaultActionView {
  if (isAction(action, 'Click')) {
    const { fingerprint, point } = action.Click
    return { kind: 'click', fingerprint, x: point.x, y: point.y }
  }
  if (isAction(action, 'DoubleClick')) {
    const { fingerprint, point } = action.DoubleClick
    return { kind: 'click', fingerprint, x: point.x, y: point.y }
  }
  if (isAction(action, 'PressKey')) return { kind: 'key', code: action.PressKey.code }
  return { kind: 'other' }
}

function isAllowedDefaultAction(action: ActionTemplate): boolean {
  // With a dialog open every Escape goes through the probe, which checks it.
  if (
    uiState.current.dialog !== null &&
    isAction(action, 'PressKey') &&
    action.PressKey.code === 27
  ) {
    return false
  }
  return isDefaultActionAllowed(
    toDefaultActionView(action),
    uiState.current,
    blockedSubmitRects.current
  )
}

/**
 * A Rune popup menu is open. Rune mirror bounds and the drawn canvas disagree
 * at zoom other than 1.0, so a coordinate click meant for a menu item lands
 * elsewhere and dismisses the menu; named presses pick its items instead.
 */
const runeMenuOpen = () => uiState.current.client === 'rune' && menuControlKeys.current !== null

const safeClicks = clicks.filter(isAllowedDefaultAction).when(() => !runeMenuOpen())
const safeInputs = inputs.filter(isAllowedDefaultAction).when(() => !runeMenuOpen())
const safeScroll = scroll.when(() => !runeMenuOpen())

export const explore = weighted([
  [5, pressNamedControls],
  [4, safeClicks],
  [1, safeInputs],
  [1, safeScroll],
  [1, probeEscapeOnDialog],
  [1, waitOnce]
]).when(() => readyToExplore.current && !hasPendingForcedAction())

export const loadingNeverStuck = always(
  now(() => !needsDeviceSeed.current && loadingVisible.current).implies(
    eventually(() => !loadingVisible.current).within(20, 'seconds')
  )
)

/**
 * On a chat route with no dialog, no non-chat tab, and the composer not hidden
 * under a modal menu, a composer is on screen within 5 s. A menu alone does not
 * exempt the route: only a composer that is in the page under `aria-hidden`.
 */
export const chatRouteHasComposer = always(
  now(
    () =>
      readyToExplore.current &&
      !loadingVisible.current &&
      uiState.current.route === '#/c/:chat' &&
      uiState.current.dialog === null &&
      !composerUnderMenu.current &&
      !nonChatTabActive.current
  ).implies(
    eventually(
      () =>
        composerControl.current ||
        uiState.current.route !== '#/c/:chat' ||
        uiState.current.dialog !== null ||
        composerUnderMenu.current ||
        nonChatTabActive.current
    ).within(5, 'seconds')
  )
)
