import { afterEach, expect, it, vi } from 'vitest'
import { setActiveHostId } from '@/lib/host-context'
import { useSuggestionSnoozes } from './suggestion-snooze'

afterEach(() => {
  setActiveHostId('local')
  localStorage.clear()
  vi.useRealTimers()
})

it('keeps literal host keys for colliding project suggestions', () => {
  vi.useFakeTimers()
  vi.setSystemTime(0)
  localStorage.clear()
  setActiveHostId('A')
  useSuggestionSnoozes.getState().snooze('c1', 'suggestion', 0)
  setActiveHostId('B')
  expect(useSuggestionSnoozes.getState().until).toEqual({})
  useSuggestionSnoozes.getState().snooze('c1', 'suggestion', 1000)
  expect(localStorage.getItem('troupe-host:A:termul.automation-suggestion-snoozes')).toBe(
    '{"c1:suggestion":86400000}'
  )
  expect(localStorage.getItem('troupe-host:B:termul.automation-suggestion-snoozes')).toBe(
    '{"c1:suggestion":86401000}'
  )
  setActiveHostId('A')
  expect(useSuggestionSnoozes.getState().until).toEqual({ 'c1:suggestion': 86400000 })
})

it('restores host memory-only snoozes after a quota failure', () => {
  vi.useFakeTimers()
  vi.setSystemTime(0)
  setActiveHostId('snooze-memory-A')
  const denied = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new DOMException('quota', 'QuotaExceededError')
  })
  useSuggestionSnoozes.getState().snooze('c1', 'memory', 0)
  setActiveHostId('snooze-memory-B')
  expect(useSuggestionSnoozes.getState().until).toEqual({})
  useSuggestionSnoozes.getState().snooze('c1', 'memory', 1000)
  setActiveHostId('snooze-memory-A')
  expect(useSuggestionSnoozes.getState().until).toEqual({ 'c1:memory': 86400000 })
  setActiveHostId('snooze-memory-B')
  expect(useSuggestionSnoozes.getState().until).toEqual({ 'c1:memory': 86401000 })
  denied.mockRestore()
})
