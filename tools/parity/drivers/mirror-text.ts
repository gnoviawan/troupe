/**
 * The text a Rune check reads from the accessibility mirror.
 *
 * React's check reads `innerText` (that includes screen-reader-only text) and
 * the placeholder of each empty field. Rune keeps the same names as
 * `aria-label` on the mirror node, and a field's hint as `placeholder` or
 * `aria-placeholder`. A leaf walk misses both.
 *
 * This function is passed to `page.evaluate`, so it uses only `document` and
 * calls nothing from this module.
 */

/** Leaf text, then a name the node's text does not already contain, then an empty field's hint. */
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
    const tag = el.tagName
    if (tag !== 'INPUT' && tag !== 'TEXTAREA') continue
    const field = el as HTMLInputElement
    if (field.type === 'hidden' || field.value !== '') continue
    const hint = field.getAttribute('placeholder') ?? field.getAttribute('aria-placeholder') ?? ''
    if (hint) lines.push(hint)
  }
  return lines.join('\n')
}
