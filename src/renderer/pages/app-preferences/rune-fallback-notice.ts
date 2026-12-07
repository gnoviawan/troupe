import { useEffect } from 'react'
import { toast } from 'sonner'
import { invoke } from '@/lib/tauri-core'
import { isTauriContext } from '@/lib/tauri-runtime'

/**
 * The toast for a start that opened this app instead of Rune (Rune failed to
 * start twice, or its install is gone). Mounted once at the app root.
 */
export function useRuneFallbackNotice(): void {
  useEffect(() => {
    if (!isTauriContext()) return
    Promise.resolve()
      .then(() => invoke<{ title: string; description: string } | null>('rune_handoff_take_notice'))
      .then((notice) => {
        if (notice) {
          toast.error(notice.title, {
            description: notice.description,
            duration: Number.POSITIVE_INFINITY
          })
        }
      })
      .catch(() => {})
  }, [])
}
