/**
 * The text a Rune check reads from the accessibility mirror.
 *
 * React's check reads `innerText` (that includes screen-reader-only text) and
 * the placeholder of each empty field. Rune keeps the same names as
 * `aria-label` on the mirror node, a screen-reader-only description (a
 * sheet's `SheetDescription`) as `aria-description`, and a field's hint as
 * `placeholder` or `aria-placeholder`. A leaf walk misses all three. A
 * field's draft counts too: React's composer is a contenteditable, whose
 * text `innerText` reads. Rune mirrors a multi-line field as a `textarea`,
 * and the focused field edits in its input bridge, a textarea outside the
 * mirror.
 *
 * This function is passed to `page.evaluate`, so it uses only `document` and
 * calls nothing from this module.
 */

/** Leaf text, then a name and a description the node's text does not already contain, then an empty field's hint. */
export function readMirrorText(): string {
  const flat = (value: string | null | undefined) => (value ?? '').replace(/\s+/g, ' ').trim()
  const root = document.querySelector('[data-rune-a11y]')
  if (!root) return ''
  const lines: string[] = []
  for (const el of root.querySelectorAll('*')) {
    if (el.children.length === 0) lines.push(el.textContent ?? '')
    const own = flat(el.textContent)
    const label = flat(el.getAttribute('aria-label'))
    if (label && !own.includes(label)) lines.push(label)
    const ids = el.getAttribute('aria-labelledby')?.trim()
    if (ids) {
      const named = flat(
        ids
          .split(/\s+/)
          .map((id) => document.getElementById(id)?.textContent ?? '')
          .filter((part) => flat(part).length > 0)
          .join(' ')
      )
      if (named && named !== label && !own.includes(named)) lines.push(named)
    }
    // Only a dialog's: React's sr-only DialogDescription or SheetDescription. A control's
    // description is its tooltip, which React does not paint until hovered.
    const dialog = /^(dialog|alertdialog)$/.test(el.getAttribute('role') ?? '')
    const described = dialog ? flat(el.getAttribute('aria-description')) : ''
    if (described && described !== label && !own.includes(described)) lines.push(described)
    const tag = el.tagName
    if (tag !== 'INPUT' && tag !== 'TEXTAREA') continue
    const field = el as HTMLInputElement
    // A multi-line field's text, as React's contenteditable composer has its draft in innerText.
    if (tag === 'TEXTAREA' && field.value !== '') lines.push(field.value)
    if (field.type === 'hidden' || field.value !== '') continue
    const hint = field.getAttribute('placeholder') ?? field.getAttribute('aria-placeholder') ?? ''
    if (hint) lines.push(hint)
  }
  // The focused field edits in Rune's input bridge, a field beside the mirror: its draft, or
  // its hint while empty, as React reads its focused field. A password's value stays out.
  const focused = document.activeElement as HTMLInputElement | null
  if (focused && /^(TEXTAREA|INPUT)$/.test(focused.tagName) && !root.contains(focused)) {
    const label = flat(focused.getAttribute('aria-label'))
    if (label) lines.push(label)
    if (focused.value && focused.type !== 'password') lines.push(focused.value)
    else if (!focused.value) {
      const hint = focused.getAttribute('placeholder') ?? focused.getAttribute('aria-placeholder')
      if (hint) lines.push(hint)
    }
  }
  return lines.join('\n')
}
