import type { TargetAndTransition, Transition } from 'framer-motion'
import { EASE_OUT } from '@/lib/motion'

/**
 * Shared motion vocabulary for the agent chat. One "brand spring" keeps every
 * chat animation (bubbles, tool cards, scroll button, send morph) feeling like
 * the same product. Lively but restrained: a small overshoot, nothing cartoonish.
 */

/** Snappy spring with a slight overshoot — the chat's signature motion. */
export const CHAT_SPRING: Transition = {
  type: 'spring',
  stiffness: 520,
  damping: 30,
  mass: 0.8
}

/** Calmer spring (no perceptible overshoot) for long/streaming content. */
export const CHAT_SPRING_SOFT: Transition = {
  type: 'spring',
  stiffness: 420,
  damping: 38,
  mass: 0.9
}

/**
 * Disclosure chevron rotate. Matches the accordion token: 250ms, smooth-out,
 * same duration both ways. Not the brand spring — overshoot reads as noise.
 */
export const CHEVRON_TRANSITION: Transition = {
  duration: 0.25,
  ease: [0.22, 1, 0.36, 1]
}

/** Icon swap enter — opacity + mild scale, no blur. --duration-fast, ease-in-out. */
const ICON_ENTER: Transition = {
  duration: 0.25,
  ease: 'easeInOut'
}

/**
 * Icon swap exit. Quicker than enter (--duration-quick). Send/stop is an
 * open/close pair, so the close gets out of the way.
 */
const ICON_EXIT: Transition = {
  duration: 0.15,
  ease: 'easeInOut'
}

/** Reduced-motion fallback: snap with no perceptible motion. */
const REDUCED_TRANSITION: Transition = { duration: 0 }

export type BubbleAlign = 'start' | 'end' | 'neutral'

export interface EnterMotion {
  initial: TargetAndTransition
  animate: TargetAndTransition
  transition: Transition
}

export interface IconPopMotion extends EnterMotion {
  /** Quieter leave state for AnimatePresence exit. */
  exit: TargetAndTransition
  exitTransition: Transition
}

/**
 * Entrance for a chat row. Direction encodes sender: user bubbles drift in from
 * the right, assistant from the left, tool/neutral rows rise straight up. Under
 * reduced-motion every variant collapses to an instant appear (no fade/travel).
 */
export function bubbleEnter(align: BubbleAlign, reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { opacity: 1 },
      animate: { opacity: 1 },
      transition: REDUCED_TRANSITION
    }
  }

  if (align === 'end') {
    return {
      initial: { opacity: 0, y: 8, x: 12, scale: 0.96 },
      animate: { opacity: 1, y: 0, x: 0, scale: 1 },
      transition: CHAT_SPRING
    }
  }

  if (align === 'start') {
    return {
      initial: { opacity: 0, y: 8, x: -6 },
      animate: { opacity: 1, y: 0, x: 0 },
      transition: CHAT_SPRING_SOFT
    }
  }

  return {
    initial: { opacity: 0, y: 8 },
    animate: { opacity: 1, y: 0 },
    transition: CHAT_SPRING_SOFT
  }
}

/**
 * Staggered child enter inside a message row — prose, media, actions each fade
 * in with an incremental delay (~80ms steps). Identical to `bubbleEnter` for a
 * given alignment, only deferred by `delay`.
 */
export function staggerChild(
  delay: number,
  reduced: boolean,
  align: BubbleAlign = 'neutral'
): EnterMotion {
  const enter = bubbleEnter(align, reduced)
  return { ...enter, transition: { ...enter.transition, delay } }
}

/** Agent-activity row reveal (tool calls, thoughts) — smooth ease-out, no overshoot. */
const ROW_REVEAL_EASE = [0.22, 1, 0.36, 1] as const
const ROW_REVEAL_STAGGER_S = 0.04
/** Caps a burst of parallel tool calls at 120ms of total stagger. */
const ROW_REVEAL_MAX_STAGGER_STEPS = 3

