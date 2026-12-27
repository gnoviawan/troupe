import { useMemo } from 'react'
import type { RailChatListRow } from './rail-chat-arrange'
import { useHeldOrder } from './rail-view'

/** A list row's key: its chat's id, or its folder's. */
const listRowKey = (row: RailChatListRow): string =>
  row.kind === 'folder' ? `folder:${row.id}` : row.card.entry.id

/**
 * `rows` in the order last drawn while the pointer is on the Rail
 * ({@link useHeldOrder}). The list and the project row's needs-you count both
 * read it, so they agree on the rows past the limit.
 */
export function useHeldRows(
  rows: readonly RailChatListRow[],
  resets: readonly unknown[]
): RailChatListRow[] {
  const heldKeys = useHeldOrder(rows.map(listRowKey), resets)
  return useMemo(() => {
    const byKey = new Map(rows.map((row) => [listRowKey(row), row]))
    return heldKeys.flatMap((key) => byKey.get(key) ?? [])
  }, [rows, heldKeys])
}
