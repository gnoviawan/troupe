/**
 * Single boundary parser turning either the React DOM or the Rune accessibility
 * mirror (`[data-rune-a11y]`) into a normalized `UiState`.
 *
 * All DOM/mirror parsing and accessible-name normalization live here and
 * nowhere else. Keep this module browser-safe (no Node/Bun-only imports).
 */

import {
  compareControls,
  type UiClient,
  type UiControl,
  type UiControlState,
  type UiState
} from './ui-state.ts'

export const RUNE_MIRROR_SELECTOR = '[data-rune-a11y]'
export const RUNE_MENU_SELECTOR = '[data-rune-menu]'

export const INTERACTIVE_ROLES: ReadonlySet<string> = new Set([
  'button',
  'link',
  'tab',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'option',
  'checkbox',
  'switch',
  'radio',
  'combobox',
  'textbox',
  'searchbox',
  'slider',
  'spinbutton',
  'treeitem'
])

export const PRESSABLE_ROLES: ReadonlySet<string> = new Set([
  'button',
  'link',
  'tab',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'option',
  'checkbox',
  'switch',
  'radio',
  'treeitem'
])

export const CONTROL_SELECTOR = [
  'button',
  'a[href]',
  'input',
  'textarea',
  'select',
  '[role="button"]',
  '[role="link"]',
  '[role="tab"]',
  '[role="menuitem"]',
  '[role="menuitemcheckbox"]',
  '[role="menuitemradio"]',
  '[role="option"]',
  '[role="checkbox"]',
  '[role="switch"]',
  '[role="radio"]',
  '[role="combobox"]',
  '[role="textbox"]',
  '[role="searchbox"]',
  '[role="slider"]',
  '[role="spinbutton"]',
  '[role="treeitem"]'
].join(', ')

const DIALOG_SELECTOR = '[role="dialog"], [role="alertdialog"]'

