import { useEffect, useRef, useState } from 'react'
import type { ExcerptPayload } from '@/lib/thread-notes/excerpt-dom'
import { messageBubbleSelector } from '@/lib/thread-notes/excerpt-dom'
import { useOverlayRegistration } from '@/stores/overlay-stack-store'
import { readSelectionExcerpt } from './SelectionContextLayer'

interface MessageSelectHintProps {
  /** The message id; the overlay entry is unique per message. */
  overlayId: string
  /** Leave select mode. */
  onDone: () => void
  /**
   * Save the text selected in this message to Notes. With it the line shows
   * "Save to Notes", the touch stand-in for the pointer's floating bar.
   */
  onSaveSelection?: (payload: ExcerptPayload) => void
}

const ACTION_CLASS =
  'inline-flex h-11 shrink-0 items-center rounded-lg px-3 text-sm font-medium text-primary transition-colors duration-150 ease-out focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus-ring active:bg-primary/10 disabled:text-disabled-foreground disabled:active:bg-transparent'

/**
 * Paper "10.3": the line under a message in select-text mode. Done (44px),
 * Escape and system back all leave the mode. When the chat keeps notes,
 * "Save to Notes" saves the text selected in the message and leaves the mode.
 */
export function MessageSelectHint({
  overlayId,
  onDone,
  onSaveSelection
}: MessageSelectHintProps): React.JSX.Element {
  useOverlayRegistration(`message-select:${overlayId}`, true, onDone)
  // The last selection inside this message. A tap on the button can collapse
  // the selection before its click lands, so the click saves this copy.
  const pendingRef = useRef<ExcerptPayload | null>(null)
  const [hasSelection, setHasSelection] = useState(false)

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      event.preventDefault()
      onDone()
    }
    document.addEventListener('keydown', onKeyDown)
    return () => document.removeEventListener('keydown', onKeyDown)
  }, [onDone])

  useEffect(() => {
    if (!onSaveSelection) return
    const read = (): void => {
      const bubble = document.querySelector<HTMLElement>(messageBubbleSelector(overlayId))
      const excerpt = bubble ? readSelectionExcerpt(bubble) : null
      // A collapsed selection (the tap on the button) keeps the last one.
      if (excerpt) pendingRef.current = excerpt
      else if (!document.getSelection()?.isCollapsed) pendingRef.current = null
      setHasSelection(pendingRef.current !== null)
    }
    read()
    document.addEventListener('selectionchange', read)
    return () => document.removeEventListener('selectionchange', read)
  }, [onSaveSelection, overlayId])

  const save = (): void => {
    const excerpt = pendingRef.current
    if (!excerpt || !onSaveSelection) return
    onSaveSelection(excerpt)
    pendingRef.current = null
    document.getSelection()?.removeAllRanges()
    onDone()
  }

  return (
    <div className="flex items-center justify-between gap-3 pt-1">
      <p className="min-w-0 text-sm text-muted-foreground">
        Press and drag to select. Tap Done to go back.
      </p>
      <div className="-mr-3 flex shrink-0 items-center">
        {onSaveSelection && (
          <button
            type="button"
            disabled={!hasSelection}
            // Keep the selection: a press on the button must not clear it.
            onMouseDown={(event) => event.preventDefault()}
            onClick={save}
            className={ACTION_CLASS}
          >
            Save to Notes
          </button>
        )}
        <button type="button" onClick={onDone} className={ACTION_CLASS}>
          Done
        </button>
      </div>
    </div>
  )
}
