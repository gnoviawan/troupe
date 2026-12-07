import type { NotePulse } from './use-chat-notes'

/**
 * Draws the jump pulse from `useNoteJump` over the timeline. It sits inside
 * the positioned timeline container, after the rows and never inside one, so
 * React keeps sole ownership of each row's DOM. The CSS (`.note-pulse-rect`,
 * `.note-pulse-ring` in index.css) plays the 600ms fade, or holds a static
 * ring under reduced motion.
 */
export function NotePulseOverlay({ pulse }: { pulse: NotePulse | null }): React.JSX.Element | null {
  if (!pulse) return null
  return (
    <div
      key={pulse.key}
      aria-hidden="true"
      data-testid="note-pulse"
      className="pointer-events-none absolute inset-0 z-[1]"
      style={{ '--note-hue': pulse.hueVar } as React.CSSProperties}
    >
      {pulse.boxes.map((box, index) => (
        <div
          key={index}
          className={pulse.mode === 'text' ? 'note-pulse-rect' : 'note-pulse-ring'}
          style={{ left: box.left, top: box.top, width: box.width, height: box.height }}
        />
      ))}
    </div>
  )
}
