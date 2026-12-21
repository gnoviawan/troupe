import {
  AnimatePresence,
  domAnimation,
  LazyMotion,
  m,
  PresenceContext,
  useIsPresent,
  useReducedMotion
} from 'framer-motion'
import { type ReactNode, useState } from 'react'
import { cn } from '@/lib/utils'

/**
 * Collapse/expand via `grid-template-rows` 0fr→1fr (not `height`), so layout
 * work stays cheaper than animating pixel height. See animations skill.
 *
 * Uses LazyMotion + `m` for the shell only. Do not enable `strict`: chat
 * children (ToolCallCard / ThoughtGroup / ChatMessage) still use `motion.*`,
 * and strict mode throws when those nest under this provider.
 */
/** Sidebar and file tree. Agent Chat passes `motion="chat"`. */
const DEFAULT_COLLAPSE = {
  duration: 0.15,
  ease: 'easeInOut' as const
}

/** Accordion token: 250ms smooth-out, same duration open and close. */
const CHAT_COLLAPSE = {
  duration: 0.25,
  ease: [0.22, 1, 0.36, 1] as const
}

interface CollapseExpandMotionProps {
  open: boolean
  children: ReactNode
  className?: string
  onExitComplete?: () => void
  /** Agent Chat disclosures use the 250ms accordion timing. */
  motion?: 'default' | 'chat'
  /**
   * Clip the content only while it opens or closes. At rest it may overflow,
   * so a dragged row (the Rail's project lists) or its shadow is not cut off.
   */
  clipOnlyWhileMoving?: boolean
}

export function CollapseExpandMotion({
  open,
  children,
  className,
  onExitComplete,
  motion: motionPreset = 'default',
  clipOnlyWhileMoving = false
}: CollapseExpandMotionProps): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const collapseExpandTransition = motionPreset === 'chat' ? CHAT_COLLAPSE : DEFAULT_COLLAPSE

  return (
    <LazyMotion features={domAnimation}>
      <AnimatePresence initial={false} onExitComplete={onExitComplete}>
        {open && (
          <CollapseExpandBody
            reduced={reduced}
            motionPreset={motionPreset}
            transition={collapseExpandTransition}
            className={className}
            clipOnlyWhileMoving={clipOnlyWhileMoving}
          >
            {children}
          </CollapseExpandBody>
        )}
      </AnimatePresence>
    </LazyMotion>
  )
}

/**
 * The animated shell. While it closes it stays drawn but leaves the page
 * (`inert`): its rows take no focus, keys or clicks, so keyboard navigation
 * that skips inert rows (the Rail's Up and Down) passes over a closing list.
 */
function CollapseExpandBody({
  reduced,
  motionPreset,
  transition,
  className,
  clipOnlyWhileMoving,
  children
}: {
  reduced: boolean
  motionPreset: 'default' | 'chat'
  transition: typeof DEFAULT_COLLAPSE | typeof CHAT_COLLAPSE
  className?: string
  clipOnlyWhileMoving: boolean
  children: ReactNode
}): React.JSX.Element {
  const present = useIsPresent()
  // An opening body starts at opacity 0, so the frame before the animation
  // starts clipping shows nothing that overflows.
  const [moving, setMoving] = useState(false)
  const clip = !clipOnlyWhileMoving || moving || !present
  return (
    <m.div
      {...(present ? {} : { inert: '' })}
      initial={
        reduced
          ? false
          : motionPreset === 'chat'
            ? { gridTemplateRows: '0fr' }
            : { gridTemplateRows: '0fr', opacity: 0 }
      }
      animate={
        motionPreset === 'chat'
          ? { gridTemplateRows: '1fr' }
          : { gridTemplateRows: '1fr', opacity: 1 }
      }
      exit={
        reduced
          ? { opacity: 0 }
          : motionPreset === 'chat'
            ? { gridTemplateRows: '0fr' }
            : { gridTemplateRows: '0fr', opacity: 0 }
      }
      transition={reduced ? { duration: 0 } : transition}
      onAnimationStart={clipOnlyWhileMoving ? () => setMoving(true) : undefined}
      onAnimationComplete={clipOnlyWhileMoving ? () => setMoving(false) : undefined}
      // One `minmax(0,1fr)` column and a `min-w-0` child: the body is as wide as
      // its parent, never its content's min-content width. Unclipped at rest
      // (`clipOnlyWhileMoving`), an auto column grew to the widest row (a long
      // project name) and pushed every row's trailing controls off the Rail.
      className={cn('grid grid-cols-[minmax(0,1fr)]', clip && 'overflow-hidden', className)}
    >
      <div className={cn('min-h-0 min-w-0', clip && 'overflow-hidden')}>
        {/* `initial={false}` must stop at this shell; inherited, it blocks every child entrance. */}
        <PresenceContext.Provider value={null}>{children}</PresenceContext.Provider>
      </div>
    </m.div>
  )
}
