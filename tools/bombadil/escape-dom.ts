/**
 * What the Escape probe reads from the page around each press: the open
 * dialog stack, where keyboard focus is, and the inner layers of the topmost
 * dialog. Built on the parsing and name normalization in `snapshot.ts`; a
 * probe record never holds typed text.
 *
 * Keep this module browser-safe (no Node/Bun-only imports): the Bombadil spec
 * bundles it into the page.
 */

import {
  CONTROL_SELECTOR,
  cleanText,
  collectRoots,
  documentHasLayout,
  INTERACTIVE_ROLES,
  isElementVisible,
  normalizeControlName,
  RUNE_MENU_SELECTOR,
  rawAccessibleName,
  resolveDialogName,
  resolveFocusRole,
  resolveLabelledBy,
  resolveRole,
  visibleDialogs
} from './snapshot.ts'

const TEXT_INPUT_TYPES: ReadonlySet<string> = new Set([
  'text',
  'search',
  'email',
  'url',
  'tel',
  'password'
])

function textFieldValue(el: Element): string | null {
  const tag = el.tagName.toLowerCase()
  if (tag === 'textarea') return (el as HTMLTextAreaElement).value
  if (tag !== 'input') return null
  const type = (el.getAttribute('type') ?? 'text').toLowerCase()
  return TEXT_INPUT_TYPES.has(type) ? (el as HTMLInputElement).value : null
}

const TEXT_ENTRY_ROLES: ReadonlySet<string> = new Set([
  'textbox',
  'searchbox',
  'combobox',
  'spinbutton'
])

/** A field a user types into: a text input, a textarea, a textbox role, or editable content. */
function isTextEntry(el: Element): boolean {
  const tag = el.tagName.toLowerCase()
  if (tag === 'textarea') return true
  if (tag === 'input') return TEXT_ENTRY_ROLES.has(resolveRole(el) ?? '')
  const role = el.getAttribute('role')?.trim().toLowerCase()
  if (role === 'textbox' || role === 'searchbox') return true
  return el.closest('[contenteditable]:not([contenteditable="false"])') !== null
}

/** A label given by attribute only (aria-label, aria-labelledby); never an element's text. */
function attributeLabel(document: Document, el: Element): string {
  return cleanText(el.getAttribute('aria-label')) || resolveLabelledBy(document, el)
}

/**
 * The name the Escape probe records for the focused element: its aria-label or
 * aria-labelledby when it is a control, and null for text fields (whose text is
 * typed), editable content and non-control containers (whose text is every row).
 */
export function escapeFocusName(document: Document, el: Element | null): string | null {
  if (!el || el === document.body || el === document.documentElement) return null
  if (isTextEntry(el)) return null
  const role = resolveRole(el)
  if (!role || !INTERACTIVE_ROLES.has(role)) return null
  return attributeLabel(document, el).slice(0, 120) || null
}

/**
 * What the Escape probe records before and after each press: raw facts only.
 * `stack` holds the open dialogs bottom to top; the topmost is the last.
 */
export type EscapeFacts = {
  stack: string[]
  count: number
  /** Keyboard focus is inside the topmost dialog. */
  focusInside: boolean
  focusRole: string | null
  /** Tag of the element keys go to (`canvas`, `textarea`, `body`, `iframe`, ...). */
  focusTag: string
  /** See `escapeFocusName`: never typed text. */
  focusName: string | null
}

function openDialogs(document: Document, window: Window) {
  const { client, roots } = collectRoots(document, window)
  const isMirror = client === 'rune'
  const hasLayout = documentHasLayout(document)
  const dialogs = visibleDialogs(roots, window, hasLayout, isMirror)
  const visible = (el: Element) => isElementVisible(el, window, hasLayout, isMirror)
  return { roots, isMirror, dialogs, top: dialogs.at(-1) ?? null, visible }
}

function focusedElement(document: Document): Element | null {
  const active = document.activeElement
  return active && active !== document.body && active !== document.documentElement ? active : null
}

export function observeEscapeFacts(document: Document, window: Window): EscapeFacts {
  const { dialogs, top } = openDialogs(document, window)
  const active = focusedElement(document)
  return {
    stack: dialogs.map((dialog) => resolveDialogName(document, dialog)),
    count: dialogs.length,
    focusInside: Boolean(top && active && top.contains(active)),
    focusRole: resolveFocusRole(document),
    focusTag: (document.activeElement ?? document.body)?.tagName.toLowerCase() ?? 'none',
    focusName: escapeFocusName(document, active)
  }
}

