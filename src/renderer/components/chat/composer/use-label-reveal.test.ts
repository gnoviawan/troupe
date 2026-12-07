import { act, renderHook } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { useLabelReveal } from './use-label-reveal'

describe('useLabelReveal', () => {
  it('does not animate on mount, open or at rest', () => {
    expect(renderHook(() => useLabelReveal(false)).result.current.className).toBeUndefined()
    expect(renderHook(() => useLabelReveal(true)).result.current.className).toBeUndefined()
  })

  it('fades the label in when the control leaves compact, once', () => {
    const { result, rerender } = renderHook(({ compact }) => useLabelReveal(compact), {
      initialProps: { compact: true }
    })
    rerender({ compact: false })
    expect(result.current.className).toBe('animate-label-in motion-reduce:animate-none')
    act(() => result.current.onAnimationEnd())
    expect(result.current.className).toBeUndefined()
  })

  it('drops the fade at once when the control goes compact again', () => {
    const { result, rerender } = renderHook(({ compact }) => useLabelReveal(compact), {
      initialProps: { compact: true }
    })
    rerender({ compact: false })
    rerender({ compact: true })
    expect(result.current.className).toBeUndefined()
  })
})
