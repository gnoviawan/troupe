/**
 * The name a mirror client can find a CSS target by.
 *
 * Rune draws into a canvas, so a CSS selector names nothing in its page. The
 * rune drivers used to act on such a target at the point the reference
 * recorded, and that point is wrong wherever Rune lays the page out
 * differently (a taller About page, a dialog drawn elsewhere). Most selectors
 * in the surfaces still say which control they mean, by its text
 * (`:has-text("Reset settings")`), its accessible name (`[aria-label="X"]`,
 * `role=button[name="X"s]`) or its tooltip (`[title="X"]`). This reads that
 * name from the selector's last part, so the driver can look it up in Rune's
 * accessibility mirror first and fall back to the recorded point only when
 * the mirror never shows it.
 */

export interface CssName {
  /** The text or accessible name to look for. */
  name: string
  /** Whole-name match; false for `:has-text` and `^=` prefixes, which match a part. */
  exact: boolean
  /** `>> nth=N`: the Nth match in reading order, from 0. */
  nth?: number
}

const PATTERNS: { re: RegExp; exact: boolean }[] = [
  { re: /role=\w+\[name="([^"]+)"s\]/, exact: true },
  { re: /role=\w+\[name="([^"]+)"i?\]/, exact: false },
  { re: /\[(?:aria-label|title)="([^"]+)"(?: i)?\]/, exact: true },
  { re: /\[(?:aria-label|title)\^="([^"]+)"(?: i)?\]/, exact: false },
  { re: /:has-text\("([^"]+)"\)/, exact: false },
  { re: /:text-is\("([^"]+)"\)/, exact: true }
]

/** The name a CSS target's last part gives its control, or null when it names none (a test id, a value). */
export function cssMirrorName(selector: string): CssName | null {
  const parts = selector.split('>>').map((p) => p.trim())
  let nth: number | undefined
  const last = parts.at(-1) ?? ''
  const nthMatch = /^nth=(\d+)$/.exec(last)
  if (nthMatch) {
    nth = Number(nthMatch[1])
    parts.pop()
  }
  const target = parts.at(-1) ?? ''
  // The last match in the part: `[role="dialog"] button:has-text("X")` names the button, not the dialog.
  let best: { index: number; name: string; exact: boolean } | null = null
  for (const { re, exact } of PATTERNS) {
    const global = new RegExp(re.source, 'g')
    for (const m of target.matchAll(global)) {
      if (!best || (m.index ?? 0) > best.index) best = { index: m.index ?? 0, name: m[1], exact }
    }
  }
  if (!best) return null
  return nth === undefined
    ? { name: best.name, exact: best.exact }
    : { name: best.name, exact: best.exact, nth }
}
