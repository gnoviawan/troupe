import type { RemoteStatus } from '@shared/types/ipc.types'
import { create } from 'zustand'

/**
 * Global store for the embedded remote-terminal server status.
 *
 * Populated by `use-remote-projects` (which polls the backend) and updated
 * immediately when the user toggles remote access from the StatusBar popover.
 */
interface RemoteStatusStore {
  status: RemoteStatus | null
  setStatus: (status: RemoteStatus | null) => void
  /**
   * "Allow full control" for the next start while remote access is off. The
   * Remote access popover and Settings > Troupe Connect share it (#2840).
   */
  allowWritesChoice: boolean
  setAllowWritesChoice: (allow: boolean) => void
}

export const useRemoteStatusStore = create<RemoteStatusStore>((set) => ({
  status: null,
  setStatus: (status) => set({ status }),
  allowWritesChoice: false,
  setAllowWritesChoice: (allowWritesChoice) => set({ allowWritesChoice })
}))

/** Selector: current remote status (or null). */
export const useRemoteStatus = (): RemoteStatus | null => useRemoteStatusStore((s) => s.status)
