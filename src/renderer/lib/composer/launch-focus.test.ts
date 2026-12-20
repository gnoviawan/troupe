import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('../log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))

import { _resetLaunchFocusForTests, requestLaunchFocus, takeLaunchFocus } from './launch-focus'

describe('launch focus (#2967)', () => {
  beforeEach(() => _resetLaunchFocusForTests())

  it('gives focus once, to the chat the launcher opened', () => {
    requestLaunchFocus('chat-1')
    expect(takeLaunchFocus('chat-2')).toBe(false)
    expect(takeLaunchFocus('chat-1')).toBe(true)
    expect(takeLaunchFocus('chat-1')).toBe(false)
  })

  it('asks for nothing without a launch', () => {
    expect(takeLaunchFocus('chat-1')).toBe(false)
  })

  it('a newer launch replaces an older request', () => {
    requestLaunchFocus('chat-1')
    requestLaunchFocus('chat-2')
    expect(takeLaunchFocus('chat-1')).toBe(false)
    expect(takeLaunchFocus('chat-2')).toBe(true)
  })
})
