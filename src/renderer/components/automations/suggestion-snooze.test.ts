import { afterEach, expect, it, vi } from 'vitest'
import { setActiveHostId } from '@/lib/host-context'
import { useSuggestionSnoozes } from './suggestion-snooze'

afterEach(() => {
  setActiveHostId('local')
  localStorage.clear()
  useSuggestionSnoozes.setState({ until: {} })
  vi.useRealTimers()
})

it('writes snoozes to the literal host namespace', () => {
  vi.useFakeTimers()
  vi.setSystemTime(0)
  localStorage.clear()
  setActiveHostId('A')
  useSuggestionSnoozes.getState().snooze('c1', 'suggestion', 0)
  expect(localStorage.getItem('troupe-host:A:termul.automation-suggestion-snoozes')).toBe(
    '{"c1:suggestion":86400000}'
  )
  expect(localStorage.getItem('troupe-host:B:termul.automation-suggestion-snoozes')).toBeNull()
})

it('keeps the active page snooze when storage quota is exhausted', () => {
  vi.useFakeTimers()
  vi.setSystemTime(0)
  setActiveHostId('A')
  const denied = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new DOMException('quota', 'QuotaExceededError')
  })
  useSuggestionSnoozes.getState().snooze('c1', 'memory', 0)
  expect(useSuggestionSnoozes.getState().until).toEqual({ 'c1:memory': 86400000 })
  denied.mockRestore()
})
