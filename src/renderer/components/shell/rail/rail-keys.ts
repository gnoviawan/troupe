/**
 * Keyboard navigation of the Rail's rows (issue #2957): Up and Down move
 * focus to the row above or below, through groups, projects, folders and
 * chats as the Rail shows them; Left and Right fold and unfold; on a chat
 * row, P pins or unpins and E archives. Rows carry `data-rail-row`; the
 * list they move through carries `data-rail-rows`. Only rows take Up and
 * Down: Show more and the rows' own controls stay Tab stops.
 */

/** What a key does on a Rail row. */
export type RailRowKey = 'up' | 'down' | 'fold' | 'unfold' | 'pin' | 'archive'

/** The attribute every navigable Rail row carries (its kind as the value). */
export const RAIL_ROW_ATTR = 'data-rail-row'
/** The attribute of the list the rows move through. */
export const RAIL_ROWS_ATTR = 'data-rail-rows'
/** The project a project or chat row belongs to, so Left on a chat finds its own project. */
export const RAIL_ROW_PROJECT_ATTR = 'data-rail-project'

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

/** Focus the row of `projectId`'s project; `false` if it is not drawn. */
export function focusRailProject(from: HTMLElement, projectId: string): boolean {
  const row = reachableRows(from).find(
    (row) =>
      row.getAttribute(RAIL_ROW_ATTR) === 'project' &&
      row.getAttribute(RAIL_ROW_PROJECT_ATTR) === projectId
  )
  if (!row) return false
  row.focus()
  return true
}

/**
 * Before `from` leaves its list (E archives or unarchives it), focus the row
 * below it, else the row above, else its project, so the keys keep working.
 */
export function focusRailNeighbour(from: HTMLElement, projectId: string): boolean {
  return moveRailFocus(from, 1) || moveRailFocus(from, -1) || focusRailProject(from, projectId)
}
