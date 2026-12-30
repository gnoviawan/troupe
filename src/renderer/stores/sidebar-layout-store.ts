import type { SidebarLayoutRecord, SidebarOp } from '@shared/types/sidebar-layout.types'
import { create } from 'zustand'

/**
 * The shared sidebar layout as the Rail shows it (issue #2957): the host's
 * record with this client's unconfirmed ops on top. `useSidebarLayoutSync`
 * feeds it and installs `dispatch`; before the record is read (or while it
 * cannot be), `layout` is `null` and `dispatch` returns `false`, so callers
 * keep their device-only behaviour.
 */
export interface SidebarLayoutState {
  layout: SidebarLayoutRecord | null
  dispatch: (op: SidebarOp) => boolean
}

export const useSidebarLayoutStore = create<SidebarLayoutState>(() => ({
  layout: null,
  dispatch: () => false
}))

/** The layout the Rail shows, or `null` before the shared record is read. */
export const useSidebarLayout = (): SidebarLayoutRecord | null =>
  useSidebarLayoutStore((state) => state.layout)

/** Apply an op to the shared layout; `false` when there is none to apply it to. */
export function dispatchSidebarOp(op: SidebarOp): boolean {
  return useSidebarLayoutStore.getState().dispatch(op)
}