export interface RowRevealMotion {
  /** Outer grid track: grows 0fr→1fr so the list glides instead of jumping. */
  shell: EnterMotion
  /** Row content: fades and rises into the space the shell opens. */
  content: EnterMotion
}

/**
 * Entrance for a live agent-activity row. Rows arrive often during a turn, so
 * the reveal stays short (≈200ms) and bursts are staggered with a hard cap.
 * Callers skip this entirely under reduced motion.
 */
export function rowReveal(staggerIndex: number): RowRevealMotion {
  const steps = Math.min(Math.max(staggerIndex, 0), ROW_REVEAL_MAX_STAGGER_STEPS)
  const delay = steps * ROW_REVEAL_STAGGER_S
  return {
    shell: {
      initial: { gridTemplateRows: '0fr' },
      animate: { gridTemplateRows: '1fr' },
      transition: { duration: 0.2, ease: ROW_REVEAL_EASE, delay }
    },
    content: {
      initial: { opacity: 0, y: 4, filter: 'blur(2px)' },
      animate: { opacity: 1, y: 0, filter: 'blur(0px)', transitionEnd: { filter: 'none' } },
      transition: { duration: 0.22, ease: ROW_REVEAL_EASE, delay }
    }
  }
}

/**
 * Pop used for high-frequency icon swaps (send↔stop, pending chevron, plan
 * status). Opacity + scale ≥ 0.96 only — never near-zero scale or blur.
 */
export function iconPop(reduced: boolean): IconPopMotion {
  if (reduced) {
    return {
      initial: { opacity: 1 },
      animate: { opacity: 1 },
      exit: { opacity: 1 },
      transition: REDUCED_TRANSITION,
      exitTransition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { opacity: 0, scale: 0.96 },
    animate: { opacity: 1, scale: 1 },
    exit: { opacity: 0, transition: ICON_EXIT },
    transition: ICON_ENTER,
    exitTransition: ICON_EXIT
  }
}

/*
 * Agents tray presets (Wonder "M1 Agents Tray Motion Spec", #2974). Every
 * value is a combination of tokens that already exist in index.css: no new
 * curve and no new duration. Under reduced motion each preset is instant
 * with no travel, scale or blur (a spinner is the only thing that keeps
 * turning, and that lives in the Spinner, not here).
 */

/** `--ease-in-out`: cubic-bezier(0.77, 0, 0.175, 1). */
export const EASE_IN_OUT: [number, number, number, number] = [0.77, 0, 0.175, 1]

/** `--ease-smooth-out`: cubic-bezier(0.22, 1, 0.36, 1), the curve of `CHEVRON_TRANSITION`. */
export const EASE_SMOOTH_OUT: [number, number, number, number] = [0.22, 1, 0.36, 1]

/** `--duration-quick`, `--duration-fast`, `--duration-medium`, `--duration-slow` in seconds. */
const DURATION_QUICK_S = 0.15
const DURATION_FAST_S = 0.25
const DURATION_MEDIUM_S = 0.35
const DURATION_SLOW_S = 0.4

/** `--distance-micro`, `--distance-base`, `--distance-medium` in px. */
const DISTANCE_MICRO = 4
const DISTANCE_BASE = 8
const DISTANCE_MEDIUM = 12

/** A motion that also describes how it leaves (AnimatePresence). */
export interface PresenceMotion extends EnterMotion {
  exit: TargetAndTransition
  exitTransition: Transition
}

/** The reveal ring over a tool card: fade in, hold, fade out. */
export interface RevealRingMotion {
  initial: TargetAndTransition
  /** Opacity keyframes 0 → 1 → 1 → 0 across `transition.times`. */
  animate: TargetAndTransition
  transition: Transition
  /** How long the ring stays on screen in total, in ms. */
  totalMs: number
}

const REDUCED_PRESENCE: PresenceMotion = {
  initial: { opacity: 1 },
  animate: { opacity: 1 },
  exit: { opacity: 1 },
  transition: REDUCED_TRANSITION,
  exitTransition: REDUCED_TRANSITION
}

/**
 * The tray's rows area opening: grid rows 0fr → 1fr over `--duration-fast` on
 * `--ease-smooth-out`. The header stays put; the composer below never moves.
 */
export function trayRowsOpen(reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { gridTemplateRows: '1fr' },
      animate: { gridTemplateRows: '1fr' },
      transition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { gridTemplateRows: '0fr' },
    animate: { gridTemplateRows: '1fr' },
    transition: { duration: DURATION_FAST_S, ease: EASE_SMOOTH_OUT }
  }
}

