/**
 * Keyboard navigation of the Rail's rows (issue #2957): Up and Down move
 * focus to the row above or below, through groups, projects, folders and
 * chats as the Rail shows them; Left and Right fold and unfold; on a chat
 * row, P pins or unpins and E archives. Rows carry `data-rail-row`; the
 * list they move through carries `data-rail-rows`.
 */

/** What a key does on a Rail row. */
export type RailRowKey = 'up' | 'down' | 'fold' | 'unfold' | 'pin' | 'archive'

/** The attribute every navigable Rail row carries (its kind as the value). */
export const RAIL_ROW_ATTR = 'data-rail-row'
/** The attribute of the list the rows move through. */
export const RAIL_ROWS_ATTR = 'data-rail-rows'

/** The Rail row action of a key with no modifier; `null` for any other key. */
export function railRowKey(event: {
  key: string
  altKey: boolean
  ctrlKey: boolean
  metaKey: boolean
  shiftKey: boolean
}): RailRowKey | null {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return null
  switch (event.key) {
    case 'ArrowUp':
      return 'up'
    case 'ArrowDown':
      return 'down'
    case 'ArrowLeft':
      return 'fold'
    case 'ArrowRight':
      return 'unfold'
    case 'p':
    case 'P':
      return 'pin'
    case 'e':
    case 'E':
      return 'archive'
    default:
      return null
  }
}

/** The rows of `from`'s list a user can reach: not inside a folded (inert) list. */
function reachableRows(from: HTMLElement): HTMLElement[] {
  const scope = from.closest(`[${RAIL_ROWS_ATTR}]`) ?? from.ownerDocument
  return Array.from(scope.querySelectorAll<HTMLElement>(`[${RAIL_ROW_ATTR}]`)).filter(
    (row) => !row.closest('[inert]')
  )
}

/** Focus the row `step` rows from `from`; `false` at the end of the list. */
export function moveRailFocus(from: HTMLElement, step: -1 | 1): boolean {
  const rows = reachableRows(from)
  const at = rows.indexOf(from)
  const next = at === -1 ? undefined : rows[at + step]
  if (!next) return false
  next.focus()
  return true
}

/** Focus the nearest row of `kind` above `from` (a chat's project); `false` if none. */
export function focusRailRowAbove(from: HTMLElement, kind: string): boolean {
  const rows = reachableRows(from)
  for (let at = rows.indexOf(from) - 1; at >= 0; at--) {
    if (rows[at]!.getAttribute(RAIL_ROW_ATTR) === kind) {
      rows[at]!.focus()
      return true
    }
  }
  return false
}
