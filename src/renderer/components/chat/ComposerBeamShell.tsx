import { BorderBeam } from 'border-beam'

/**
 * The composer's running "beam". BorderBeam spins it by animating an
 * inherited custom property (`--beam-angle-*`) on its own element, and paints
 * only on that element's ::before/::after. Wrapping the composer in it made
 * every element of the composer inherit a new value each frame, so the whole
 * composer was restyled on every frame an agent ran. The beam is drawn on an
 * empty overlay instead, over the composer's box, so each frame restyles
 * that one element. The wrapper keeps the beam's rounded clip.
 *
 * Under prefers-reduced-motion the beam is omitted entirely (no keyframes /
 * data-active), not merely paused.
 */
export function ComposerBeamShell({
  busy,
  reduced,
  radius = 16,
  children
}: {
  busy: boolean
  reduced: boolean
  /** Corner radius of the wrapped surface (Composer V2 tray: 20). */
  radius?: number
  children: React.ReactNode
}): React.JSX.Element {
  if (reduced) {
    return <div className="relative z-10 w-full">{children}</div>
  }
  return (
    <div className="relative z-10 w-full overflow-hidden" style={{ borderRadius: radius }}>
      {children}
      <BorderBeam
        size="md"
        colorVariant="mono"
        theme="auto"
        borderRadius={radius}
        active={busy}
        aria-hidden="true"
        data-composer-beam=""
        // Inline, so it wins over the beam's own `position: relative` rule.
        style={{ position: 'absolute', inset: 0, zIndex: 3, pointerEvents: 'none' }}
      >
        {null}
      </BorderBeam>
    </div>
  )
}