const BIDI_MARKS = /[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g
const ACTIVE_SUFFIX = /\s*\(active\)\s*$/i

export function cleanText(raw: string | null | undefined): string {
  if (!raw) return ''
  return raw.replace(BIDI_MARKS, '').replace(/\s+/g, ' ').trim()
}

/** Normalize a hash route by replacing dynamic entity ids with stable placeholders. */
export function normalizeRoute(hash: string): string {
  const withoutHash = hash.startsWith('#') ? hash.slice(1) : hash
  const pathPart = withoutHash.split('?')[0] ?? ''
  if (!pathPart || pathPart === '/' || pathPart.startsWith('token=')) {
    return '#/'
  }
  const rooted = pathPart.startsWith('/') ? pathPart : `/${pathPart}`
  const normalized = rooted
    .replace(/^\/c\/[^/]+/, '/c/:chat')
    .replace(/^\/p\/[^/]+/, '/p/:project')
    .replace(/^\/automations\/[^/]+/, '/automations/:automation')
    .replace(/\/+$/, '')
  return `#${normalized || '/'}`
}

/** Normalize an accessible name and extract any embedded state markers (such as React's `(active)`). */
export function normalizeControlName(raw: string): { name: string; activeFromName: boolean } {
  const cleaned = cleanText(raw)
  if (!cleaned) return { name: '', activeFromName: false }
  if (ACTIVE_SUFFIX.test(cleaned)) {
    return {
      name: cleaned.replace(ACTIVE_SUFFIX, '').trim(),
      activeFromName: true
    }
  }
  return { name: cleaned, activeFromName: false }
}

export function resolveRole(el: Element): string | null {
  return roleFromParts(
    el.getAttribute('role'),
    el.tagName,
    el.getAttribute('type'),
    el.hasAttribute('href')
  )
}

function roleFromParts(
  explicitRole: string | null | undefined,
  tagName: string,
  inputType: string | null | undefined,
  hasHref: boolean
): string | null {
  const explicit = explicitRole?.trim().toLowerCase()
  if (explicit) return explicit
  const tag = tagName.toLowerCase()
  if (tag === 'button') return 'button'
  if (tag === 'a' && hasHref) return 'link'
  if (tag === 'textarea') return 'textbox'
  if (tag === 'select') return 'combobox'
  if (tag === 'input') {
    const type = (inputType ?? 'text').toLowerCase()
    if (type === 'hidden') return null
    if (type === 'checkbox') return 'checkbox'
    if (type === 'radio') return 'radio'
    if (type === 'search') return 'searchbox'
    if (type === 'range') return 'slider'
    if (type === 'number') return 'spinbutton'
    if (type === 'button' || type === 'submit' || type === 'reset') return 'button'
    return 'textbox'
  }
  return null
}

export function resolveLabelledBy(document: Document, el: Element): string {
  const ids = el.getAttribute('aria-labelledby')?.trim()
  if (!ids) return ''
  const parts: string[] = []
  for (const id of ids.split(/\s+/)) {
    const target = document.getElementById(id)
    const text = cleanText(target?.textContent)
    if (text) parts.push(text)
  }
  return parts.join(' ')
}

export function rawAccessibleName(document: Document, el: Element): string {
  const ariaLabel = cleanText(el.getAttribute('aria-label'))
  if (ariaLabel) return ariaLabel
  const labelledBy = resolveLabelledBy(document, el)
  if (labelledBy) return labelledBy
  const text = cleanText(el.textContent)
  if (text) return text
  const placeholder = cleanText(el.getAttribute('placeholder'))
  if (placeholder) return placeholder
  const dataPlaceholder = cleanText(
    el.getAttribute('data-placeholder') ??
      el.querySelector('[data-placeholder]')?.getAttribute('data-placeholder')
  )
  if (dataPlaceholder) return dataPlaceholder
  const title = cleanText(el.getAttribute('title'))
  if (title) return title
  return ''
}

function isHiddenByAttributes(el: Element): boolean {
  let cur: Element | null = el
  while (cur) {
    if (cur.hasAttribute('hidden') || cur.hasAttribute('inert')) return true
    if (cur.getAttribute('aria-hidden') === 'true') return true
    cur = cur.parentElement
  }
  return false
}

export function documentHasLayout(document: Document): boolean {
  const docEl = document.documentElement
  if (docEl && docEl.getBoundingClientRect().width > 0) return true
  const body = document.body
  if (body && body.getBoundingClientRect().width > 0) return true
  return false
}

export function isElementVisible(
  el: Element,
  window: Window,
  hasLayout: boolean,
  isMirror: boolean
): boolean {
  if (isHiddenByAttributes(el)) return false
  if (!hasLayout) {
    const inlineStyle = (el as Partial<HTMLElement>).style
    if (inlineStyle?.display === 'none' || inlineStyle?.visibility === 'hidden') return false
    return true
  }
  const rect = el.getBoundingClientRect()
  if (rect.width < 1 || rect.height < 1) return false
  if (window.innerWidth > 0 && window.innerHeight > 0) {
    if (
      rect.bottom <= 0 ||
      rect.right <= 0 ||
      rect.top >= window.innerHeight ||
      rect.left >= window.innerWidth
    ) {
      return false
    }
  }
  if (isMirror) return true
  try {
    const style = window.getComputedStyle(el)
    if (style.display === 'none' || style.visibility === 'hidden') return false
  } catch {
    // Ignore environments without computed style support.
  }
  return true
}

export function resolveDialogName(document: Document, dialog: Element): string {
  const ariaLabel = cleanText(dialog.getAttribute('aria-label'))
  if (ariaLabel) return ariaLabel
  const labelledBy = resolveLabelledBy(document, dialog)
  if (labelledBy) return labelledBy
  const heading = dialog.querySelector('h1, h2, h3, h4, [role="heading"]')
  const headingText = cleanText(heading?.textContent)
  if (headingText) return headingText
  return 'Dialog'
}

export function collectRoots(
  document: Document,
  window: Window
): { client: UiClient; roots: Element[] } {
  const mirror = document.querySelector(RUNE_MIRROR_SELECTOR)
  if (mirror) {
    const roots: Element[] = [mirror]
    for (const menu of document.querySelectorAll(RUNE_MENU_SELECTOR)) {
      roots.push(menu)
    }
    return { client: 'rune', roots }
  }
  if (window.location?.pathname?.startsWith('/rune')) {
    return { client: 'rune', roots: [] }
  }
  return { client: 'react', roots: document.body ? [document.body] : [] }
}

export function visibleDialogs(
  roots: Element[],
  window: Window,
  hasLayout: boolean,
  isMirror: boolean
): Element[] {
  const dialogs: Element[] = []
  for (const root of roots) {
    for (const el of root.querySelectorAll(DIALOG_SELECTOR)) {
      if (isElementVisible(el, window, hasLayout, isMirror)) dialogs.push(el)
    }
  }
  return dialogs
}

/** The topmost open dialog: the last visible one in document order. */
function findOpenDialogElement(
  roots: Element[],
  window: Window,
  hasLayout: boolean,
  isMirror: boolean
): Element | null {
  return visibleDialogs(roots, window, hasLayout, isMirror).at(-1) ?? null
}

function resolveControlState(el: Element, activeFromName: boolean): UiControlState {
  const ariaSelected = el.getAttribute('aria-selected')
  const ariaCurrent = el.getAttribute('aria-current')
  const ariaPressed = el.getAttribute('aria-pressed')
  const selected =
    activeFromName ||
    ariaSelected === 'true' ||
    ariaCurrent === 'page' ||
    ariaCurrent === 'true' ||
    ariaPressed === 'true'

  const ariaExpanded = el.getAttribute('aria-expanded')
  const expanded = ariaExpanded === 'true' ? true : ariaExpanded === 'false' ? false : null

  const ariaChecked = el.getAttribute('aria-checked')
  let checked: boolean | null = null
  if (ariaChecked === 'true') {
    checked = true
  } else if (ariaChecked === 'false') {
    checked = false
  } else if (
    el.tagName.toLowerCase() === 'input' &&
    (el.getAttribute('type') === 'checkbox' || el.getAttribute('type') === 'radio')
  ) {
    checked = Boolean((el as HTMLInputElement).checked)
  }

  const disabled = el.hasAttribute('disabled') || el.getAttribute('aria-disabled') === 'true'

  return { selected, expanded, checked, disabled }
}

function collectControlEntries(
  document: Document,
  window: Window
): {
  client: UiClient
  dialog: string | null
  dialogEl: Element | null
  entries: Array<{ control: UiControl; element: Element }>
} {
  const { client, roots } = collectRoots(document, window)
  const isMirror = client === 'rune'
  const hasLayout = documentHasLayout(document)
  const dialogEl = findOpenDialogElement(roots, window, hasLayout, isMirror)
  const dialog = dialogEl ? resolveDialogName(document, dialogEl) : null

  const entries: Array<{ control: UiControl; element: Element }> = []
  const seenElements = new Set<Element>()

  for (const root of roots) {
    for (const el of root.querySelectorAll(CONTROL_SELECTOR)) {
      if (seenElements.has(el)) continue
      seenElements.add(el)
      if (!isElementVisible(el, window, hasLayout, isMirror)) continue

      const role = resolveRole(el)
      if (!role || !INTERACTIVE_ROLES.has(role)) continue

      const { name, activeFromName } = normalizeControlName(rawAccessibleName(document, el))
      if (!name) continue

      const state = resolveControlState(el, activeFromName)
      entries.push({
        control: { role, name, state },
        element: el
      })
    }
  }

  entries.sort((a, b) => compareControls(a.control, b.control))
  return { client, dialog, dialogEl, entries }
}

/** The focused element's role when it is a control (`INTERACTIVE_ROLES`), otherwise null. */
export function resolveFocusRole(document: Document): string | null {
  const active = document.activeElement
  if (!active || active === document.body || active === document.documentElement) return null
  const role = resolveRole(active)
  return role && INTERACTIVE_ROLES.has(role) ? role : null
}

/**
 * Snapshot the current page (React DOM or Rune `[data-rune-a11y]` mirror) into
 * the canonical normalized `UiState`.
 */
export function snapshotUi(document: Document, window: Window): UiState {
  const { client, dialog, entries } = collectControlEntries(document, window)
  const route = normalizeRoute(window.location?.hash ?? '')
  const focus = resolveFocusRole(document)
  return {
    client,
    route,
    dialog,
    controls: entries.map((entry) => entry.control),
    focus
  }
}

/** True when a control is the Report a bug dialog's Submit button (excluded from all exploration actions). */
export function isExcludedBugReportSubmit(name: string, dialog: string | null): boolean {
  const normalized = cleanText(name).toLowerCase()
  if (
    normalized === 'submit report' ||
    normalized === 'submitting…' ||
    normalized === 'submitting...'
  ) {
    return true
  }
  if (dialog && /report a bug/i.test(dialog) && /\bsubmit\b/i.test(normalized)) {
    return true
  }
  return false
}

/**
 * Find the visible DOM/mirror element matching a normalized `(role, name)` pair,
 * preferring elements inside the active dialog when one is open.
 */
export function findControlElement(
  document: Document,
  window: Window,
  role: string,
  name: string
): HTMLElement | null {
  const { dialog, dialogEl, entries } = collectControlEntries(document, window)
  if (isExcludedBugReportSubmit(name, dialog)) return null

  let fallback: HTMLElement | null = null
  for (const entry of entries) {
    if (entry.control.role !== role || entry.control.name !== name) continue
    if (entry.control.state.disabled) continue
    const el = entry.element
    if (el.tagName.toLowerCase() === 'a' && el.getAttribute('target') === '_blank') continue
    if (typeof (el as HTMLElement).click !== 'function') continue
    const htmlEl = el as HTMLElement
    if (dialogEl?.contains(htmlEl)) return htmlEl
    if (!fallback) fallback = htmlEl
  }
  return fallback
}

/**
 * Return `"role\0name"` keys for visible controls inside the currently open
 * dialog (or `null` when no dialog is open). Keeps modal exploration inside
 * the active dialog instead of clicking behind its backdrop.
 */
export function activeDialogControlKeys(document: Document, window: Window): string[] | null {
  const { client, roots } = collectRoots(document, window)
  if (roots.length === 0) return null
  const isMirror = client === 'rune'
  const hasLayout = documentHasLayout(document)
  const dialogEl = findOpenDialogElement(roots, window, hasLayout, isMirror)
  if (!dialogEl) return null
  const keys: string[] = []
  for (const el of dialogEl.querySelectorAll(CONTROL_SELECTOR)) {
    if (!isElementVisible(el, window, hasLayout, isMirror)) continue
    const role = resolveRole(el)
    if (!role || !INTERACTIVE_ROLES.has(role)) continue
    const { name, activeFromName } = normalizeControlName(rawAccessibleName(document, el))
    if (!name) continue
    const state = resolveControlState(el, activeFromName)
    if (state.disabled) continue
    keys.push(controlKey(role, name))
  }
  return keys
}

/** Join a `(role, name)` pair into the key the scope helpers return. */
export function controlKey(role: string, name: string): string {
  return `${role}\u0000${name}`
}

/** Split a `controlKey` back into its role and name. */
export function splitControlKey(key: string): { role: string; name: string } {
  const sep = key.indexOf('\u0000')
  return { role: key.slice(0, sep), name: key.slice(sep + 1) }
}

/**
 * The `controlKey`s a named press may choose. With a popup menu open, only
 * that menu's items, first those not pressed yet in the run; otherwise, with
 * a dialog open, only the dialog's controls; otherwise every enabled
 * pressable control. Report a bug Submit is never one of them.
 */
export function namedPressKeys(
  state: Pick<UiState, 'controls' | 'dialog'>,
  scope: {
    menu: readonly string[] | null
    dialog: readonly string[] | null
    pressedMenuItems: readonly string[]
  }
): string[] {
  const allowed = (key: string) =>
    !isExcludedBugReportSubmit(splitControlKey(key).name, state.dialog)
  if (scope.menu) {
    const items = [...new Set(scope.menu)].filter(allowed)
    const pressed = new Set(scope.pressedMenuItems)
    const fresh = items.filter((key) => !pressed.has(key))
    return fresh.length > 0 ? fresh : items
  }
  const inDialog = scope.dialog && scope.dialog.length > 0 ? new Set(scope.dialog) : null
  const keys = new Set<string>()
  for (const control of state.controls) {
    if (control.state.disabled || !PRESSABLE_ROLES.has(control.role)) continue
    const key = controlKey(control.role, control.name)
    if (!allowed(key) || (inDialog && !inDialog.has(key))) continue
    keys.add(key)
  }
  return [...keys]
}

/** Bounding boxes of excluded Report a bug Submit controls, so coordinate clicks never hit them. */
export function excludedSubmitRects(
  document: Document,
  window: Window
): Array<{ left: number; top: number; right: number; bottom: number }> {
  const { client, roots } = collectRoots(document, window)
  if (roots.length === 0) return []
  const isMirror = client === 'rune'
  const hasLayout = documentHasLayout(document)
  const dialogEl = findOpenDialogElement(roots, window, hasLayout, isMirror)
  if (!dialogEl) return []
  const dialog = resolveDialogName(document, dialogEl)
  const rects: Array<{ left: number; top: number; right: number; bottom: number }> = []
  for (const el of dialogEl.querySelectorAll('button, [role="button"], input[type="submit"]')) {
    const { name } = normalizeControlName(rawAccessibleName(document, el))
    if (!isExcludedBugReportSubmit(name, dialog)) continue
    const r = el.getBoundingClientRect()
    if (r.width > 0 && r.height > 0) {
      rects.push({ left: r.left, top: r.top, right: r.right, bottom: r.bottom })
    }
  }
  return rects
}

/** The fields of a Bombadil click fingerprint that identify a control (camelCase or trace snake_case). */
export type ClickFingerprint = {
  role?: string | null
  tag?: string | null
  inputType?: string | null
  input_type?: string | null
  href?: string | null
  accessibleName?: string | null
  accessible_name?: string | null
  textContent?: string | null
  text_content?: string | null
  placeholder?: string | null
}

/**
 * Map a recorded click fingerprint to the same `{ role, name }` key a `UiState`
 * control carries, so a recorded `Click(button, "Project: alpha")` names the
 * control exactly as the snapshot does.
 */
export function fingerprintControl(fp: ClickFingerprint): { role: string; name: string } {
  const tag = fp.tag ?? ''
  const role =
    roleFromParts(fp.role, tag, fp.inputType ?? fp.input_type, Boolean(fp.href)) ||
    tag.toLowerCase() ||
    'element'
  const raw =
    fp.accessibleName ||
    fp.accessible_name ||
    fp.textContent ||
    fp.text_content ||
    fp.placeholder ||
    ''
  return { role, name: normalizeControlName(raw).name }
}

const COMPOSER_CONTROL_NAMES: ReadonlySet<string> = new Set([
  'Send message',
  'Queue message',
  'Cancel turn',
  'Add to chat'
])

/** True when a visible chat composer (editor or one of its controls) is on screen. */
export function hasVisibleComposer(document: Document, window: Window): boolean {
  const { client, entries } = collectControlEntries(document, window)
  if (entries.some((entry) => COMPOSER_CONTROL_NAMES.has(entry.control.name))) return true
  if (client === 'rune') return false
  const hasLayout = documentHasLayout(document)
  for (const editor of document.querySelectorAll('[data-composer-editor="true"]')) {
    if (isElementVisible(editor, window, hasLayout, false)) return true
  }
  return false
}

const NON_CHAT_TAB = /^(Terminal\b|Automations$|Git History$|Settings$|Browser$|.*\.figcraft$)/i

/** True when a visible non-chat surface (settings page, terminal, editor, canvas tab) covers the chat pane. */
export function nonChatSurfaceActive(document: Document, window: Window): boolean {
  const { client, entries } = collectControlEntries(document, window)
  for (const { control } of entries) {
    if (control.role === 'button' && control.name === 'Back to app') return true
    if (control.role === 'tab' && control.state.selected && NON_CHAT_TAB.test(control.name)) {
      return true
    }
  }
  if (client === 'rune') return false
  const hasLayout = documentHasLayout(document)
  for (const el of document.querySelectorAll('.xterm, canvas[data-figcraft], .cm-editor')) {
    if (isElementVisible(el, window, hasLayout, false)) return true
  }
  return false
}

const MENU_ITEM_SELECTOR = '[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]'

/**
 * The items of the topmost open popup menu: the visible menu items inside the
 * last `role="menu"` that holds one, or every visible menu item when none sits
 * in a menu container (the Rune mirror lays menu items out without one).
 */
function openMenuItems(document: Document, window: Window): Element[] {
  const { client, roots } = collectRoots(document, window)
  const hasLayout = documentHasLayout(document)
  const items = roots
    .flatMap((root) => [...root.querySelectorAll(MENU_ITEM_SELECTOR)])
    .filter((el) => isElementVisible(el, window, hasLayout, client === 'rune'))
  const menu = items.map((el) => el.closest('[role="menu"]')).findLast((el) => el !== null)
  return menu ? items.filter((el) => menu.contains(el)) : items
}

/**
 * `controlKey`s of the enabled items of the topmost open popup menu, or null
 * when no menu with such an item is open.
 */
export function openMenuControlKeys(document: Document, window: Window): string[] | null {
  const keys: string[] = []
  for (const el of openMenuItems(document, window)) {
    const role = resolveRole(el)
    if (!role) continue
    const { name, activeFromName } = normalizeControlName(rawAccessibleName(document, el))
    if (!name || resolveControlState(el, activeFromName).disabled) continue
    keys.push(controlKey(role, name))
  }
  return keys.length > 0 ? keys : null
}

/**
 * A popup menu is open and the React composer is in the page but under an
 * `aria-hidden="true"` subtree: a modal Radix menu hides the rest of the page
 * from the accessibility tree, so the snapshot cannot see the composer.
 */
export function composerHiddenByMenu(document: Document, window: Window): boolean {
  if (openMenuItems(document, window).length === 0) return false
  for (const editor of document.querySelectorAll('[data-composer-editor="true"]')) {
    if (editor.closest('[aria-hidden="true"]')) return true
  }
  return false
}

/** A whole text line that is a loading notice: `Loading…`, `Connecting…`, `Starting Codex…`. */
const LOADING_LINE =
  /(?:^|\n)[^\S\n]*(?:loading|connecting|starting [^\n…]{1,60}…)(?:\.\.\.|…)?[^\S\n]*(?:\n|$)/i

/**
 * A loading indicator is on screen: a visible status or busy node naming
 * loading, or a text line that is a loading notice, such as React's agent
 * startup overlay (`Starting <agent>…`, PaneContent) or Rune's canvas notice
 * (`Starting canvas…`), which the Rune mirror carries as text.
 */
export function loadingIndicatorVisible(document: Document): boolean {
  const hasLayout = documentHasLayout(document)
  for (const el of document.querySelectorAll('[role="status"], [aria-busy="true"]')) {
    if (hasLayout) {
      const r = el.getBoundingClientRect()
      if (r.width < 1 || r.height < 1) continue
    }
    if (/loading/i.test(`${el.getAttribute('aria-label') ?? ''} ${el.textContent ?? ''}`)) {
      return true
    }
  }
  const body = document.body as (HTMLElement & { innerText?: string }) | null
  return LOADING_LINE.test(body?.innerText ?? body?.textContent ?? '')
}

export type Coord = number | [number, number]

function coordOverlaps(coord: Coord, min: number, max: number): boolean {
  if (typeof coord === 'number') return coord >= min && coord <= max
  const [lo, hi] = coord
  return hi >= min && lo <= max
}

/** A Bombadil default action, reduced to what the Report a bug guard needs. */
export type DefaultActionView =
  | { kind: 'click'; fingerprint: ClickFingerprint; x: Coord; y: Coord }
  | { kind: 'key'; code: number }
  | { kind: 'other' }

export type Rect = { left: number; top: number; right: number; bottom: number }

/**
 * Guard for Bombadil's default clicks and keys. On Rune every default click is
 * dropped while the Report a bug dialog is open, because mirror bounds and the
 * drawn canvas disagree at zoom other than 1.0; named presses still exercise
 * the dialog. On both clients clicks on Submit (by name or within 2 px of its
 * box) and Enter or Space inside the dialog are dropped.
 */
export function isDefaultActionAllowed(
  action: DefaultActionView,
  state: Pick<UiState, 'client' | 'dialog'>,
  blockedRects: readonly Rect[]
): boolean {
  const reportOpen = state.dialog !== null && /report a bug/i.test(state.dialog)
  if (action.kind === 'click') {
    if (state.client === 'rune' && reportOpen) return false
    if (isExcludedBugReportSubmit(fingerprintControl(action.fingerprint).name, state.dialog)) {
      return false
    }
    return !blockedRects.some(
      (rect) =>
        coordOverlaps(action.x, rect.left - 2, rect.right + 2) &&
        coordOverlaps(action.y, rect.top - 2, rect.bottom + 2)
    )
  }
  // Enter or Space on a focused Submit would submit the report.
  if (action.kind === 'key') return !(reportOpen && (action.code === 13 || action.code === 32))
  return true
}