/** The rows area closing: 1fr → 0fr over `--duration-quick`, no stagger. */
export function trayRowsClose(reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { gridTemplateRows: '0fr' },
      animate: { gridTemplateRows: '0fr' },
      transition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { gridTemplateRows: '1fr' },
    animate: { gridTemplateRows: '0fr' },
    transition: { duration: DURATION_QUICK_S, ease: EASE_SMOOTH_OUT }
  }
}

/**
 * The tray appearing when the first subagent or background command starts:
 * grid rows 0fr → 1fr, opacity 0 → 1 and y 4 → 0 over `--duration-fast` on
 * `--ease-out`. It leaves when the next prompt starts: height and opacity
 * only, over `--duration-quick`.
 */
export function trayAppear(reduced: boolean): PresenceMotion {
  if (reduced) {
    return {
      ...REDUCED_PRESENCE,
      initial: { gridTemplateRows: '1fr', opacity: 1 },
      animate: { gridTemplateRows: '1fr', opacity: 1 },
      exit: { gridTemplateRows: '1fr', opacity: 1 }
    }
  }
  const leave: Transition = { duration: DURATION_QUICK_S, ease: EASE_OUT }
  return {
    initial: { gridTemplateRows: '0fr', opacity: 0, y: DISTANCE_MICRO },
    animate: { gridTemplateRows: '1fr', opacity: 1, y: 0 },
    exit: { gridTemplateRows: '0fr', opacity: 0, transition: leave },
    transition: { duration: DURATION_FAST_S, ease: EASE_OUT },
    exitTransition: leave
  }
}

/**
 * A summary count changing: the old text rises 4px and fades out, the new
 * text comes in from 4px below, over `--duration-quick` on `--ease-in-out`.
 * The text is `tabular-nums`, so the width does not jump.
 */
export function countRoll(reduced: boolean): PresenceMotion {
  if (reduced) return REDUCED_PRESENCE
  const roll: Transition = { duration: DURATION_QUICK_S, ease: EASE_IN_OUT }
  return {
    initial: { opacity: 0, y: DISTANCE_MICRO },
    animate: { opacity: 1, y: 0 },
    exit: { opacity: 0, y: -DISTANCE_MICRO, transition: roll },
    transition: roll,
    exitTransition: roll
  }
}

/**
 * The tray settling (the last running item ended): avatars dim 1 → 0.6 over
 * `--duration-medium` on `--ease-in-out`. Runs once.
 */
export function settledDim(settled: boolean, reduced: boolean): EnterMotion {
  const opacity = settled ? 0.6 : 1
  return {
    initial: { opacity },
    animate: { opacity },
    transition: reduced ? REDUCED_TRANSITION : { duration: DURATION_MEDIUM_S, ease: EASE_IN_OUT }
  }
}

/** The chat column leaving as a subagent detail opens: opacity, x 0 → −8, `--duration-quick`. */
export function detailExit(reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { opacity: 1 },
      animate: { opacity: 0 },
      transition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { opacity: 1, x: 0 },
    animate: { opacity: 0, x: -DISTANCE_BASE },
    transition: { duration: DURATION_QUICK_S, ease: EASE_OUT }
  }
}