/**
 * Something inside the topmost dialog that an Escape may remove before it
 * closes the dialog. Holds the live element; the probe records only `label`.
 */
export type EscapeLayer = {
  kind: 'query' | 'popup' | 'recorder'
  label: string
  element: Element
}

/**
 * The layers of the topmost dialog: a text field holding a value, an expanded
 * combobox, a menu or listbox, a recording shortcut recorder (React marks it
 * `data-recording`). A popup portaled out of the dialog counts while it holds
 * keyboard focus, and so does a Rune popup menu. Rune edits its focused field
 * in a hidden textarea outside the mirror; it counts when no mirrored control
 * outside the dialog has its name (a composer behind the dialog does).
 */
export function escapeLayers(document: Document, window: Window): EscapeLayer[] {
  const { roots, isMirror, top, visible } = openDialogs(document, window)
  if (!top) return []
  const layers: EscapeLayer[] = []
  const add = (kind: EscapeLayer['kind'], label: string, element: Element) =>
    layers.push({ kind, label: label.trim(), element })
  const popupLabel = (el: Element) =>
    `${resolveRole(el) ?? el.tagName.toLowerCase()} ${attributeLabel(document, el)}`
  const fieldLabel = (el: Element) =>
    attributeLabel(document, el) ||
    cleanText(el.getAttribute('placeholder')) ||
    cleanText(el.getAttribute('title'))

  for (const el of top.querySelectorAll('[role="combobox"][aria-expanded="true"]')) {
    if (visible(el)) add('popup', `expanded ${popupLabel(el)}`, el)
  }
  for (const el of top.querySelectorAll('[role="menu"], [role="listbox"]')) {
    if (visible(el)) add('popup', popupLabel(el), el)
  }
  for (const el of top.querySelectorAll('[data-recording="true"]')) {
    if (visible(el)) add('recorder', `recorder ${attributeLabel(document, el)}`, el)
  }
  for (const el of top.querySelectorAll('input, textarea')) {
    if (visible(el) && textFieldValue(el)) add('query', `query ${fieldLabel(el)}`, el)
  }
  const active = focusedElement(document)
  if (active && !top.contains(active)) {
    if (resolveRole(active) === 'combobox' && active.getAttribute('aria-expanded') === 'true') {
      add('popup', `focused ${popupLabel(active)}`, active)
    }
    const menu = active.closest('[role="menu"], [role="listbox"]')
    if (menu && visible(menu)) add('popup', `focused ${popupLabel(menu)}`, menu)
    if (isMirror && textFieldValue(active)) {
      const field = fieldLabel(active)
      const nameOutside = roots.some((root) =>
        [...root.querySelectorAll(CONTROL_SELECTOR)].some(
          (el) =>
            !top.contains(el) &&
            visible(el) &&
            normalizeControlName(rawAccessibleName(document, el)).name === field
        )
      )
      if (!nameOutside) add('query', `query ${field}`, active)
    }
  }
  for (const root of roots) {
    if (root.matches(RUNE_MENU_SELECTOR) && visible(root)) add('popup', 'rune menu', root)
  }
  return layers
}

/**
 * Labels of the layers an Escape visibly removed: a field whose value went
 * from non-empty to empty (a field that only lost focus keeps its value), a
 * popup that collapsed or disappeared, a recorder that stopped recording.
 */
export function removedEscapeLayers(
  layers: readonly EscapeLayer[],
  document: Document,
  window: Window
): string[] {
  const { client } = collectRoots(document, window)
  const hasLayout = documentHasLayout(document)
  const visible = (el: Element) => isElementVisible(el, window, hasLayout, client === 'rune')
  const removed = new Set<string>()
  for (const { kind, label, element } of layers) {
    const connected = element.isConnected
    const gone =
      kind === 'query'
        ? connected && textFieldValue(element) === ''
        : kind === 'recorder'
          ? !connected || element.getAttribute('data-recording') !== 'true'
          : !connected ||
            !visible(element) ||
            (element.hasAttribute('aria-expanded') &&
              element.getAttribute('aria-expanded') !== 'true')
    if (gone) removed.add(label)
  }
  return [...removed].sort()
}
