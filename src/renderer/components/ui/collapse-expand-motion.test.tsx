import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { CollapseExpandMotion } from './collapse-expand-motion'

const LONG = 'eta-a-rather-long-project-name-for-truncation'

/** The animated grid shell and its one track child around `text`. */
function shellOf(text: string): { shell: HTMLElement; track: HTMLElement } {
  const track = screen.getByText(text).parentElement as HTMLElement
  return { shell: track.parentElement as HTMLElement, track }
}

describe('CollapseExpandMotion width', () => {
  // QA 2026-12-20: unclipped at rest, the grid's auto column took the widest
  // row's min-content width (349px in the 232px Rail), so every row of the
  // section overflowed and its trailing controls left the Rail. jsdom does no
  // layout, so this pins the two rules that keep the body at its parent's width.
  it('keeps an unclipped body at its parent width: a minmax(0,1fr) column and a min-w-0 track', () => {
    render(
      <CollapseExpandMotion open clipOnlyWhileMoving>
        <span>{LONG}</span>
      </CollapseExpandMotion>
    )
    const { shell, track } = shellOf(LONG)
    expect(shell).toHaveClass('grid', 'grid-cols-[minmax(0,1fr)]')
    expect(track).toHaveClass('min-h-0', 'min-w-0')
    // At rest it still does not clip, so a dragged row's shadow shows.
    expect(shell).not.toHaveClass('overflow-hidden')
    expect(track).not.toHaveClass('overflow-hidden')
  })

  it('clips a default body as before, with the same width rules', () => {
    render(
      <CollapseExpandMotion open>
        <span>{LONG}</span>
      </CollapseExpandMotion>
    )
    const { shell, track } = shellOf(LONG)
    expect(shell).toHaveClass('grid-cols-[minmax(0,1fr)]', 'overflow-hidden')
    expect(track).toHaveClass('min-w-0', 'overflow-hidden')
  })
})
