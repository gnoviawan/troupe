import { describe, expect, it } from 'vitest'
import { EASE_OUT } from '@/lib/motion'
import {
  bubbleEnter,
  CHEVRON_TRANSITION,
  chatReturn,
  countRoll,
  detailEnter,
  detailExit,
  detailLeave,
  EASE_IN_OUT,
  EASE_SMOOTH_OUT,
  iconPop,
  type PresenceMotion,
  revealRing,
  rowReveal,
  settledDim,
  siblingSwitch,
  staggerChild,
  trayAppear,
  trayRowsClose,
  trayRowsOpen
} from './chat-motion'

describe('chat-motion', () => {
  it('bubbleEnter start omits scale on initial (y-only agent prose enter)', () => {
    const { initial } = bubbleEnter('start', false)
    expect(initial).not.toHaveProperty('scale')
    expect(initial).toMatchObject({ opacity: 0, y: 8, x: -6 })
  })

  it('bubbleEnter end keeps scale for user bubbles', () => {
    const { initial } = bubbleEnter('end', false)
    expect(initial).toMatchObject({ scale: 0.96 })
  })

  it('staggerChild applies incremental delay', () => {
    const a = staggerChild(0, false, 'start')
    const b = staggerChild(0.08, false, 'start')
    expect(a.transition).toMatchObject({ delay: 0 })
    expect(b.transition).toMatchObject({ delay: 0.08 })
  })

  it('iconPop uses mild scale without blur for high-frequency swaps', () => {
    const { initial, exit } = iconPop(false)
    expect(initial).toMatchObject({ opacity: 0, scale: 0.96 })
    expect(initial).not.toHaveProperty('filter')
    expect(exit).toMatchObject({ opacity: 0 })
  })

  it('iconPop enters in 250ms and exits quicker in 150ms', () => {
    const pop = iconPop(false)
    expect(pop.transition).toMatchObject({ duration: 0.25, ease: 'easeInOut' })
    expect(pop.exitTransition).toMatchObject({ duration: 0.15, ease: 'easeInOut' })
  })

  it('chevron rotate uses the 250ms accordion timing', () => {
    expect(CHEVRON_TRANSITION).toMatchObject({
      duration: 0.25,
      ease: [0.22, 1, 0.36, 1]
    })
  })

  it('iconPop snaps under reduced motion', () => {
    const { initial, animate, transition } = iconPop(true)
    expect(initial).toMatchObject({ opacity: 1 })
    expect(animate).toMatchObject({ opacity: 1 })
    expect(transition).toMatchObject({ duration: 0 })
  })

  describe('agents tray presets', () => {
    it('pins the token curves', () => {
      expect(EASE_IN_OUT).toEqual([0.77, 0, 0.175, 1])
      expect(EASE_SMOOTH_OUT).toEqual([0.22, 1, 0.36, 1])
      expect(EASE_OUT).toEqual([0.23, 1, 0.32, 1])
    })

    it('trayRowsOpen and trayRowsClose animate grid rows 250ms / 150ms on smooth-out', () => {
      const open = trayRowsOpen(false)
      expect(open.initial).toEqual({ gridTemplateRows: '0fr' })
      expect(open.animate).toEqual({ gridTemplateRows: '1fr' })
      expect(open.transition).toEqual({ duration: 0.25, ease: [0.22, 1, 0.36, 1] })
      const close = trayRowsClose(false)
      expect(close.initial).toEqual({ gridTemplateRows: '1fr' })
      expect(close.animate).toEqual({ gridTemplateRows: '0fr' })
      expect(close.transition).toEqual({ duration: 0.15, ease: [0.22, 1, 0.36, 1] })
    })

    it('trayAppear grows rows, fades and rises 4px in 250ms; leaves in 150ms with height and opacity only', () => {
      const appear = trayAppear(false)
      expect(appear.initial).toEqual({ gridTemplateRows: '0fr', opacity: 0, y: 4 })
      expect(appear.animate).toEqual({ gridTemplateRows: '1fr', opacity: 1, y: 0 })
      expect(appear.transition).toEqual({ duration: 0.25, ease: [0.23, 1, 0.32, 1] })
      expect(appear.exit).toMatchObject({ gridTemplateRows: '0fr', opacity: 0 })
      expect(appear.exit).not.toHaveProperty('y')
      expect(appear.exitTransition).toEqual({ duration: 0.15, ease: [0.23, 1, 0.32, 1] })
    })

    it('countRoll moves the old text up 4px and the new text in from 4px below, 150ms in-out', () => {
      const roll = countRoll(false)
      expect(roll.initial).toEqual({ opacity: 0, y: 4 })
      expect(roll.animate).toEqual({ opacity: 1, y: 0 })
      expect(roll.exit).toMatchObject({ opacity: 0, y: -4 })
      expect(roll.transition).toEqual({ duration: 0.15, ease: [0.77, 0, 0.175, 1] })
      expect(roll.exitTransition).toEqual(roll.transition)
    })

    it('settledDim fades avatars to 60% over 350ms in-out, and back to full while live', () => {
      const dim = settledDim(true, false)
      expect(dim.animate).toEqual({ opacity: 0.6 })
      expect(dim.transition).toEqual({ duration: 0.35, ease: [0.77, 0, 0.175, 1] })
      expect(settledDim(false, false).animate).toEqual({ opacity: 1 })
    })

    it('detailExit and detailEnter travel 8px out and 12px in; the detail lands 60ms later', () => {
      const out = detailExit(false)
      expect(out.initial).toEqual({ opacity: 1, x: 0 })
      expect(out.animate).toEqual({ opacity: 0, x: -8 })
      expect(out.transition).toEqual({ duration: 0.15, ease: [0.23, 1, 0.32, 1] })
      const enter = detailEnter(false)
      expect(enter.initial).toEqual({ opacity: 0, x: 12 })
      expect(enter.animate).toEqual({ opacity: 1, x: 0 })
      expect(enter.transition).toEqual({ duration: 0.25, ease: [0.23, 1, 0.32, 1], delay: 0.06 })
    })

    it('back mirrors open: the detail leaves 12px in 150ms, the chat returns from −8 in 250ms after 60ms', () => {
      const leave = detailLeave(false)
      expect(leave.animate).toEqual({ opacity: 0, x: 12 })
      expect(leave.transition).toEqual({ duration: 0.15, ease: [0.23, 1, 0.32, 1] })
      const back = chatReturn(false)
      expect(back.initial).toEqual({ opacity: 0, x: -8 })
      expect(back.animate).toEqual({ opacity: 1, x: 0 })
      expect(back.transition).toEqual({ duration: 0.25, ease: [0.23, 1, 0.32, 1], delay: 0.06 })
    })

    it('siblingSwitch moves 8px in the direction of travel over 250ms', () => {
      const next = siblingSwitch(1, false)
      expect(next.initial).toEqual({ opacity: 0, y: 8 })
      expect(next.exit).toMatchObject({ opacity: 0, y: -8 })
      expect(next.transition).toEqual({ duration: 0.25, ease: [0.23, 1, 0.32, 1] })
      const previous = siblingSwitch(-1, false)
      expect(previous.initial).toEqual({ opacity: 0, y: -8 })
      expect(previous.exit).toMatchObject({ opacity: 0, y: 8 })
    })

    it('revealRing fades in 150ms, holds 1200ms, fades out 400ms', () => {
      const ring = revealRing(false)
      expect(ring.totalMs).toBe(1750)
      expect(ring.animate).toEqual({ opacity: [0, 1, 1, 0] })
      const times = ring.transition.times as number[]
      expect(times[1]! * ring.totalMs).toBeCloseTo(150)
      expect(times[2]! * ring.totalMs).toBeCloseTo(1350)
      expect(times[3]).toBe(1)
      // The hold is level: each segment has its own easing.
      expect(ring.transition.ease).toEqual([EASE_OUT, 'linear', EASE_OUT])
    })

    it('reuses rowReveal with a 40ms stagger capped at three steps', () => {
      expect(rowReveal(1).shell.transition).toMatchObject({ delay: 0.04 })
      expect(rowReveal(3).shell.transition).toMatchObject({ delay: 0.12 })
      expect(rowReveal(9).shell.transition).toMatchObject({ delay: 0.12 })
    })

    it('every reduced variant is instant with no travel, scale or blur', () => {
      const reduced: Array<{ initial?: object; animate?: object; transition: object }> = [
        trayRowsOpen(true),
        trayRowsClose(true),
        trayAppear(true),
        countRoll(true),
        settledDim(true, true),
        detailExit(true),
        detailEnter(true),
        detailLeave(true),
        chatReturn(true),
        siblingSwitch(1, true),
        siblingSwitch(-1, true)
      ]
      for (const motion of reduced) {
        expect(motion.transition).toEqual({ duration: 0 })
        for (const target of [motion.initial, motion.animate]) {
          for (const key of ['x', 'y', 'scale', 'filter']) expect(target).not.toHaveProperty(key)
        }
      }
      for (const motion of [trayAppear(true), countRoll(true), siblingSwitch(1, true)]) {
        expect(motion.exitTransition).toEqual({ duration: 0 })
        for (const key of ['x', 'y', 'scale', 'filter']) expect(motion.exit).not.toHaveProperty(key)
      }
      const ring = revealRing(true)
      expect(ring.animate).toEqual({ opacity: [1, 1, 0] })
      expect(ring.totalMs).toBe(1200)
    })

    it('no preset uses a scale below 0.96', () => {
      const all: PresenceMotion[] = [
        trayAppear(false),
        countRoll(false),
        siblingSwitch(1, false),
        siblingSwitch(-1, false)
      ]
      const targets = [
        ...all.flatMap((motion) => [motion.initial, motion.animate, motion.exit]),
        trayRowsOpen(false).initial,
        detailExit(false).animate,
        detailEnter(false).initial,
        settledDim(true, false).animate
      ]
      for (const target of targets) {
        const scale = (target as { scale?: number }).scale
        if (scale !== undefined) expect(scale).toBeGreaterThanOrEqual(0.96)
      }
    })
  })
})
