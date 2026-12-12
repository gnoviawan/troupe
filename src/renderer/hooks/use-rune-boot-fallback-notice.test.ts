import { renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { toastError } = vi.hoisted(() => ({ toastError: vi.fn() }))

vi.mock('sonner', () => ({
  toast: {
    error: (...args: unknown[]) => toastError(...args)
  }
}))

import { isRuneBootFallback, useRuneBootFallbackNotice } from './use-rune-boot-fallback-notice'

function setUrl(search: string): void {
  // Relative URL: jsdom refuses cross-origin replaceState targets.
  window.history.replaceState({}, '', `/${search}`)
}

describe('useRuneBootFallbackNotice', () => {
  beforeEach(() => {
    toastError.mockClear()
    setUrl('')
  })

  afterEach(() => {
    vi.restoreAllMocks()
    setUrl('')
  })

  it('is true only for the fallback=1 marker', () => {
    expect(isRuneBootFallback('?ui=react&fallback=1')).toBe(true)
    expect(isRuneBootFallback('fallback=1')).toBe(true)
    expect(isRuneBootFallback('?ui=react&fallback=0')).toBe(false)
    expect(isRuneBootFallback('?ui=react')).toBe(false)
    expect(isRuneBootFallback('')).toBe(false)
  })

  it('reports a Rune boot failure once and drops the marker from the URL', () => {
    setUrl('?ui=react&fallback=1')
    renderHook(() => useRuneBootFallbackNotice())
    expect(toastError).toHaveBeenCalledTimes(1)
    expect(toastError).toHaveBeenCalledWith(
      'Rune could not start in this browser',
      expect.objectContaining({ description: 'You are on the classic client for this session.' })
    )
    // A reload asks for `/`, so the server keeps the session-only choice.
    expect(`${window.location.pathname}${window.location.search}`).toBe('/')
    renderHook(() => useRuneBootFallbackNotice())
    expect(toastError).toHaveBeenCalledTimes(1)
  })

  it('keeps the other query params and the hash when it drops the marker', () => {
    setUrl('?host=h1&ui=react&fallback=1&chat=c1#pane')
    renderHook(() => useRuneBootFallbackNotice())
    expect(toastError).toHaveBeenCalledTimes(1)
    expect(window.location.pathname).toBe('/')
    expect(window.location.search).toBe('?host=h1&chat=c1')
    expect(window.location.hash).toBe('#pane')
  })

  it('stays quiet for a normal classic-client load', () => {
    setUrl('?ui=react')
    renderHook(() => useRuneBootFallbackNotice())
    expect(toastError).not.toHaveBeenCalled()
  })
})
