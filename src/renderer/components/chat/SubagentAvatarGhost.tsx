import { motion, type Transition } from 'framer-motion'
import { createPortal } from 'react-dom'
import type { ToolCall } from '@/lib/acp-api'
import { SubagentGlyph } from './agents-tray-parts'
import { CHAT_SPRING_SOFT } from './chat-motion'

/** `CHAT_SPRING_SOFT`, called settled at half a pixel: the flight crosses the whole pane, and its last pixels are not worth another 200ms. */
const FLIGHT: Transition = { ...CHAT_SPRING_SOFT, restDelta: 0.5, restSpeed: 5 }

/** A tray row's glyph in its 32px well; the header's icon is a 20px well around a 12px glyph. */
const ROW_GLYPH_PX = 16
const HEADER_GLYPH_PX = 12

/** One flight of the avatar: from where it sits to where it lands, in viewport pixels. */
export interface AvatarFlight {
  /** Changes for each flight, so a new one restarts. */
  key: number
  toolCall: ToolCall
  from: DOMRect
  to: DOMRect
}

/**
 * The avatar morph (Wonder "M1": the avatar morphs row to header and back).
 * A copy of the avatar flies between the two wells on `CHAT_SPRING_SOFT`,
 * moving only by transform: the well scales to the other's size while its
 * glyph scales to the other's glyph size, so nothing jumps when it lands. It
 * is drawn over the page, because the row it leaves (or lands on) sits in a
 * tree that is fading. Never rendered under reduced motion.
 */
export function SubagentAvatarGhost({
  flight,
  onDone
}: {
  flight: AvatarFlight
  onDone: () => void
}): React.JSX.Element | null {
  if (typeof document === 'undefined') return null
  const { from, to, toolCall } = flight
  const scale = to.width / from.width
  const toGlyph = to.width <= from.width ? HEADER_GLYPH_PX : ROW_GLYPH_PX
  const fromGlyph = to.width <= from.width ? ROW_GLYPH_PX : HEADER_GLYPH_PX
  // The glyph ends at its target size inside the scaled well.
  const glyphScale = toGlyph / fromGlyph / scale
  return createPortal(
    <motion.span
      key={flight.key}
      aria-hidden="true"
      data-subagent-ghost=""
      initial={{ x: 0, y: 0, scale: 1 }}
      animate={{ x: to.left - from.left, y: to.top - from.top, scale }}
      transition={FLIGHT}
      onAnimationComplete={onDone}
      style={{
        left: from.left,
        top: from.top,
        width: from.width,
        height: from.height,
        transformOrigin: '0 0'
      }}
      className="pointer-events-none fixed z-50 flex items-center justify-center rounded-lg bg-muted"
    >
      <motion.span
        initial={{ scale: 1 }}
        animate={{ scale: glyphScale }}
        transition={FLIGHT}
        className="flex"
      >
        <SubagentGlyph toolCall={toolCall} size={fromGlyph} />
      </motion.span>
    </motion.span>,
    document.body
  )
}