/** The detail coming in: opacity, x 12 → 0 over `--duration-fast`, 60ms after the chat starts leaving. */
export function detailEnter(reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { opacity: 1 },
      animate: { opacity: 1 },
      transition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { opacity: 0, x: DISTANCE_MEDIUM },
    animate: { opacity: 1, x: 0 },
    transition: { duration: DURATION_FAST_S, ease: EASE_OUT, delay: 0.06 }
  }
}

/**
 * Back from a detail, the chat returning: the mirror of {@link detailEnter},
 * opacity and x −8 → 0 over `--duration-fast`, 60ms after the detail starts
 * leaving. The chat stays mounted, so its scroll and draft are untouched.
 */
export function chatReturn(reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { opacity: 1 },
      animate: { opacity: 1 },
      transition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { opacity: 0, x: -DISTANCE_BASE },
    animate: { opacity: 1, x: 0 },
    transition: { duration: DURATION_FAST_S, ease: EASE_OUT, delay: 0.06 }
  }
}

/** Back from a detail, the detail leaving: opacity, x 0 → 12 over `--duration-quick`. */
export function detailLeave(reduced: boolean): EnterMotion {
  if (reduced) {
    return {
      initial: { opacity: 1 },
      animate: { opacity: 0 },
      transition: REDUCED_TRANSITION
    }
  }
  return {
    initial: { opacity: 1, x: 0 },
    animate: { opacity: 0, x: DISTANCE_MEDIUM },
    transition: { duration: DURATION_QUICK_S, ease: EASE_OUT }
  }
}

/**
 * Stepping to the next (`1`) or previous (`-1`) sibling: the body crossfades
 * with y ±8 in the direction of travel over `--duration-fast`.
 */
export function siblingSwitch(dir: 1 | -1, reduced: boolean): PresenceMotion {
  if (reduced) return REDUCED_PRESENCE
  const slide: Transition = { duration: DURATION_FAST_S, ease: EASE_OUT }
  return {
    initial: { opacity: 0, y: dir * DISTANCE_BASE },
    animate: { opacity: 1, y: 0 },
    exit: { opacity: 0, y: -dir * DISTANCE_BASE, transition: slide },
    transition: slide,
    exitTransition: slide
  }
}

const REVEAL_RING_IN_MS = 150
const REVEAL_RING_HOLD_MS = 1200
const REVEAL_RING_OUT_MS = DURATION_SLOW_S * 1000
const REVEAL_RING_TOTAL_MS = REVEAL_RING_IN_MS + REVEAL_RING_HOLD_MS + REVEAL_RING_OUT_MS

/**
 * The ring that marks a revealed tool card: an overlay whose opacity goes
 * 0 → 1 in 150ms, holds for 1.2s, then 1 → 0 over `--duration-slow`, on
 * `--ease-out`. It is an overlay, never an animated shadow. Reduced motion
 * keeps the ring for the same total time, without the fades.
 */
export function revealRing(reduced: boolean): RevealRingMotion {
  if (reduced) {
    // On at once, off at the end of the hold: a step, no fade.
    return {
      initial: { opacity: 1 },
      animate: { opacity: [1, 1, 0] },
      transition: { duration: REVEAL_RING_HOLD_MS / 1000, times: [0, 0.999, 1], ease: 'linear' },
      totalMs: REVEAL_RING_HOLD_MS
    }
  }
  const total = REVEAL_RING_TOTAL_MS
  return {
    initial: { opacity: 0 },
    animate: { opacity: [0, 1, 1, 0] },
    transition: {
      duration: total / 1000,
      times: [0, REVEAL_RING_IN_MS / total, (REVEAL_RING_IN_MS + REVEAL_RING_HOLD_MS) / total, 1],
      // One easing per segment: ease out in, hold level, ease out out.
      ease: [EASE_OUT, 'linear', EASE_OUT]
    },
    totalMs: total
  }
}
