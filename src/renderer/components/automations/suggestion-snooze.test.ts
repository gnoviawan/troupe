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

it('reloads migrated snoozes before applying a write while ownership is pending', async () => {
  vi.useFakeTimers()
  vi.setSystemTime(0)
  localStorage.clear()
  localStorage.setItem('termul.automation-suggestion-snoozes', '{"legacy:f":86400000}')
  const originalLocks = Object.getOwnPropertyDescriptor(navigator, 'locks')
  const callbacks: Array<() => void> = []
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: (_name: string, callback: () => void) =>
        new Promise<void>((resolve) => {
          callbacks.push(() => {
            callback()
            resolve()
          })
        })
    }
  })
  setActiveHostId('snooze-migration-A')
  useSuggestionSnoozes.getState().snooze('new', 'f', 1000)
  expect(
    localStorage.getItem('troupe-host:snooze-migration-A:termul.automation-suggestion-snoozes')
  ).toBeNull()
  for (const callback of callbacks) callback()
  await vi.advanceTimersByTimeAsync(0)
  expect(useSuggestionSnoozes.getState().until).toEqual({ 'legacy:f': 86400000, 'new:f': 86401000 })
  expect(
    JSON.parse(
      localStorage.getItem('troupe-host:snooze-migration-A:termul.automation-suggestion-snoozes') ??
        '{}'
    )
  ).toEqual({ 'legacy:f': 86400000, 'new:f': 86401000 })
  if (originalLocks) Object.defineProperty(navigator, 'locks', originalLocks)
  else Reflect.deleteProperty(navigator, 'locks')
})
